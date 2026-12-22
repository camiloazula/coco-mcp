//! "Changed since last snapshot" banner above the detail pane.
//!
//! It has an expandable list of classified changes. It uses the design's `sunk`
//! row style (28px, hairline) and the existing colours: breaking in `err`,
//! compatible in `accent`, cosmetic in `muted`.

use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use mcp_diff::{Change, ItemKind, Severity};

use serde_json::Value;

use crate::clip;
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree_rc};
use crate::views::{Workspace, fold_icon, mono, tree_section};

/// Returns the banner for the selected server, when its last connect found changes.
pub(crate) fn render(workspace: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let diff = state.visible_diff()?.clone();
    let expanded = state
        .server()
        .is_some_and(|server| server.banner.is_expanded);
    let server_name = state
        .server()
        .map(|server| server.record.name.clone())
        .unwrap_or_default();
    let summary_color = if diff.has_breaking() {
        theme.err
    } else {
        theme.accent
    };
    let title = state
        .server()
        .and_then(|server| server.banner.baseline.clone())
        .map_or_else(
            || "Changed since last snapshot".to_owned(),
            |baseline| format!("Compared with {baseline}"),
        );

    let row = h_flex()
        .h(px(28.))
        .flex_none()
        .px(px(24.))
        .gap(px(12.))
        .bg(theme.sunk)
        .border_b_1()
        .border_color(theme.hair)
        .child(div().text_size(px(12.)).text_color(theme.fg).child(title))
        .child(mono(cx, 11., diff.summary()).text_color(summary_color))
        .child(div().flex_1())
        // The change list is what goes into a changelog or a pull request,
        // so it copies as Markdown rather than as the classifier's JSON.
        .child(clip::copy_button(
            cx,
            "diff-copy",
            "Copy the changes as Markdown",
            "changes",
            mcp_exchange::diff_markdown(&server_name, &diff),
        ))
        .child(
            div()
                .id("diff-details")
                .text_size(px(12.))
                .text_color(theme.muted)
                .hover(|style| style.text_color(theme.fg))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.state
                        .update(cx, crate::state::AppState::toggle_diff_details);
                }))
                .child(if expanded { "Hide" } else { "Details" })
                .test_support(),
        )
        .child(
            div()
                .id("diff-dismiss")
                .text_size(px(13.))
                .text_color(theme.muted)
                .hover(|style| style.text_color(theme.fg))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.state.update(cx, crate::state::AppState::dismiss_diff);
                }))
                .child("×")
                .test_support(),
        );

    let list = expanded.then(|| {
        v_flex()
            .id("diff-list")
            .flex_none()
            .max_h(px(220.))
            .overflow_y_scroll()
            .bg(theme.sunk)
            .border_b_1()
            .border_color(theme.hair)
            .py(px(4.))
            .children(
                diff.changes()
                    .iter()
                    .enumerate()
                    .map(|(i, change)| change_row(workspace, i, change, cx)),
            )
    });

    Some(
        v_flex()
            .flex_none()
            .child(row)
            .children(list)
            .into_any_element(),
    )
}

/// Returns a key that identifies a change across renders and across servers.
///
/// The open row is then remembered by what it says rather than by its position.
fn change_key(change: &Change) -> String {
    format!(
        "{}:{}:{}",
        change.severity.label(),
        change.name,
        change.path
    )
}

pub(crate) fn change_row(
    workspace: &Workspace,
    index: usize,
    change: &Change,
    cx: &Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let color = match change.severity {
        Severity::Breaking => theme.err,
        Severity::Compatible => theme.accent,
        Severity::Cosmetic => theme.muted,
    };
    let kind = match change.kind {
        ItemKind::Server => "Server",
        ItemKind::Tool => "Tool",
        ItemKind::Resource => "Resource",
        ItemKind::ResourceTemplate => "Template",
        ItemKind::Prompt => "Prompt",
    };
    // Only a change that carries values expands; the others keep the column
    // alignment with an empty slot.
    let key = change_key(change);
    let expandable = change.before.is_some() || change.after.is_some();
    let open = expandable && workspace.expanded_change.as_deref() == Some(key.as_str());
    let line = h_flex()
        .h(px(24.))
        .px(px(24.))
        .gap(px(12.))
        .child(if expandable {
            fold_icon(open, cx).into_any_element()
        } else {
            div().w(px(14.)).flex_none().into_any_element()
        })
        .child(
            mono(cx, 11., crate::views::capitalized(change.severity.label()))
                .w(px(76.))
                .flex_none()
                .text_color(color),
        )
        .child(
            mono(
                cx,
                12.,
                if change.kind == ItemKind::Server {
                    "Server".to_owned()
                } else {
                    format!("{kind} {}", change.name)
                },
            )
            .flex_none()
            .text_color(theme.fg)
            .font_weight(FontWeight::MEDIUM),
        )
        .when(!change.path.is_empty(), |element| {
            element.child(mono(cx, 11., change.path.clone()).text_color(theme.muted))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(crate::views::capitalized(&change.summary)),
        );

    // mcp-diff carries the old and new values for most changes; without this
    // the banner can only say that something changed, never what it became.
    if !expandable {
        return line.into_any_element();
    }
    let clicked = key.clone();
    let line = line
        .id(("diff-row", index))
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.expanded_change = (this.expanded_change.as_deref() != Some(clicked.as_str()))
                .then(|| clicked.clone());
            cx.notify();
        }))
        .test_support();
    if !open {
        return line.into_any_element();
    }
    let toggle = workspace.collapse_toggle(cx);
    let folds = workspace.folds(&toggle);
    let value = |label: &'static str, capability: &Option<Value>, prefix: String| {
        capability.as_ref().map(|value| {
            let value = Rc::new(value.clone());
            let body = json_tree_rc(value.clone(), &folds, &prefix, Fit::Rows, cx);
            tree_section(
                cx,
                label,
                SharedString::from(format!("{prefix}-copy")),
                value,
                body,
            )
        })
    };
    v_flex()
        .w_full()
        .child(line)
        .child(
            v_flex()
                .px(px(24.))
                .pl(px(112.))
                .py(px(6.))
                .gap(px(8.))
                .children(value("before", &change.before, format!("before:{key}")))
                .children(value("after", &change.after, format!("after:{key}"))),
        )
        .into_any_element()
}
