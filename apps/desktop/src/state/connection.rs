//! Connecting to a server, and filing what its session says.

use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::Context;
use mcp_core::{ConnectionState, EventSink, ListKind, Root, ServerSpec, Session, SessionOptions};
use serde_json::Value;

use super::incoming::{Incoming, incoming};
use super::log_row::{Dir, LogRow};
use super::requests::{PendingRequest, roots_setting};
use super::server_entry::Status;
use super::server_form::Screen;
use super::size_and_time::time_label;
use super::{AppState, Gone};
use crate::bridge::drain_ready;
use crate::explain::explain;
use crate::persistence::compare_and_store;

/// What filing a batch of session events did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Applied {
    /// Whether anything a view shows changed.
    pub(super) changed: bool,
    /// Set when rows left the server's log: every row with a lower id is gone.
    pub(super) rows_left_before: Option<u64>,
    /// Lists the server said changed, each once.
    pub(super) relist: Vec<ListKind>,
    /// Resources the server said changed, each once.
    pub(super) updated: Vec<String>,
}

/// How connections are opened and kept.
#[derive(Clone)]
pub struct Connecting {
    /// How long a quiet server goes before the session pings it.
    pub keepalive: Option<Duration>,
    /// How an OAuth authorization URL is opened.
    ///
    /// It is the system browser, unless a test drives the flow itself.
    pub oauth_open: Option<mcp_auth::Opener>,
    /// How long a browser sign-in may take.
    ///
    /// It is mcp-auth's default, unless a test shortens it.
    pub oauth_timeout: Option<Duration>,
}

impl Default for Connecting {
    fn default() -> Self {
        Self {
            keepalive: SessionOptions::default().keepalive,
            oauth_open: None,
            oauth_timeout: None,
        }
    }
}

