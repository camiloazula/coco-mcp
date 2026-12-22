//! One log row, collapsed or expanded.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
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
    pub(super) index: usize,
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

/// Draws a row of the log of server `server`, with its payload when open.
///
/// The server's id names the row to its folds and to its menu. Under the
/// text filter the match is marked in the agent, the method and the body,
/// the first one in each.
pub(super) fn row(
    drawn: Drawn<'_>,
    server: &SharedString,
    workspace: &Workspace,
    cx: &Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let row = drawn.row;
    let is_expanded = drawn.expanded;
    // Keyed by the row's id, not its index: the cap shifts indices.
    let id = row.row_id;
    let entity = workspace.state.clone();
    let state = workspace.state.clone();
    let server_id = server.clone();
    let line = h_flex()
        .id(("log-row", drawn.index))
        .w_full()
        .h(px(24.))
        .px(px(12.))
        .gap(px(12.))
        .text_color(if row.is_error { theme.err } else { theme.fg })
        .when(is_expanded, |line| line.bg(theme.sel))
        // A reconnect's separator: the rows above it are the previous session's.
        .when(row.session_break, |line| {
            line.border_t_1()
                .border_color(theme.hair)
                .text_color(theme.muted)
        })
        .hover(|style| style.bg(theme.hover))
        .on_click(move |_, _, cx| {
            entity.update(cx, |state, cx| state.toggle_log_row(id, cx));
        })
        .children(cells(drawn, cx))
        .test_support()
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            // A row that left the log since this frame offers nothing.
            let entries = state
                .read(cx)
                .log_row_by_id(&server_id, id)
                .map(|(row, spec)| row_entries(row, spec));
            if let Some(entries) = entries {
                clip::open_menu(entries, event.position, cx);
            }
        });
    if !is_expanded {
        return line.into_any_element();
    }
    let toggle = workspace.collapse_toggle(cx);
    let payload = json_tree(
        &row.payload,
        &workspace.folds(&toggle),
        &fold_prefix(server, id),
        Fit::Rows,
        cx,
    );
    v_flex()
        .w_full()
        .child(line)
        .child(div().px(px(12.)).pl(px(134.)).py(px(6.)).child(payload))
        .into_any_element()
}

/// Draws a row's cells: time, direction, agent, method, body and size.
fn cells(drawn: Drawn<'_>, cx: &App) -> Vec<Div> {
    let theme = *tokens(cx);
    let row = drawn.row;
    let mark = |text: &str| {
        log_search::marked(
            SharedString::from(text.to_owned()),
            crate::find::find(text, drawn.needle),
            &theme,
        )
    };
    let (body, body_hit) = match drawn.body {
        Some((text, hit)) => (text, Some(hit)),
        None => (SharedString::from(row.body.clone()), None),
    };
    let arrow_color = match row.dir {
        Dir::Out => theme.accent,
        Dir::In => theme.fg,
        Dir::Note => theme.muted,
    };
    // Once an agent has gone through the gateway, each row says whose it
    // is: the agent's name for its traffic, nothing for Coco's own.
    let agent = drawn.with_agent.then(|| {
        one_line(cell(96.))
            .text_color(theme.accent)
            .child(mark(row.agent.as_deref().unwrap_or_default()))
    });
    let mut cells = vec![
        cell(90.).text_color(theme.muted).child(row.time.clone()),
        cell(20.).text_color(arrow_color).child(row.dir.arrow()),
    ];
    cells.extend(agent);
    cells.extend([
        one_line(cell(200.)).child(mark(&row.method)),
        one_line(div().flex_1().min_w_0())
            .text_color(theme.muted)
            .child(log_search::marked(body, body_hit, &theme)),
        cell(60.)
            .text_right()
            .text_color(theme.muted)
            .child(row.size.clone()),
    ]);
    cells
}

/// Builds a cell `width` pixels wide.
fn cell(width: f32) -> Div {
    div().w(px(width)).flex_none()
}

/// Cuts the text of `cell` to one line, with an ellipsis.
fn one_line(cell: Div) -> Div {
    cell.overflow_hidden().whitespace_nowrap().text_ellipsis()
}
