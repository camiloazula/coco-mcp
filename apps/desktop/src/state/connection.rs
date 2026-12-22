//! Connecting to a server, and filing what its session says.

use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::Context;
use mcp_core::{ConnectionState, EventSink, ListKind, ServerSpec, SessionOptions};
use serde_json::Value;

use super::incoming::{Incoming, incoming};
use super::log_row::{Dir, LogRow};
use super::open_session::{Opened, Opening, open_session};
use super::requests::PendingRequest;
use super::server_entry::Status;
use super::server_form::Screen;
use super::size_and_time::time_label;
use super::{AppState, Gone};
use crate::bridge::drain_ready;
use crate::explain::explain;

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

/// One attempt to connect a server.
#[derive(Debug, Clone)]
struct Attempt {
    server_id: String,
    /// The connection it makes; the server's own moves on when it is replaced.
    generation: u64,
}

/// Files the events of `attempt`'s connection until it, or the model, ends.
fn file_events(
    mut events: mpsc::UnboundedReceiver<Incoming>,
    attempt: Attempt,
    cx: &Context<AppState>,
) {
    cx.spawn(async move |this, cx| {
        // Everything already queued when the task wakes is filed in one
        // update, so a burst from a chatty server redraws once, not once
        // per message.
        while let Some(first) = events.next().await {
            let batch = drain_ready(first, &mut events);
            let alive = this.update(cx, |state, cx| {
                state.push_events(&attempt.server_id, attempt.generation, batch, cx);
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

impl AppState {
    /// Disconnects server `index` when it is connected, connect it when it is
    /// off or failed.
    ///
    /// A connect still on its way is left alone.
    pub fn toggle_connection(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.servers.get(index).map(|server| &server.status) {
            Some(Status::Connected) => self.disconnect(index, cx),
            Some(Status::Off | Status::Error(_)) => self.connect(index, cx),
            Some(Status::Connecting) | None => {}
        }
    }

    /// Connects (or reconnects) server `index`, whose events stream into its log.
    pub fn connect(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let oauth = self.oauth_options(index);
        let Some(entry) = self.servers.get_mut(index) else {
            return;
        };
        entry.start_connecting();
        let record = entry.record.clone();
        let attempt = Attempt {
            server_id: record.id.clone(),
            generation: entry.generation,
        };
        if let Some(gone) = self.open_session_log(index) {
            cx.emit(gone);
        }
        let sink = EventSink::new(4096);
        // Rows are built, and large payloads cut, on the runtime.
        file_events(bridge.forward_events(&sink, incoming), attempt.clone(), cx);
        let opening = bridge.run(open_session(Opening {
            record,
            sink,
            keepalive: self.connecting.keepalive,
            oauth,
            secrets: self.secrets.clone(),
            store: self.store.clone(),
        }));
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |state, cx| state.connect_ended(&attempt, result, cx));
        })
        .detach();
        self.changed(cx);
    }

    /// Shows how `attempt` ended, unless another one replaced it.
    ///
    /// `result` is `None` when the runtime stopped before the end.
    fn connect_ended(
        &mut self,
        attempt: &Attempt,
        result: Option<Result<Opened, mcp_core::Error>>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.server_index(&attempt.server_id) else {
            return;
        };
        // A write that failed is reported even when this connection
        // has been replaced in the meantime.
        let not_stored = match &result {
            Some(Ok(Opened {
                stored: Some(stored),
                ..
            })) => stored.snapshot_error.clone(),
            _ => None,
        };
        let is_reported = not_stored.is_some();
        if let Some(error) = not_stored {
            let name = &self.servers[index].record.name;
            self.note_failure(&format!("snapshot of `{name}` was not stored"), error);
        }
        let entry = &mut self.servers[index];
        if entry.generation != attempt.generation {
            if is_reported {
                self.changed(cx);
            }
            return;
        }
        let mut unread_roots = None;
        match result {
            Some(Ok(opened)) => unread_roots = entry.opened(opened),
            Some(Err(error)) => entry.connect_failed(&error),
            None => entry.connect_stopped(),
        }
        if self.servers[index].status == Status::Connected {
            self.after_connect(index, unread_roots, cx);
        }
        self.changed(cx);
    }

    /// Does what waited for server `index` to be in session.
    ///
    /// `unread_roots` says why its stored roots could not be read, when they
    /// could not.
    fn after_connect(
        &mut self,
        index: usize,
        unread_roots: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // Connected, the form that saved the server has done its
        // job; failed, it stays with the failure under its fields.
        if self.form.awaits == Some(index) {
            self.form.awaits = None;
            if self.form.screen == Screen::AddServer && self.form.editing == Some(index) {
                self.form.editing = None;
                self.form.screen = Screen::Detail;
            }
        }
        if self.selected_server == Some(index) {
            self.show_snapshots(cx);
        }
        if let Some(error) = unread_roots {
            let name = &self.servers[index].record.name;
            self.note_failure(&format!("roots of `{name}` could not be read"), error);
        }
        // A new session starts at the server's own level.
        if let Some(level) = self.servers[index].log_level.clone() {
            self.send_log_level(index, level, cx);
        }
    }

    /// Closes the session of server `index`.
    pub fn disconnect(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.servers.get_mut(index) {
            entry.generation += 1;
            if let Some(session) = entry.session.take() {
                session.close();
            }
            entry.status = Status::Off;
            self.changed(cx);
        }
    }

    /// Logs in again to server `index`, whose OAuth credentials it refused.
    ///
    /// The stored ones are dropped and the browser flow runs again, starting
    /// from the challenge the server sent. A server without OAuth has nothing
    /// to log in to; its credentials are set in its settings.
    pub fn authorize(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(index) else {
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
                if let Some(index) = state.server_index(&id) {
                    state.connect(index, cx);
                }
            },
            cx,
        );
    }

    /// Returns the OAuth options a connect of server `index` authorizes with.
    ///
    /// The server named where its authorization metadata is when it turned the
    /// last attempt away, so the flow starts from that challenge rather than
    /// from guessed well-known locations.
    pub(crate) fn oauth_options(&self, index: usize) -> mcp_auth::OAuthOptions {
        let open = self
            .connecting
            .oauth_open
            .clone()
            .unwrap_or_else(mcp_auth::browser_opener);
        let defaults = mcp_auth::OAuthOptions::default();
        mcp_auth::OAuthOptions {
            challenge: self
                .servers
                .get(index)
                .and_then(|server| server.auth_challenge.clone()),
            open,
            timeout: self.connecting.oauth_timeout.unwrap_or(defaults.timeout),
            ..defaults
        }
    }

    /// Marks where server `index`'s new session starts in its log.
    ///
    /// When the separator pushed old rows out, says which, for the views to let
    /// go of what they kept for them.
    pub(super) fn open_session_log(&mut self, index: usize) -> Option<Gone> {
        let entry = self.servers.get_mut(index)?;
        if entry.log.start_session(time::OffsetDateTime::now_utc()) == 0 {
            return None;
        }
        let before = entry.log.first_id();
        let server_id = entry.record.id.clone();
        self.log_rows_left(index, before);
        Some(Gone::LogRows { server_id, before })
    }

    /// Files a batch of server `id`'s events from connection `generation`.
    ///
    /// They are filed in the order they happened, with one redraw for all of
    /// them.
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

    /// Returns the model half of [`Self::push_events`].
    ///
    /// The events of a connection that was replaced, or of a server that was
    /// deleted, change nothing.
    pub(super) fn apply_events(
        &mut self,
        id: &str,
        generation: u64,
        batch: Vec<Incoming>,
    ) -> Applied {
        let mut applied = Applied::default();
        let Some(position) = self.server_index(id) else {
            return applied;
        };
        if self.servers[position].generation != generation {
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
                self.servers[position]
                    .subscriptions
                    .updated(uri.clone(), at);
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
                self.pending.retain(|request| {
                    !(request.server_id == id && request.request.id == withdrawn)
                });
                applied.changed |= self.pending.len() != before;
            }
            let entry = &mut self.servers[position];
            if let Some((state, detail)) = event.change {
                match state {
                    // The end of a session that was up. mcp-core says whether
                    // it failed (the server ended it, its transport broke, it
                    // stopped answering) or was closed.
                    //
                    // A connect that fails says why through its own result, in
                    // the pane's words. Its state change comes on another
                    // channel, in no set order with that result, and must not
                    // overwrite it. So only a session that was up ends here.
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
                if let Some(before) = self.append_log(position, row) {
                    applied.rows_left_before = Some(before);
                }
                applied.changed = true;
            }
            if let Some(request) = event.request {
                self.pending.push(PendingRequest {
                    server_id: id.to_owned(),
                    server_name: self.servers[position].record.name.clone(),
                    request,
                });
                applied.changed = true;
            }
        }
        applied
    }

    /// Reads the lists of `kinds` of server `id` again, without reconnecting.
    ///
    /// The server said they changed. The new ones take the place of the old,
    /// and what was added or altered is marked in the list until selected.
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
                let Some(position) = state.server_index(&id) else {
                    return;
                };
                if state.servers[position].generation != generation {
                    return;
                }
                let failure = match result {
                    Some(Ok((fresh, kinds))) => {
                        state.servers[position].apply_relisted(fresh, &kinds);
                        None
                    }
                    Some(Err(error)) => {
                        Some(explain(&error, Some(&state.servers[position].record.spec)))
                    }
                    None => Some("relist task failed".to_owned()),
                };
                if let Some(error) = failure {
                    let text = format!("the changed list could not be read again: {error}");
                    let row = LogRow::new(
                        time::OffsetDateTime::now_utc(),
                        Dir::Note,
                        "relist".into(),
                        Value::String(text),
                        true,
                    );
                    if let Some(before) = state.append_log(position, row) {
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