impl std::fmt::Debug for Connecting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connecting")
            .field("keepalive", &self.keepalive)
            .field("oauth_timeout", &self.oauth_timeout)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// Disconnect server `ix` when it is connected, connect it when it is off
    /// or failed. A connect still on its way is left alone.
    pub fn toggle_connection(&mut self, ix: usize, cx: &mut Context<Self>) {
        match self.servers.get(ix).map(|s| &s.status) {
            Some(Status::Connected) => self.disconnect(ix, cx),
            Some(Status::Off | Status::Error(_)) => self.connect(ix, cx),
            Some(Status::Connecting) | None => {}
        }
    }

    /// Connect (or reconnect) server `ix`. Events stream into its log.
    pub fn connect(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let oauth = self.oauth_options(ix);
        let Some(entry) = self.servers.get_mut(ix) else {
            return;
        };
        if let Some(old) = entry.session.take() {
            old.close();
        }
        entry.generation += 1;
        let generation = entry.generation;
        entry.status = Status::Connecting;
        // The last connection's lists stay, shown as its, until this one
        // succeeds and replaces them; a connect that fails leaves them.
        // A new session has no subscriptions and nothing changed yet.
        entry.changed_items.clear();
        entry.subscriptions.clear();
        // It may store a snapshot of its own, and the banner is measured
        // against the stored one again.
        entry.stored_snapshots.listed = None;
        entry.stored_snapshots.pick = (None, None);
        entry.stored_snapshots.diff = None;
        entry.banner.baseline = None;
        entry.last_call_ms = None;
        entry.banner.diff = None;
        entry.banner.is_dismissed = false;
        entry.banner.is_expanded = false;
        let id = entry.record.id.clone();
        let spec = entry.record.spec.clone();
        let policy = entry.record.policy.clone();
        let protocol = entry.record.protocol;
        let keepalive = self.connecting.keepalive;
        if let Some(gone) = self.open_session_log(ix) {
            cx.emit(gone);
        }

        let sink = EventSink::new(4096);
        // Rows are built, and large payloads cut, on the runtime.
        let mut events = bridge.forward_events(&sink, incoming);
        let event_id = id.clone();
        cx.spawn(async move |this, cx| {
            // Everything already queued when the task wakes is filed in one
            // update, so a burst from a chatty server redraws once, not once
            // per message.
            while let Some(first) = events.next().await {
                let batch = drain_ready(first, &mut events);
                let alive = this.update(cx, |state, cx| {
                    state.push_events(&event_id, generation, batch, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let secrets = self.secrets.clone();
        let store = self.store.clone();
        let snapshot_owner = id.clone();
        let connect = bridge.run(async move {
            let transport = match &spec {
                // What fails here is getting the credentials, before the
                // server is asked: not a server that could not be reached.
                ServerSpec::Http { url, auth, .. } => mcp_auth::resolve(auth, url, secrets, &oauth)
                    .await
                    .map_err(|e| mcp_core::Error::Credentials(e.to_string()))?,
                ServerSpec::Stdio { .. } => mcp_core::transport::TransportOptions::default(),
            };
            let options = SessionOptions {
                policy,
                protocol,
                sink: Some(sink),
                transport,
                keepalive,
                ..SessionOptions::default()
            };
            let session = Session::connect(spec, options).await?;
            let snapshot = session.snapshot().await?;
            // Comparing with the stored snapshot is blocking database work;
            // it finishes before the server shows as connected.
            // So is reading the roots offered to the server last time.
            let stored = match store {
                Some(store) => {
                    let taken = snapshot.clone();
                    let compared = tokio::task::spawn_blocking(move || {
                        let compared = compare_and_store(&store, &snapshot_owner, &taken);
                        let roots = store
                            .get_setting::<Vec<Root>>(&roots_setting(&snapshot_owner))
                            .map_err(|e| e.to_string());
                        (compared, roots)
                    })
                    .await;
                    Some(compared.unwrap_or_else(|e| {
                        let failed = format!("connect task: {e}");
                        ((None, Some(failed.clone())), Err(failed))
                    }))
                }
                None => None,
            };
            Ok::<_, mcp_core::Error>((session, snapshot, stored))
        });
        cx.spawn(async move |this, cx| {
            let result = connect.await;
            let _ = this.update(cx, |state, cx| {
                let Some(pos) = state.server_index(&id) else {
                    return;
                };
                // A write that failed is reported even when this connection
                // has been replaced in the meantime.
                let not_stored = match &result {
                    Some(Ok((_, _, Some(((_, Some(e)), _))))) => Some(e.clone()),
                    _ => None,
                };
                if let Some(e) = &not_stored {
                    let what = format!(
                        "snapshot of `{}` was not stored",
                        state.servers[pos].record.name
                    );
                    state.note_failure(&what, e);
                }
                let entry = &mut state.servers[pos];
                if entry.generation != generation {
                    if not_stored.is_some() {
                        state.changed(cx);
                    }
                    return;
                }
                let mut after = None;
                match result {
                    // The session may have ended while its lists were read
                    // and stored: its end came as an event while this server
                    // was still connecting, which leaves it to this result.
                    Some(Ok((session, snapshot, _)))
                        if session.state() != ConnectionState::Connected =>
                    {
                        entry.set_snapshot(Some(snapshot));
                        entry.unauthorized = false;
                        entry.status = Status::Error("The server ended the session.".into());
                    }
                    Some(Ok((session, snapshot, stored))) => {
                        let (compared, roots) = match stored {
                            Some((compared, roots)) => (Some(compared), Some(roots)),
                            None => (None, None),
                        };
                        entry.banner.diff = compared.and_then(|(diff, _)| diff);
                        entry.session = Some(session);
                        entry.set_snapshot(Some(snapshot));
                        entry.status = Status::Connected;
                        entry.unauthorized = false;
                        entry.auth_challenge = None;
                        let unread = match roots {
                            Some(Ok(roots)) => {
                                entry.roots = Some(roots.unwrap_or_default());
                                None
                            }
                            Some(Err(e)) => Some(e),
                            None => None,
                        };
                        after = Some((entry.log_level.clone(), unread, entry.record.name.clone()));
                    }
                    Some(Err(e)) => entry.connect_failed(&e),
                    None => entry.connect_stopped(),
                }
                // Connected, the form that saved the server has done its
                // job; failed, it stays with the failure under its fields.
                if state.form.awaits == Some(pos) && state.servers[pos].status == Status::Connected
                {
                    state.form.awaits = None;
                    if state.form.screen == Screen::AddServer && state.form.editing == Some(pos) {
                        state.form.editing = None;
                        state.form.screen = Screen::Detail;
                    }
                }
                if let Some((level, unread, name)) = after {
                    if state.selected_server == Some(pos) {
                        state.show_snapshots(cx);
                    }
                    if let Some(e) = unread {
                        state.note_failure(&format!("roots of `{name}` could not be read"), e);
                    }
                    // A new session starts at the server's own level.
                    if let Some(level) = level {
                        state.send_log_level(pos, level, cx);
                    }
                }
                state.changed(cx);
            });
        })
        .detach();
        self.changed(cx);
    }

    /// Close the session of server `ix`.
    pub fn disconnect(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.servers.get_mut(ix) {
            entry.generation += 1;
            if let Some(session) = entry.session.take() {
                session.close();
            }
            entry.status = Status::Off;
            self.changed(cx);
        }
    }

    /// Log in again to server `ix`, whose OAuth credentials it refused: the
    /// stored ones are dropped and the browser flow runs again, starting
    /// from the challenge the server sent. A server without OAuth has
    /// nothing to log in to; its credentials are set in its settings.
    pub fn authorize(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(ix) else {
            return;
        };
        let ServerSpec::Http {
            auth: mcp_core::AuthRef::OAuth { keyring_id },
            ..
        } = &entry.record.spec
        else {
            return;
        };
        let secrets = self.secrets.clone();
        let key = keyring_id.clone();
        let id = entry.record.id.clone();
        self.in_background(
            // Nothing may be stored yet, which is not a failure.
            move || {
                let _ = mcp_auth::forget(&*secrets, &key);
            },
            move |state, _, cx| {
                if let Some(ix) = state.server_index(&id) {
                    state.connect(ix, cx);
                }
            },
            cx,
        );
    }

    /// The OAuth options a connect of server `ix` authorizes with. The
    /// server named where its authorization metadata is when it turned the
    /// last attempt away, so the flow starts from that challenge rather than
    /// from guessed well-known locations.
    pub(crate) fn oauth_options(&self, ix: usize) -> mcp_auth::OAuthOptions {
        let open = self
            .connecting
            .oauth_open
            .clone()
            .unwrap_or_else(mcp_auth::browser_opener);
        let defaults = mcp_auth::OAuthOptions::default();
        mcp_auth::OAuthOptions {
            challenge: self.servers.get(ix).and_then(|s| s.auth_challenge.clone()),
            open,
            timeout: self.connecting.oauth_timeout.unwrap_or(defaults.timeout),
            ..defaults
        }
    }

    /// Mark where server `ix`'s new session starts in its log. When the
    /// separator pushed old rows out, says which, for the views to let go of
    /// what they kept for them.
    pub(super) fn open_session_log(&mut self, ix: usize) -> Option<Gone> {
        let entry = self.servers.get_mut(ix)?;
        if entry.log.start_session(time::OffsetDateTime::now_utc()) == 0 {
            return None;
        }
        let before = entry.log.first_id();
        let server_id = entry.record.id.clone();
        self.log_rows_left(ix, before);
        Some(Gone::LogRows { server_id, before })
    }

    /// File a batch of server `id`'s events from connection `generation`, in
    /// the order they happened, with one redraw for all of them.
    pub(super) fn push_events(
        &mut self,
        id: &str,
        generation: u64,
        batch: Vec<Incoming>,
        cx: &mut Context<Self>,
    ) {
        let applied = self.apply_events(id, generation, batch);
        if let Some(before) = applied.rows_left_before {
            cx.emit(Gone::LogRows {
                server_id: id.to_owned(),
                before,
            });
        }
        if !applied.relist.is_empty() {
            self.relist(id, applied.relist, cx);
        }
        for uri in &applied.updated {
            self.reread_resource(id, uri, cx);
        }
        if applied.changed {
            self.changed(cx);
        }
    }

    /// The model half of [`Self::push_events`]. The events of a connection
    /// that was replaced, or of a server that was deleted, change nothing.
    pub(super) fn apply_events(
        &mut self,
        id: &str,
        generation: u64,
        batch: Vec<Incoming>,
    ) -> Applied {
        let mut applied = Applied::default();
        let Some(pos) = self.server_index(id) else {
            return applied;
        };
        if self.servers[pos].generation != generation {
            return applied;
        }
        for event in batch {
            if let Some(kind) = event.list_changed
                && !applied.relist.contains(&kind)
            {
                applied.relist.push(kind);
            }
            if let Some(uri) = event.resource_updated {
                let at = time_label(time::OffsetDateTime::now_utc());
                self.servers[pos].subscriptions.updated(uri.clone(), at);
                if !applied.updated.contains(&uri) {
                    applied.updated.push(uri);
                }
                applied.changed = true;
            }
            if let Some(progress) = event.progress
                && self.responses.progress(progress)
            {
                applied.changed = true;
            }
            // The server gave up on a request of its own: nobody is asked
            // for an answer it no longer waits for.
            if let Some(withdrawn) = event.withdrawn {
                let before = self.pending.len();
                self.pending
                    .retain(|p| !(p.server_id == id && p.request.id == withdrawn));
                applied.changed |= self.pending.len() != before;
            }
            let entry = &mut self.servers[pos];
            if let Some((state, detail)) = event.change {
                match state {
                    // The end of a session that was up. mcp-core says whether
                    // it failed (the server ended it, its transport broke, it
                    // stopped answering) or was closed. A connect that fails
                    // says why through its own result, in the pane's words:
                    // its state change, on another channel and in no set
                    // order with it, must not overwrite that, so only a
                    // session that was up ends here.
                    ConnectionState::Failed | ConnectionState::Disconnected
                        if entry.status == Status::Connected =>
                    {
                        entry.status = match state {
                            ConnectionState::Failed => {
                                Status::Error(crate::explain::detail(&detail.unwrap_or_default()))
                            }
                            _ => Status::Off,
                        };
                        entry.session = None;
                    }
                    _ => {}
                }
                applied.changed = true;
            }
            if let Some(row) = event.row {
                if let Some(before) = self.append_log(pos, row) {
                    applied.rows_left_before = Some(before);
                }
                applied.changed = true;
            }
            if let Some(request) = event.request {
                self.pending.push(PendingRequest {
                    server_id: id.to_owned(),
                    server_name: self.servers[pos].record.name.clone(),
                    request,
                });
                applied.changed = true;
            }
        }
        applied
    }

    /// Read the lists of `kinds` of server `id` again, which the server said
    /// changed, and put them in place of the old ones without reconnecting.
    /// What was added or altered is marked in the list until selected.
    fn relist(&mut self, id: &str, kinds: Vec<ListKind>, cx: &mut Context<Self>) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let Some(entry) = self.server_by_id(id) else {
            return;
        };
        let (Some(session), Some(snapshot)) = (entry.session.clone(), entry.snapshot().cloned())
        else {
            return;
        };
        let generation = entry.generation;
        let run = bridge.run(async move {
            let mut fresh = snapshot;
            for &kind in &kinds {
                fresh = session.relist(&fresh, kind).await?;
            }
            Ok::<_, mcp_core::Error>((fresh, kinds))
        });
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = run.await;
            let _ = this.update(cx, |state, cx| {
                let Some(pos) = state.server_index(&id) else {
                    return;
                };
                if state.servers[pos].generation != generation {
                    return;
                }
                let failure = match result {
                    Some(Ok((fresh, kinds))) => {
                        state.servers[pos].apply_relisted(fresh, &kinds);
                        None
                    }
                    Some(Err(e)) => Some(explain(&e, Some(&state.servers[pos].record.spec))),
                    None => Some("relist task failed".to_owned()),
                };
                if let Some(e) = failure {
                    let text = format!("the changed list could not be read again: {e}");
                    let row = LogRow::new(
                        time::OffsetDateTime::now_utc(),
                        Dir::Note,
                        "relist".into(),
                        Value::String(text),
                        true,
                    );
                    if let Some(before) = state.append_log(pos, row) {
                        cx.emit(Gone::LogRows {
                            server_id: id.clone(),
                            before,
                        });
                    }
                }
                state.changed(cx);
            });
        })
        .detach();
    }
}
