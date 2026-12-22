//! The filter field over the middle list.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use super::Workspace;
use crate::state::Mode;

/// The field, and the mode its placeholder was written for.
pub(super) struct ListFilter {
    pub(super) field: Entity<InputState>,
    pub(super) mode: Mode,
}

impl ListFilter {
    /// Returns the field, and what hands its text to the model as it is typed.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> (Self, Subscription) {
        let mode = Mode::Tools;
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(mode.placeholder()));
        let typed = cx.subscribe_in(
            &field,
            window,
            |this, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.state
                        .update(cx, |state, cx| state.set_filter(text, cx));
                }
            },
        );
        (Self { field, mode }, typed)
    }

    /// Writes the placeholder of `mode`, unless the field has it already.
    ///
    /// It needs the window, so it runs in render.
    pub(super) fn show_mode(
        &mut self,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if mode != self.mode {
            self.mode = mode;
            self.field.update(cx, |input, cx| {
                input.set_placeholder(mode.placeholder(), window, cx);
            });
        }
    }
}
