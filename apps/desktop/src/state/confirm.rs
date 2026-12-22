//! The destructive actions, and the question asked before each.

use gpui_kit::Context;

use super::requests::roots_setting;
use super::server_entry::keyring_id;
use super::server_form::Screen;
use super::{AppState, Gone};

/// What applying a delete did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Deletion {
    /// The server was no longer listed.
    Unknown,
    /// The database refused; the server stays and the failure is shown.
    Kept,
    /// The server left, and the views may let go of what they kept for it.
    Removed(Gone),
}

/// A destructive action waiting for the person to confirm it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Delete server `ix`, with its history, snapshots and stored secret.
    Delete(usize),
    /// Delete server `ix`'s recorded calls.
    ClearHistory(usize),
    /// Remove server `ix`'s stored bearer token or OAuth credentials.
    ForgetCredentials(usize),
}

impl Confirm {
    /// The index of the server the action is for.
    pub fn server(self) -> usize {
        match self {
            Self::Delete(ix) | Self::ClearHistory(ix) | Self::ForgetCredentials(ix) => ix,
        }
    }

    /// The same action for the server now at `ix`.
    pub(super) fn for_server(self, ix: usize) -> Self {
        match self {
            Self::Delete(_) => Self::Delete(ix),
            Self::ClearHistory(_) => Self::ClearHistory(ix),
            Self::ForgetCredentials(_) => Self::ForgetCredentials(ix),
        }
    }
}

impl AppState {
    /// Ask before deleting the selected server (the dialog calls
    /// [`Self::confirm`] or [`Self::cancel_confirm`]).
    pub fn request_delete_selected(&mut self, cx: &mut Context<Self>) {
        self.request_confirm(Confirm::Delete, cx);
    }

    /// Ask before deleting the selected server's recorded calls.
    pub fn request_clear_history(&mut self, cx: &mut Context<Self>) {
        self.request_confirm(Confirm::ClearHistory, cx);
    }

    /// Ask before removing the selected server's stored credentials; only a
    /// server with a bearer token or OAuth has any.
    pub fn request_forget_credentials(&mut self, cx: &mut Context<Self>) {
        if self
            .server()
            .is_some_and(|s| keyring_id(&s.record.spec).is_some())
        {
            self.request_confirm(Confirm::ForgetCredentials, cx);
        }
    }

    fn request_confirm(&mut self, action: fn(usize) -> Confirm, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected_server
            && ix < self.servers.len()
        {
            self.confirm = Some(action(ix));
            self.changed(cx);
        }
    }

    /// Close the confirmation without doing anything.
    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            self.changed(cx);
        }
    }

    /// Do what the confirmation was opened for.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.confirm.take() {
            Some(Confirm::Delete(ix)) => self.delete_server(ix, cx),
            Some(Confirm::ClearHistory(ix)) => self.clear_history(ix, cx),
            Some(Confirm::ForgetCredentials(ix)) => self.forget_credentials(ix, cx),
            None => {}
        }
    }

    /// Remove a server, its history and its stored secret.
    ///
    /// The database row goes first, off the GPUI thread; the server leaves
    /// the sidebar only once it is gone, so a failed delete cannot come back
    /// on the next launch. The secret is removed only after the row, so a
    /// server that stays can still connect.
    pub fn delete_server(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(ix) else {
            return;
        };
        let id = entry.record.id.clone();
        let key = keyring_id(&entry.record.spec);
        let store = self.store.clone();
        let secrets = self.secrets.clone();
        let row = id.clone();
        self.in_background(
            move || {
                let stored = store.map(|s| {
                    // The roots offered to it are a setting, not a row of its own.
                    let _ = s.delete_setting(&roots_setting(&row));
                    s.delete_server(&row).map_err(|e| e.to_string())
                });
                let keyring = match (&stored, key) {
                    (None | Some(Ok(_)), Some(key)) => Some(secrets.delete(&key)),
                    _ => None,
                };
                (stored, keyring)
            },
            move |state, deleted, cx| {
                let (stored, keyring) =
                    deleted.unwrap_or_else(|| (Some(Err("delete task failed".into())), None));
                match state.finish_delete(&id, stored, keyring) {
                    Deletion::Unknown => {}
                    Deletion::Kept => state.changed(cx),
                    Deletion::Removed(gone) => {
                        cx.emit(gone);
                        // The selection may have moved onto an unread server.
                        state.show_history(cx);
                        state.changed(cx);
                    }
                }
            },
            cx,
        );
    }

    /// Apply the outcome of a delete to the model. `stored` is `None`
    /// without a database, `keyring` when there was no secret to remove.
    pub(super) fn finish_delete(
        &mut self,
        id: &str,
        stored: Option<Result<bool, String>>,
        keyring: Option<Result<(), String>>,
    ) -> Deletion {
        let Some(ix) = self.server_index(id) else {
            return Deletion::Unknown;
        };
        let name = self.servers[ix].record.name.clone();
        if let Some(Err(e)) = stored {
            self.note_failure(&format!("`{name}` was not deleted"), e);
            return Deletion::Kept;
        }
        let entry = self.servers.remove(ix);
        if let Some(session) = entry.session {
            session.close();
        }
        // Nothing the server owned outlives it: its responses, and the
        // requests it was waiting on, which dropping cancels.
        self.responses.forget_server(id);
        self.pending.retain(|p| p.server_id != id);
        // The delete ran in the background: indices taken before it may now
        // point one row too far, or at the server that is gone.
        self.selected_server = match self.selected_server {
            Some(s) if s == ix => {
                self.listing.selected = None;
                self.log_view.expanded.clear();
                (!self.servers.is_empty()).then(|| ix.min(self.servers.len() - 1))
            }
            Some(s) if s > ix => Some(s - 1),
            other => other,
        };
        self.confirm = match self.confirm {
            Some(c) if c.server() == ix => None,
            Some(c) if c.server() > ix => Some(c.for_server(c.server() - 1)),
            other => other,
        };
        // The form keeps its own copy of the index it edits: close it rather
        // than let it save over another server.
        if self.form.editing.is_some_and(|e| e >= ix) {
            self.form.editing = None;
            if self.form.screen == Screen::AddServer {
                self.form.screen = Screen::Detail;
            }
        }
        if let Some(Err(e)) = keyring {
            let what = format!("stored token of `{name}` was not removed from the keyring");
            self.note_failure(&what, e);
        }
        Deletion::Removed(Gone::Server {
            id: id.to_owned(),
            calls: entry.history.ids(),
        })
    }

    /// Remove server `ix`'s stored bearer token or OAuth credentials from the
    /// keyring. The server stays and asks for credentials on its next
    /// connect; a session already open is not affected.
    pub fn forget_credentials(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(ix) else {
            return;
        };
        let Some(key) = keyring_id(&entry.record.spec) else {
            return;
        };
        let what = format!("credentials of `{}` were not removed", entry.record.name);
        let secrets = self.secrets.clone();
        self.in_background(
            move || mcp_auth::forget(&*secrets, &key).map_err(|e| e.to_string()),
            move |state, forgot, cx| {
                match forgot {
                    Some(Ok(())) => {}
                    Some(Err(e)) => state.note_failure(&what, e),
                    None => state.note_failure(&what, "keyring task failed"),
                }
                state.changed(cx);
            },
            cx,
        );
    }
}
