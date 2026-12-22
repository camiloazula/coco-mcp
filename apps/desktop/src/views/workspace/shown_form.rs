//! The server form the detail pane shows, and when it is built again.

use gpui_kit::{AppContext as _, Context, Entity, Window};

use super::Workspace;
use crate::state::{AppState, Mode, Screen, Status};
use crate::views::AddServerForm;

/// What a server form is for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FormTarget {
    /// The id of the server it edits; `None` adds one.
    server: Option<String>,
    /// Whether a person opened it, rather than the pane of an off server.
    is_opened: bool,
}

/// The form on screen, if any, and what it was built for.
#[derive(Default)]
pub(crate) struct ShownForm {
    pub(super) form: Option<Entity<AddServerForm>>,
    /// What `form` was built for (see [`Workspace::wanted_form`]).
    target: Option<FormTarget>,
}

impl Workspace {
    /// Returns the server form built for this frame, if one is wanted.
    pub(crate) fn server_form(&self) -> Option<Entity<AddServerForm>> {
        self.shown_form.form.clone()
    }

    /// Moves the keyboard into the settings the pane shows, at the field to
    /// fix.
    ///
    /// The settings are the selected server's. `false` when the pane shows
    /// none.
    pub(crate) fn focus_settings_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(form) = self
            .server_form()
            .filter(|_| self.state.read(cx).settings_pane().is_some())
        else {
            return false;
        };
        form.update(cx, |form, cx| form.focus_fix(window, cx));
        true
    }

    /// Returns the server form the detail pane shows, if any.
    ///
    /// It is the add screen's, for the server it edits (`None` adds one). Or it
    /// is the selected server's own settings, when the server is off or its
    /// connect failed, ready to connect. The flag says which, so opening the
    /// pane's form with the pencil, and cancelling back to the pane, each start
    /// from the saved settings again. History stays readable without a session,
    /// so it is not replaced.
    ///
    /// The server is named by its id. After a delete the next server takes the
    /// same place in the list, and must get its own form.
    ///
    /// A pane's form stays while its server connects, wherever the connect came
    /// from. It shows the connect under the fields, and keeps what was typed
    /// and the stored token it read.
    fn wanted_form(&self, state: &AppState) -> Option<FormTarget> {
        let id = |index: usize| {
            state
                .servers
                .get(index)
                .map(|server| server.record.id.clone())
        };
        if state.form.screen == Screen::AddServer {
            return Some(FormTarget {
                server: state.form.editing.and_then(id),
                is_opened: true,
            });
        }
        if let Some(index) = state.settings_pane() {
            return Some(FormTarget {
                server: id(index),
                is_opened: false,
            });
        }
        let entry = state.server()?;
        let pane = FormTarget {
            server: Some(entry.record.id.clone()),
            is_opened: false,
        };
        (entry.status == Status::Connecting
            && state.listing.mode != Mode::History
            && self.shown_form.target.as_ref() == Some(&pane))
        .then_some(pane)
    }

    /// Drops a form built for another target than the model asks for now.
    ///
    /// The next draw builds the right one: the caller makes sure it comes.
    pub(super) fn drop_stale_form(&mut self, cx: &Context<Self>) {
        if self.wanted_form(self.state.read(cx)) != self.shown_form.target {
            self.shown_form.form = None;
        }
    }

    /// Builds the form this frame shows, unless it is there already.
    ///
    /// A form is built for one target: `+` while editing stays on the screen,
    /// but the old form would still save over the edited server.
    pub(super) fn build_wanted_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.wanted_form(self.state.read(cx));
        if wanted != self.shown_form.target {
            self.shown_form = ShownForm::default();
        }
        let Some(target) = wanted else {
            return;
        };
        if self.shown_form.form.is_some() {
            return;
        }
        let state = self.state.clone();
        let form = cx.new(|cx| AddServerForm::new(state, target.server.clone(), window, cx));
        // A form opened on purpose takes the keyboard. One shown for an off
        // server leaves it where it was, and Enter in the list (or ⌘E) moves it
        // into the form.
        if target.is_opened {
            form.update(cx, |form, cx| form.focus(window, cx));
        }
        self.shown_form = ShownForm {
            form: Some(form),
            target: Some(target),
        };
    }
}
