//! What the detail pane shows with nothing to detail.
//!
//! There is no server, the server is connecting, or nothing is selected.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::theme::tokens;
use crate::views::{Workspace, accent_button, kbd};

pub(super) fn centered_note(cx: &App, text: impl Into<SharedString>) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .text_color(tokens(cx).muted)
        .child(text.into())
        .into_any_element()
}

/// Returns the "No servers yet" screen from the design.
pub(super) fn empty_state(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let theme = *tokens(cx);
    let entity = workspace.state.clone();
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .text_color(theme.muted)
        .child(div().text_size(px(15.)).text_color(theme.fg).child("No servers yet"))
        .child(
            div()
                .text_size(px(13.))
                .text_center()
                .max_w(px(320.))
                .child("Add a stdio command or an HTTP endpoint to start inspecting tools, resources and prompts."),
        )
        .child(
            h_flex()
                .gap(px(16.))
                .mt(px(12.))
                .child(
                    accent_button(cx, "Add server", 26.)
                        .id("empty-add-server")
                        .on_click(move |_, _, cx| {
                            entity.update(cx, crate::state::AppState::show_add_server);
                        }),
                )
                .child(kbd(cx, "⌘N")),
        )
}
