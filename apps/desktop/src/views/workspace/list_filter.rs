//! The filter field over the middle list.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use super::Workspace;
use crate::state::Mode;

/// The field, and what of the model it was last drawn for.
pub(super) struct ListFilter {
    pub(super) field: Entity<InputState>,
    /// The mode its placeholder was written for.
    pub(super) mode: Mode,
    /// The model's filter text.
    text: String,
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
        let text = String::new();
        (Self { field, mode, text }, typed)
    }

    /// Writes the placeholder of `mode` and the filter `text` into the field.
    ///
    /// The model empties its filter when another list or server is shown, and
    /// the field follows. It is written only when the model's text changed, so a
    /// character still being composed stays. It needs the window, so it runs in
    /// render.
    pub(super) fn show(
        &mut self,
        mode: Mode,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if text != self.text {
            text.clone_into(&mut self.text);
            if self.field.read(cx).value() != text {
                self.field.update(cx, |input, cx| {
                    input.set_value(text.to_owned(), window, cx);
                });
            }
        }
        if mode != self.mode {
            self.mode = mode;
            self.field.update(cx, |input, cx| {
                input.set_placeholder(mode.placeholder(), window, cx);
            });
        }
    }
}
