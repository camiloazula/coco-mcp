//! One server of the sidebar: its status dot, its name and its plug.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::clip;
use crate::state::{Screen, Status};
use crate::theme::tokens;
use crate::views::{Workspace, mono};

/// Draws the row of server `index`.
///
/// A click selects the server. The second click of a double click connects
/// or disconnects it.
pub(super) fn server_row(
    workspace: &Workspace,
    index: usize,
    cx: &Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let record = &state.servers[index].record;
    let is_selected = state.selected_server == Some(index);
    let is_shown = is_selected && state.form.screen != Screen::AddServer;
    let entity = workspace.state.clone();
    // The row's own record, so a right-click on a server that is not
    // the selected one still copies that server.
    let config = mcp_exchange::client_config(std::slice::from_ref(record)).text();
    h_flex()
        .id(("server", index))
        .h(px(28.))
        .px(px(12.))
        .gap(px(10.))
        .text_color(if is_selected { theme.fg } else { theme.muted })
        .font_weight(if is_selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .when(is_shown, |row| row.bg(theme.sel))
        .hover(|style| style.bg(theme.hover))
        .on_click(move |event, _, cx| {
            entity.update(cx, |state, cx| {
                state.select_server(index, cx);
                if event.click_count() == 2 {
                    state.toggle_connection(index, cx);
                }
            });
        })
        .child(status_dot(&state.servers[index].status, cx))
        .child(
            mono(cx, 12., record.name.clone())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .child(plug(workspace, index, cx))
        .test_support()
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            clip::open_menu(
                vec![clip::MenuEntry::new(
                    "Copy server config",
                    "config",
                    config.clone(),
                )],
                event.position,
                cx,
            );
        })
        .into_any_element()
}

/// Draws a server's status as a dot, a ring while it connects.
fn status_dot(status: &Status, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    // The ring has the connected colour: on its way, not off.
    let color = match status {
        Status::Connected | Status::Connecting => theme.accent,
        Status::Error(_) => theme.err,
        Status::Off => theme.hair,
    };
    let dot = div().flex_none().size(px(7.)).rounded_full();
    if *status == Status::Connecting {
        dot.border_1().border_color(color)
    } else {
        dot.bg(color)
    }
}

/// Draws the plug at the row's end, which connects or disconnects in one click.
fn plug(workspace: &Workspace, index: usize, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    let (icon, caption) = match workspace.state.read(cx).servers[index].status {
        Status::Connected => (IconName::Unplug, "Disconnect"),
        Status::Connecting => (IconName::Unplug, "Connecting…"),
        Status::Off | Status::Error(_) => (IconName::Plug, "Connect"),
    };
    let entity = workspace.state.clone();
    div()
        .id(("server-plug", index))
        .flex_none()
        .p(px(2.))
        .text_color(theme.muted)
        .hover(move |style| style.text_color(theme.fg))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(caption).build(window, cx))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            entity.update(cx, |state, cx| state.toggle_connection(index, cx));
        })
        .child(Icon::new(icon).with_size(px(12.)))
        .test_support()
}
