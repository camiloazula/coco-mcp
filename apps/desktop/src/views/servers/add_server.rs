//! The "Add server" form (design screen 04), also used to edit a server.
//!
//! Opened for an existing one, it is prefilled and saves in place instead of
//! adding. It lives in the detail pane, where it is also what a saved server
//! that is not connected shows, ready to connect.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, IntoElement, ParentElement, Styled, Window, div, px,
};
use mcp_core::{AuthRef, ServerSpec};

use crate::state::{AppState, Status};
use crate::theme::tokens;
use http_fields::{AuthKind, HttpFields};
use protocol_menu::ProtocolMenu;
use save::Save;
use stdio_fields::StdioFields;

mod heading;
mod http_fields;
mod protocol_menu;
mod save;
mod stdio_fields;
mod view;

/// Form state: one entity so its inputs keep focus across re-renders.
pub struct AddServerForm {
    state: Entity<AppState>,
    /// The id of the server being edited; `None` adds one.
    ///
    /// Looked up when the form acts ([`Self::edited`]), so a server deleted, or
    /// moved in the list, is never mistaken for the one that took its place.
    editing: Option<String>,
    name: Entity<InputState>,
    /// Whether the server is started over stdio, rather than reached by HTTP.
    is_stdio: bool,
    stdio: StdioFields,
    http: HttpFields,
    protocol: ProtocolMenu,
    save: Save,
}

impl std::fmt::Debug for AddServerForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddServerForm")
            .field("is_stdio", &self.is_stdio)
            .field("save", &self.save)
            .finish_non_exhaustive()
    }
}

impl AddServerForm {
    /// Returns the form with the design's placeholders, or prefilled.
    ///
    /// `editing` is the id of the server whose settings the form starts from
    /// and saves over; `None` adds a new one.
    pub fn new(
        state: Entity<AppState>,
        editing: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let record = editing
            .and_then(|id| state.read(cx).server_by_id(&id))
            .map(|server| server.record.clone());
        let saved = record.as_ref().map(|record| &record.spec);
        // The header says whether the form was opened or is the off
        // server's pane, which the model decides.
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let name = record.as_ref().map(|record| record.name.clone());
        let protocol = record.as_ref().map(|record| record.protocol);
        let mut form = Self {
            state,
            name: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("weather")
                    .default_value(name.unwrap_or_default())
            }),
            is_stdio: !matches!(saved, Some(ServerSpec::Http { .. })),
            stdio: StdioFields::new(saved, window, cx),
            http: HttpFields::new(saved, window, cx),
            protocol: ProtocolMenu::new(protocol.unwrap_or_default(), window, cx),
            save: Save::default(),
            editing: record.as_ref().map(|record| record.id.clone()),
        };
        if let Some(ServerSpec::Http {
            auth: AuthRef::Bearer { keyring_id },
            ..
        }) = saved
        {
            form.read_token(keyring_id.clone(), window, cx);
        }
        form
    }

    /// Whether the form edits an existing server.
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Focus the first field.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Moves the keyboard to the field most likely to need a change.
    ///
    /// It is the token of a server that refused it, otherwise the name.
    pub fn focus_fix(&self, window: &mut Window, cx: &mut Context<Self>) {
        let refused = self
            .edited(cx)
            .is_some_and(|index| self.state.read(cx).servers[index].unauthorized);
        if refused && !self.is_stdio && self.http.auth == AuthKind::Bearer {
            self.http
                .token
                .input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.focus(window, cx);
        }
    }

    /// Returns the server whose failed connect this form writes under its
    /// fields.
    ///
    /// `None` while it shows its own error instead, or no failure.
    pub fn failure_shown(&self, cx: &App) -> Option<usize> {
        let index = self.edited(cx)?;
        let failed = matches!(self.state.read(cx).servers[index].status, Status::Error(_));
        (failed && self.save.error.is_none()).then_some(index)
    }

    /// Returns a row of the form: its label, and the control beside it.
    fn field(
        &self,
        cx: &Context<Self>,
        label: &'static str,
        top: bool,
        control: impl IntoElement,
    ) -> Div {
        let theme = *tokens(cx);
        h_flex()
            .gap(px(16.))
            .when(top, Styled::items_start)
            .child(
                div()
                    .w(px(140.))
                    .flex_none()
                    .when(top, |element| element.pt(px(6.)))
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(control))
    }
}
