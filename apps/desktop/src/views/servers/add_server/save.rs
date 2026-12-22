//! Turning the add-server form into a server spec and saving it.

use gpui_kit::{App, Context};

use super::AddServerForm;
use crate::failure::Failure;
use crate::state::{Screen, ServerSettings, keyring_id};
use crate::views::servers::server_fields::FieldError;

/// Why the settings in the form were not saved.
#[derive(Debug, thiserror::Error)]
pub(super) enum NotSaved {
    /// The name is empty.
    #[error("Name is required")]
    NoName,
    /// Another field stands for no value.
    #[error(transparent)]
    Field(#[from] FieldError),
    /// The server was deleted while the form was open.
    #[error("This server was deleted.")]
    Deleted,
    /// The model could not save the server.
    #[error(transparent)]
    Model(#[from] Failure),
}

/// How the form's last save went.
#[derive(Debug, Default)]
pub(super) struct Save {
    /// Why it was refused.
    pub(super) error: Option<NotSaved>,
    /// Whether it is on its way to the database.
    is_running: bool,
}

impl Save {
    /// Whether the save was refused because the stored token was not read yet.
    pub(super) fn waits_for_token(&self) -> bool {
        matches!(self.error, Some(NotSaved::Field(FieldError::ReadingToken)))
    }
}

impl AddServerForm {
    /// Returns the settings in the fields.
    ///
    /// Nothing is written: the model stores the token once the server is
    /// saved.
    fn settings(&self, cx: &App) -> Result<ServerSettings, NotSaved> {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return Err(NotSaved::NoName);
        }
        let protocol = self.protocol.chosen;
        if self.is_stdio {
            return Ok(ServerSettings {
                name,
                spec: self.stdio.spec(cx)?,
                protocol,
                token: None,
            });
        }
        // Keep the entry the edited server has now, so stored OAuth
        // credentials survive; a new server gets a fresh one. Read from the
        // saved record, not from when the form opened: an earlier save from
        // this form may have made it.
        let keyring_id = || {
            self.edited(cx)
                .and_then(|index| keyring_id(&self.state.read(cx).servers[index].record.spec))
                .unwrap_or_else(mcp_auth::new_keyring_id)
        };
        let (spec, token) = self.http.spec(keyring_id, cx)?;
        Ok(ServerSettings {
            name,
            spec,
            protocol,
            token,
        })
    }

    /// Whether the fields hold the edited server's saved settings, token
    /// included.
    ///
    /// Connecting, or signing in again, then needs no save.
    pub(super) fn unchanged(&self, cx: &App) -> bool {
        let Some(index) = self.edited(cx) else {
            return false;
        };
        let Ok(settings) = self.settings(cx) else {
            return false;
        };
        let record = &self.state.read(cx).servers[index].record;
        settings.name == record.name
            && settings.spec == record.spec
            && settings.protocol == record.protocol
            && settings.token == self.http.token.stored
    }

    /// Returns where the edited server is in the list now.
    ///
    /// `None` when adding, or when the server was deleted while the form was
    /// open.
    pub(super) fn edited(&self, cx: &App) -> Option<usize> {
        let id = self.editing.as_ref()?;
        self.state.read(cx).server_index(id)
    }

    /// Validates and save; the model connects once the server is saved.
    ///
    /// A save the model refuses keeps the form open with the reason.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        // One save at a time: a second press would add the server twice.
        if self.save.is_running {
            return;
        }
        // Nothing to save: connect as the server is. The pane of an off or
        // failed server just connects, keeping the selection; a form opened
        // to edit stays on the server until it connects, as after a save.
        if let Some(index) = self.edited(cx)
            && self.unchanged(cx)
        {
            self.save.error = None;
            let opened = self.state.read(cx).form.screen == Screen::AddServer;
            self.state.update(cx, |state, cx| {
                if opened {
                    state.await_connect(index, cx);
                } else {
                    state.connect(index, cx);
                }
            });
            return;
        }
        let settings = match self.settings(cx) {
            Ok(settings) => settings,
            Err(error) => {
                self.save.error = Some(error);
                cx.notify();
                return;
            }
        };
        // What an earlier save was refused for no longer applies; the form
        // stays open through the connect, so it would be read as current.
        self.save.error = None;
        let editing = self.edited(cx);
        // The server was deleted while its settings were open: saving would
        // add it back, or land on another.
        if self.editing.is_some() && editing.is_none() {
            self.save.error = Some(NotSaved::Deleted);
            cx.notify();
            return;
        }
        let mut saving = self.state.update(cx, |state, cx| match editing {
            Some(index) => state.update_server(index, settings, cx),
            None => state.add_server(settings, cx),
        });
        // A refusal, and a save made in place, are already decided: show the
        // reason in this frame rather than after the next task runs.
        match saving.try_recv() {
            Ok(None) => {}
            Ok(Some(Err(error))) => {
                self.save.error = Some(error.into());
                cx.notify();
                return;
            }
            Ok(Some(Ok(()))) | Err(_) => return,
        }
        self.save.is_running = true;
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            // On success the model has already left the form, so the form
            // may be gone by now.
            let _ = this.update(cx, |form, cx| {
                form.save.is_running = false;
                if let Ok(Err(error)) = saved {
                    form.save.error = Some(error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
