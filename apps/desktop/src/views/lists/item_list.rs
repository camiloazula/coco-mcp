//! Middle column: filter row and item rows. 280px wide.
//!
//! Rows are a uniform 28px, so they are drawn by gpui's `uniform_list`: only
//! the rows in view are built, however long the list.

mod filter_row;
mod item_row;

use std::ops::Range;

use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, ScrollStrategy, Stateful, Styled, TestSupportExt as _, Window, px, uniform_list,
};

use super::list_failures::list_notice;
use crate::actions::{ITEM_LIST, MoveDown, MoveUp, Open};
use crate::state::{AppState, Mode, SETTINGS_SECTION, Status};
use crate::views::{Workspace, muted};
use filter_row::filter_row;
use item_row::{Row, item_row};

/// Draws the list column.
pub(crate) fn render(
    workspace: &Workspace,
    filter: &Entity<InputState>,
    focus: &FocusHandle,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let state = workspace.state.read(cx);
    // Above the rows rather than among them: every row is sized from the first.
    let notice = list_notice(&state.list_failures(state.listing.mode), cx);
    let body = if state.history_reading() {
        note_row(cx, "history-loading", "Reading history…")
    } else if state.items().is_empty() {
        note_row(cx, "list-empty", empty_text(state))
    } else {
        rows(workspace, cx)
    };
    on_keys(v_flex().id("item-list").key_context(ITEM_LIST), cx)
        .track_focus(focus)
        .h_full()
        .w_full()
        .child(filter_row(workspace, filter, cx))
        .children(notice)
        .children(stale_note(workspace, cx))
        .child(body)
        .into_any_element()
}

/// Makes `list` answer the keys that move and open the selection.
fn on_keys(list: Stateful<Div>, cx: &Context<Workspace>) -> Stateful<Div> {
    list.on_action(cx.listener(|this, _: &MoveUp, _, cx| {
        this.state.update(cx, |state, cx| state.move_item(-1, cx));
        reveal_selection(this, cx);
    }))
    .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
        this.state.update(cx, |state, cx| state.move_item(1, cx));
        reveal_selection(this, cx);
    }))
    // Enter selects the first row, or on a selected one moves the
    // keyboard into its first field, where ⌘⏎ sends. Rows that open
    // nothing leave the pane its settings: Enter goes there instead.
    .on_action(cx.listener(|this, _: &Open, window, cx| {
        if !this.state.read(cx).list_opens() {
            this.focus_settings_pane(window, cx);
        } else if this.state.read(cx).listing.selected.is_none() {
            this.state.update(cx, |state, cx| state.move_item(1, cx));
            reveal_selection(this, cx);
        } else {
            this.focus_detail(window, cx);
        }
    }))
}

/// Draws the note that the rows are the last connection's, when they are.
///
/// Without a session the rows are shown, not opened. The note goes with the
/// settings pane, whose Connect it names; while connecting, the rows are
/// only waited on.
fn stale_note(workspace: &Workspace, cx: &App) -> Option<impl IntoElement> {
    let state = workspace.state.read(cx);
    // The Server view's Settings row is the app's own, not something a
    // connection declared.
    let is_declared = state
        .items()
        .iter()
        .any(|item| state.listing.mode != Mode::Server || item.name != SETTINGS_SECTION);
    (state.settings_pane().is_some() && is_declared).then(|| {
        muted(cx, 11., "From the last connection. Connect to open one.")
            .id("list-stale")
            .px(px(12.))
            .pt(px(8.))
            .whitespace_normal()
            .test_support()
    })
}

/// Draws the rows in view of the shown list.
fn rows(workspace: &Workspace, cx: &Context<Workspace>) -> AnyElement {
    uniform_list(
        "item-rows",
        workspace.state.read(cx).items().len(),
        cx.processor(|this, range: Range<usize>, _window, cx| {
            let state = this.state.read(cx);
            let items = state.items();
            let opens = state.list_opens();
            let selected = state.listing.selected.filter(|_| opens);
            let server_view = state.listing.mode == Mode::Server;
            // What a faint row says when hovered or pressed.
            let why = if state.server().map(|server| &server.status) == Some(&Status::Connecting) {
                "The server is connecting"
            } else {
                "Connect the server to open it"
            };
            range
                .filter_map(|index| {
                    let item = items.get(index)?;
                    let settings = server_view && item.name == SETTINGS_SECTION;
                    let row = Row {
                        index,
                        item,
                        selected,
                        opens,
                        settings,
                        why,
                    };
                    Some(item_row(row, &this.state, cx))
                })
                .collect::<Vec<_>>()
        }),
    )
    .track_scroll(&workspace.scrolls.items)
    .w_full()
    .flex_1()
    .min_h_0()
    .py(px(6.))
    .test_support()
    .into_any_element()
}

/// Returns what an empty list says.
fn empty_text(state: &AppState) -> String {
    if !state.listing.filter.is_empty() && state.items_total() > 0 {
        "Nothing matches the filter".to_owned()
    } else if state.listing.mode == Mode::History {
        "No calls recorded yet".to_owned()
    } else {
        format!("No {}", state.listing.mode.label().to_lowercase())
    }
}

/// Returns one muted 28px line where the rows would be.
fn note_row(cx: &App, id: &'static str, text: impl Into<gpui_kit::SharedString>) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .py(px(6.))
        .child(
            muted(cx, 12., text)
                .id(id)
                .flex()
                .items_center()
                .h(px(28.))
                .px(px(12.))
                .test_support(),
        )
        .into_any_element()
}

/// Scrolls the selected row into view when it moved off screen.
///
/// A key or a selection by name moved it. A row already in view stays where it
/// is.
pub(crate) fn reveal_selection(workspace: &Workspace, cx: &App) {
    if let Some(index) = workspace.state.read(cx).listing.selected {
        workspace
            .scrolls
            .items
            .scroll_to_item(index, ScrollStrategy::Nearest);
    }
}
