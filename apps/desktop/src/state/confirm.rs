//! The destructive actions, and the question asked before each.

use gpui_kit::Context;
use mcp_auth::SecretError;

use super::requests::roots_setting;
use super::server_entry::keyring_id;
use super::server_form::Screen;
use super::{AppState, Gone};
use crate::failure::Failure;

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
    /// Delete server `index`, with its history, snapshots and stored secret.
    Delete(usize),
    /// Delete server `index`'s recorded calls.
    ClearHistory(usize),
    /// Remove server `index`'s stored bearer token or OAuth credentials.
    ForgetCredentials(usize),
}

impl Confirm {
    /// Returns the index of the server the action is for.
    pub fn server(self) -> usize {
        match self {
            Self::Delete(index) | Self::ClearHistory(index) | Self::ForgetCredentials(index) => {
                index
            }
        }
    }

    /// Returns the same action for the server now at `index`.
    pub(super) fn for_server(self, index: usize) -> Self {
        match self {
            Self::Delete(_) => Self::Delete(index),
            Self::ClearHistory(_) => Self::ClearHistory(index),
            Self::ForgetCredentials(_) => Self::ForgetCredentials(index),
        }
    }
}

impl AppState {
    /// Asks before deleting the selected server (the dialog calls
    /// [`Self::confirm`] or [`Self::cancel_confirm`]).
    pub fn request_delete_selected(&mut self, cx: &mut Context<Self>) {
        self.request_confirm(Confirm::Delete, cx);
    }

    /// Asks before deleting the selected server's recorded calls.
    pub fn request_clear_history(&mut self, cx: &mut Context<Self>) {
        self.request_confirm(Confirm::ClearHistory, cx);
    }

    /// Asks before removing the selected server's stored credentials.
    ///
    /// Only a server with a bearer token or OAuth has any.
    pub fn request_forget_credentials(&mut self, cx: &mut Context<Self>) {
        if self
            .server()
            .is_some_and(|server| keyring_id(&server.record.spec).is_some())
        {
            self.request_confirm(Confirm::ForgetCredentials, cx);
        }
    }

    fn request_confirm(&mut self, action: fn(usize) -> Confirm, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_server
            && index < self.servers.len()
        {
            self.confirm = Some(action(index));
            self.changed(cx);
        }
    }

    /// Closes the confirmation without doing anything.
    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        if self.confirm.take().is_some() {
            self.changed(cx);
        }
    }

    /// Does what the confirmation was opened for.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.confirm.take() {
            Some(Confirm::Delete(index)) => self.delete_server(index, cx),
            Some(Confirm::ClearHistory(index)) => self.clear_history(index, cx),
            Some(Confirm::ForgetCredentials(index)) => self.forget_credentials(index, cx),
            None => {}
        }
    }

    /// Removes a server, its history and its stored secret.
    ///
    /// The database row goes first, off the GPUI thread; the server leaves
    /// the sidebar only once it is gone, so a failed delete cannot come back
    /// on the next launch. The secret is removed only after the row, so a
    /// server that stays can still connect.
    pub fn delete_server(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(index) else {
            return;
        };
        let id = entry.record.id.clone();
        let key = keyring_id(&entry.record.spec);
        let store = self.store.clone();
        let secrets = self.secrets.clone();
        let row = id.clone();
        self.in_background(
            move || {
                let stored = store.map(|store| {
                    // The roots offered to it are a setting, not a row of its own.
                    let _ = store.delete_setting(&roots_setting(&row));
                    Ok(store.delete_server(&row)?)
                });
                let keyring = match (&stored, key) {
                    (None | Some(Ok(_)), Some(key)) => Some(secrets.delete(&key)),
                    _ => None,
                };
                (stored, keyring)
            },
            move |state, deleted, cx| {
                let (stored, keyring) =
                    deleted.unwrap_or_else(|| (Some(Err(Failure::Task("delete"))), None));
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

    /// Applies the outcome of a delete to the model.
    ///
    /// `stored` is `None` without a database, `keyring` when there was no
    /// secret to remove.
    pub(super) fn finish_delete(
        &mut self,
        id: &str,
        stored: Option<Result<bool, Failure>>,
        keyring: Option<Result<(), SecretError>>,
    ) -> Deletion {
        let Some(index) = self.server_index(id) else {
            return Deletion::Unknown;
        };
        let name = self.servers[index].record.name.clone();
        if let Some(Err(error)) = stored {
            self.note_failure(&format!("`{name}` was not deleted"), error);
            return Deletion::Kept;
        }
        let entry = self.servers.remove(index);
        if let Some(session) = entry.session {
            session.close();
        }
        // Nothing the server owned outlives it: its responses, and the
        // requests it was waiting on, which dropping cancels.
        self.responses.forget_server(id);
        self.pending.retain(|request| request.server_id != id);
        // The delete ran in the background: indices taken before it may now
        // point one row too far, or at the server that is gone.
        self.selected_server = match self.selected_server {
            Some(selected) if selected == index => {
                self.listing.selected = None;
                self.log_view.expanded.clear();
                (!self.servers.is_empty()).then(|| index.min(self.servers.len() - 1))
            }
            Some(selected) if selected > index => Some(selected - 1),
            other => other,
        };
        self.confirm = match self.confirm {
            Some(confirm) if confirm.server() == index => None,
            Some(confirm) if confirm.server() > index => {
                Some(confirm.for_server(confirm.server() - 1))
            }
            other => other,
        };
        // The form keeps its own copy of the index it edits: close it rather
        // than let it save over another server.
        if self.form.editing.is_some_and(|editing| editing >= index) {
            self.form.editing = None;
            if self.form.screen == Screen::AddServer {
                self.form.screen = Screen::Detail;
            }
        }
        if let Some(Err(error)) = keyring {
            let what = format!("stored token of `{name}` was not removed from the keyring");
            self.note_failure(&what, error);
        }
        Deletion::Removed(Gone::Server {
            id: id.to_owned(),
            calls: entry.history.ids(),
        })
    }

    /// Removes server `index`'s stored bearer token or OAuth credentials from
    /// the keyring.
    ///
    /// The server stays and asks for credentials on its next connect; a session
    /// already open is not affected.
    pub fn forget_credentials(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(index) else {
            return;
        };
        let Some(key) = keyring_id(&entry.record.spec) else {
            return;
        };
        let what = format!("credentials of `{}` were not removed", entry.record.name);
        let secrets = self.secrets.clone();
        self.in_background(
            move || mcp_auth::forget(&*secrets, &key),
            move |state, forgot, cx| {
                match forgot {
                    Some(Ok(())) => {}
                    Some(Err(error)) => state.note_failure(&what, error),
                    None => state.note_failure(&what, Failure::Task("keyring")),
                }
                state.changed(cx);
            },
            cx,
        );
    }
}
