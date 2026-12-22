//! Left column: servers and the Tools / Resources / Prompts switch.
//!
//! Sidebar 200px, `sunk`, rows 28px, padding 0 12px.

mod server_actions;
mod server_row;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div,
    px,
};

use crate::actions::{MoveDown, MoveUp, Open, Reconnect, SERVER_LIST};
use crate::state::{Mode, Screen, Status};
use crate::theme::tokens;
use crate::views::{Workspace, mono, muted};
use server_actions::server_actions;
use server_row::server_row;

/// Draws the sidebar, whose server list holds `focus`.
pub(crate) fn render(
    workspace: &Workspace,
    focus: &FocusHandle,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let servers = &workspace.state.read(cx).servers;
    let rows: Vec<AnyElement> = (0..servers.len())
        .map(|index| server_row(workspace, index, cx))
        .collect();
    let modes: Vec<AnyElement> = Mode::ALL
        .iter()
        .enumerate()
        .map(|(index, &mode)| mode_row(workspace, index, mode, cx))
        .collect();
    let header = h_flex()
        .justify_between()
        .items_center()
        .px(px(12.))
        .pb(px(6.))
        .text_size(px(11.))
        .text_color(theme.muted)
        .child("SERVERS")
        .child(div().flex_1())
        .child(server_actions(workspace, cx));
    on_keys(v_flex().id("sidebar").key_context(SERVER_LIST), cx)
        .track_focus(focus)
        .h_full()
        .w_full()
        .py(px(12.))
        .bg(theme.sunk)
        .child(header)
        .when(rows.is_empty(), |element| {
            element.child(muted(cx, 12., "No servers").px(px(12.)).py(px(6.)))
        })
        // The servers scroll; the mode switch stays at the bottom.
        .child(
            v_flex()
                .id("server-rows")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&workspace.scrolls.servers)
                .children(rows)
                .test_support(),
        )
        .children(modes)
        .into_any_element()
}

/// Makes `sidebar` answer the keys of the server list.
fn on_keys(sidebar: Stateful<Div>, cx: &Context<Workspace>) -> Stateful<Div> {
    sidebar
        .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
            this.state.update(cx, |state, cx| state.move_server(-1, cx));
        }))
        .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
            this.state.update(cx, |state, cx| state.move_server(1, cx));
        }))
        .on_action(cx.listener(|this, _: &Open, _, cx| {
            this.state.update(cx, |state, cx| {
                if let Some(index) = state.selected_server
                    && matches!(state.servers[index].status, Status::Off | Status::Error(_))
                {
                    state.connect(index, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &Reconnect, _, cx| {
            this.state.update(cx, |state, cx| {
                if let Some(index) = state.selected_server {
                    state.connect(index, cx);
                }
            });
        }))
}

/// Draws the row that shows `mode`'s list, with its count.
fn mode_row(
    workspace: &Workspace,
    index: usize,
    mode: Mode,
    cx: &Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let active = state.listing.mode == mode && state.form.screen != Screen::AddServer;
    let count = state.count(mode).map(|n| n.to_string()).unwrap_or_default();
    // A count that is low because a list failed must not read as the truth.
    let count_color = if state.list_failures(mode).is_empty() {
        theme.muted
    } else {
        theme.err
    };
    let entity = workspace.state.clone();
    h_flex()
        .id(("mode", index))
        .h(px(28.))
        .px(px(12.))
        .justify_between()
        .text_color(if active { theme.fg } else { theme.muted })
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .hover(|style| style.bg(theme.hover))
        .on_click(move |_, _, cx| {
            entity.update(cx, |state, cx| state.set_mode(mode, cx));
        })
        .child(div().text_size(px(13.)).child(mode.label()))
        .child(mono(cx, 11., count).text_color(count_color))
        .test_support()
        .into_any_element()
}
