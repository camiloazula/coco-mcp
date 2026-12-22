//! What the app says when a server could not deliver a list it advertised.
//!
//! The session is kept, the list is empty, and the reason is shown where its
//! items would have been.

use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled,
    TestSupportExt as _, div, px,
};
use mcp_core::ListFailure;

use crate::theme::tokens;

/// Returns a notice at the top of the list column, one entry per failed list.
///
/// `None` when every list behind the mode was read.
pub(super) fn list_notice(failures: &[ListFailure], cx: &App) -> Option<AnyElement> {
    if failures.is_empty() {
        return None;
    }
    let theme = tokens(cx);
    Some(
        v_flex()
            .id("list-failure")
            .px(px(12.))
            .py(px(6.))
            .gap(px(2.))
            .children(failures.iter().map(|failure| {
                v_flex()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.err)
                            .child(format!("{} failed", failure.method)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.err)
                            .whitespace_normal()
                            .child(failure.error.clone()),
                    )
            }))
            .test_support()
            .into_any_element(),
    )
}

/// Returns the detail pane of a mode a failed list left with no items.
///
/// It says why there is nothing to select. It has the same layout as the pane
/// of a server that is not connected.
pub(crate) fn detail_note(noun: &str, failures: &[ListFailure], cx: &App) -> AnyElement {
    let theme = tokens(cx);
    v_flex()
        .id("list-failure-detail")
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .text_color(theme.muted)
        .child(
            div()
                .text_size(px(15.))
                .text_color(theme.fg)
                .child(format!("Could not list {noun}")),
        )
        .children(failures.iter().map(|failure| {
            div()
                .text_size(px(13.))
                .text_center()
                .max_w(px(480.))
                .text_color(theme.err)
                .child(format!("{}: {}", failure.method, failure.error))
        }))
        .test_support()
        .into_any_element()
}
