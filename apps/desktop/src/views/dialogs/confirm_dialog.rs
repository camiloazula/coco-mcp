//! Confirmation before something that cannot be undone.
//!
//! It asks before deleting a server, clearing its call history or forgetting
//! its credentials. It has the same overlay chrome as the request dialog; the
//! destructive button uses the `err` token.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, hsla, px,
};

use crate::actions::{DIALOG, DialogAccept};
use crate::state::Confirm;
use crate::theme::tokens;
use crate::views::{Workspace, muted};

/// What the dialog says before something that cannot be undone.
struct Warning {
    /// The heading.
    title: &'static str,
    /// The question the two buttons answer.
    question: String,
    /// What is lost and what stays.
    consequence: &'static str,
    /// The word on the button that goes ahead.
    action: &'static str,
}

impl Warning {
    /// Returns the words for `confirm` on the server called `name`.
    fn of(confirm: Confirm, name: &str) -> Self {
        match confirm {
            Confirm::Delete(_) => Self {
                title: "Delete server",
                question: format!("Are you sure you want to delete the MCP server “{name}”?"),
                consequence: "Its call history, snapshots and stored secret are deleted too. This cannot be undone.",
                action: "Delete",
            },
            Confirm::ClearHistory(_) => Self {
                title: "Clear history",
                question: format!("Delete every recorded call of “{name}”?"),
                consequence: "The server, its snapshots and its credentials stay. This cannot be undone.",
                action: "Clear",
            },
            Confirm::ForgetCredentials(_) => Self {
                title: "Forget credentials",
                question: format!("Remove the stored credentials of “{name}”?"),
                consequence: "The server stays; it asks for a token or an authorization on its next connect.",
                action: "Forget",
            },
        }
    }
}

/// Returns the overlay, when a confirmation is pending.
pub(crate) fn render(
    workspace: &mut Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    let theme = *tokens(cx);
    let Warning {
        title,
        question,
        consequence,
        action,
    } = {
        let state = workspace.state.read(cx);
        let confirm = state.confirm?;
        let name = &state.servers.get(confirm.server())?.record.name;
        Warning::of(confirm, name)
    };
    let card = v_flex()
        .id("confirm-dialog")
        .key_context(DIALOG)
        .track_focus(&workspace.keyboard.dialog)
        .on_action(cx.listener(|this, _: &DialogAccept, _, cx| {
            this.state.update(cx, crate::state::AppState::confirm);
        }))
        .w(px(440.))
        .bg(theme.bg)
        .border_1()
        .border_color(theme.hair)
        .rounded(px(3.))
        .child(
            h_flex()
                .h(px(36.))
                .flex_none()
                .px(px(16.))
                .border_b_1()
                .border_color(theme.hair)
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.fg)
                        .child(title),
                ),
        )
        .child(
            v_flex()
                .px(px(16.))
                .py(px(12.))
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.fg)
                        .child(question),
                )
                .child(muted(cx, 12., consequence)),
        )
        .child(
            h_flex()
                .h(px(44.))
                .flex_none()
                .px(px(16.))
                .gap(px(16.))
                .justify_end()
                .border_t_1()
                .border_color(theme.hair)
                .child(
                    div()
                        .id("confirm-cancel")
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .hover(|style| style.text_color(theme.fg))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state
                                .update(cx, crate::state::AppState::cancel_confirm);
                        }))
                        .child("Cancel")
                        .test_support(),
                )
                .child(
                    h_flex()
                        .id("confirm-accept")
                        .h(px(24.))
                        .px(px(12.))
                        .rounded(px(3.))
                        .bg(theme.err)
                        .text_color(theme.on_accent)
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.update(cx, crate::state::AppState::confirm);
                        }))
                        .child(action)
                        .test_support(),
                ),
        )
        .test_support();
    Some(
        div()
            .id("confirm-overlay")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.5))
            .child(card)
            .into_any_element(),
    )
}
