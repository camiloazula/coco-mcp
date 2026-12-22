//! The response's header: method, status and time, and its controls.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use super::Shown;
use super::response_labels::{elapsed_label, meta, running_label};
use crate::calls::ResponseStatus;
use crate::clip;
use crate::state::AppState;
use crate::theme::tokens;
use crate::views::copy::clipboard::copy_response;
use crate::views::{Workspace, kbd, mono, muted};

/// Draws the header, which is the toggle, like the log drawer's.
///
/// A click on it collapses the body to the header or shows it again. The
/// button at the right does the same for those who look for one.
pub(super) fn response_header(
    shown: &Shown<'_>,
    prefix: &str,
    open: bool,
    cx: &Context<Workspace>,
) -> impl IntoElement {
    let theme = *tokens(cx);
    let chevron = if open {
        gpui_kit::component::IconName::ChevronDown
    } else {
        gpui_kit::component::IconName::ChevronRight
    };
    let title = h_flex()
        .gap(px(12.))
        .items_center()
        .child(
            div().w(px(10.)).text_color(theme.muted).child(
                Icon::new(chevron)
                    .with_size(px(10.))
                    .text_color(theme.muted),
            ),
        )
        .child(div().text_size(px(12.)).child("Response"))
        .child(muted(cx, 11., meta(shown)));
    h_flex()
        .id("response-header")
        .h(px(36.))
        .flex_none()
        .px(px(24.))
        .justify_between()
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click(cx.listener(|workspace, _, _, cx| {
            workspace.state.update(cx, AppState::toggle_response);
        }))
        .child(title)
        .child(controls(shown, prefix, open, cx))
        .test_support()
}

/// Draws the controls at the right: Cancel, Copy, the time and the toggle.
fn controls(
    shown: &Shown<'_>,
    prefix: &str,
    open: bool,
    cx: &Context<Workspace>,
) -> impl IntoElement {
    let theme = *tokens(cx);
    let is_pending = shown.status == ResponseStatus::Pending;
    let elapsed = match (is_pending, shown.started) {
        (true, Some(started)) => running_label(started.elapsed()),
        (true, None) => "…".to_string(),
        (false, _) => elapsed_label(shown.elapsed),
    };
    let (toggle_icon, toggle_caption) = if open {
        (IconName::PanelBottomClose, "Hide the response")
    } else {
        (IconName::PanelBottomOpen, "Show the response")
    };
    let toggle = clip::icon_button(cx, "toggle-response", toggle_icon, toggle_caption)
        .on_click(cx.listener(|workspace, _, _, cx| {
            workspace.state.update(cx, AppState::toggle_response);
        }))
        .test_support();
    h_flex()
        .id("response-controls")
        .h_full()
        .gap(px(10.))
        .items_center()
        // A click on a control, or between them, must not reach the
        // header toggle.
        .on_click(|_, _, cx| cx.stop_propagation())
        .when(is_pending, |row| row.child(cancel(cx)).child(kbd(cx, "⌘.")))
        .children(shown.has_body().then(|| {
            clip::icon_button(
                cx,
                SharedString::from(format!("{prefix}-copy")),
                IconName::Copy,
                "Copy the whole response",
            )
            .on_click(cx.listener(|workspace, _, _, cx| copy_response(workspace, cx)))
            .test_support()
        }))
        .child(mono(cx, 11., elapsed).text_color(theme.muted))
        .child(toggle)
}

/// Draws the control that stops waiting and tells the server so.
fn cancel(cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    div()
        .id("cancel-call")
        .text_size(px(12.))
        .text_color(theme.muted)
        .hover(|style| style.text_color(theme.fg))
        .cursor_pointer()
        .child("Cancel")
        .on_click(cx.listener(|workspace, _, _, cx| {
            workspace.state.update(cx, AppState::cancel_response);
        }))
        .test_support()
}
