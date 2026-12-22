//! One log row, collapsed or expanded.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use super::log_search;
use crate::clip;
use crate::state::{Dir, LogRow};
use crate::theme::tokens;
use crate::views::Workspace;
use crate::views::json::{Fit, json_tree};
use crate::views::log::log_list::fold_prefix;
use crate::views::log::log_menu::row_entries;

/// A row as the drawer draws it.
pub(super) struct Drawn<'a> {
    /// Its index in its server's log.
    pub(super) ix: usize,
    pub(super) row: &'a LogRow,
    /// Whether its payload is open under it.
    pub(super) expanded: bool,
    /// Whether the log has an agent column.
    pub(super) with_agent: bool,
    /// The text filter the row passed, lowercase; empty when it is off.
    pub(super) needle: &'a str,
    /// What the body cell shows under the filter, when the match is there.
    pub(super) body: Option<log_search::Marked>,
}

/// A row of the log of the server with id `server`, which names the row to
/// its folds and to its menu. Under the text filter the match is marked in
/// the agent, the method and the body, the first one in each.
pub(super) fn row(
    drawn: Drawn<'_>,
    server: &SharedString,
    ws: &Workspace,
    cx: &Context<Workspace>,
) -> AnyElement {
    let Drawn {
        ix,
        row,
        expanded,
        with_agent,
        needle,
        body,
    } = drawn;
    let t = *tokens(cx);
    let mark = |text: &str| {
        log_search::marked(
            SharedString::from(text.to_owned()),
            crate::find::find(text, needle),
            &t,
        )
    };
    let (body, body_hit) = match body {
        Some((text, hit)) => (text, Some(hit)),
        None => (SharedString::from(row.body.clone()), None),
    };
    let entity = ws.state.clone();
    let arrow_color = match row.dir {
        Dir::Out => t.accent,
        Dir::In => t.fg,
        Dir::Note => t.muted,
    };
    // Keyed by the row's id, not its index: the cap shifts indices.
    let id = row.row_id;
    let line = h_flex()
        .id(("log-row", ix))
        .w_full()
        .h(px(24.))
        .px(px(12.))
        .gap(px(12.))
        .text_color(if row.is_error { t.err } else { t.fg })
        .when(expanded, |el| el.bg(t.sel))
        // A reconnect's separator: the rows above it are the previous session's.
        .when(row.session_break, |el| {
            el.border_t_1().border_color(t.hair).text_color(t.muted)
        })
        .hover(|s| s.bg(t.hover))
        .on_click(move |_, _, cx| {
            entity.update(cx, |s, cx| s.toggle_log_row(id, cx));
        })
        .child(
            div()
                .w(px(90.))
                .flex_none()
                .text_color(t.muted)
                .child(row.time.clone()),
        )
        .child(
            div()
                .w(px(20.))
                .flex_none()
                .text_color(arrow_color)
                .child(row.dir.arrow()),
        )
        // Once an agent has gone through the gateway, each row says whose it
        // is: the agent's name for its traffic, nothing for Coco's own.
        .when(with_agent, |el| {
            el.child(
                div()
                    .w(px(96.))
                    .flex_none()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(t.accent)
                    .child(mark(row.agent.as_deref().unwrap_or_default())),
            )
        })
        .child(
            div()
                .w(px(200.))
                .flex_none()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(mark(&row.method)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(t.muted)
                .child(log_search::marked(body, body_hit, &t)),
        )
        .child(
            div()
                .w(px(60.))
                .flex_none()
                .text_right()
                .text_color(t.muted)
                .child(row.size.clone()),
        )
        .test_support();
    let state = ws.state.clone();
    let server_id = server.clone();
    let line = line
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            // A row that left the log since this frame offers nothing.
            let entries = state
                .read(cx)
                .log_row_by_id(&server_id, id)
                .map(|(row, spec)| row_entries(row, spec));
            if let Some(entries) = entries {
                clip::open_menu(entries, event.position, cx);
            }
        })
        .into_any_element();
    if expanded {
        let toggle = ws.collapse_toggle(cx);
        v_flex()
            .w_full()
            .child(line)
            .child(div().px(px(12.)).pl(px(134.)).py(px(6.)).child(json_tree(
                &row.payload,
                &ws.folds(&toggle),
                &fold_prefix(server, id),
                Fit::Rows,
                cx,
            )))
            .into_any_element()
    } else {
        line
    }
}
