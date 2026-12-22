//! The actions beside the SERVERS title: add, edit and delete.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::state::{AppState, Screen};
use crate::theme::tokens;
use crate::views::Workspace;

/// Draws the actions that apply to the selected server, after "Add server".
///
/// Delete needs a selected server. Edit needs one whose settings are not on
/// screen already.
pub(super) fn server_actions(workspace: &Workspace, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let has_selection = state.selected_server.is_some() && state.form.screen != Screen::AddServer;
    let is_editable = has_selection && state.settings_pane().is_none();
    let add = action("add-server", IconName::Plus, "Add server", theme.fg, cx)
        .on_click(cx.listener(|this, _, window, cx| this.open_add_server(window, cx)))
        .test_support();
    h_flex()
        .gap(px(8.))
        .child(add)
        .when(is_editable, |row| {
            row.child(
                action("edit-server", IconName::Pencil, "Edit server", theme.fg, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state.update(cx, AppState::show_edit_selected);
                    }))
                    .test_support(),
            )
        })
        .when(has_selection, |row| {
            row.child(
                action(
                    "delete-server",
                    IconName::Trash,
                    "Delete server",
                    theme.err,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.state.update(cx, AppState::request_delete_selected);
                }))
                .test_support(),
            )
        })
}

/// Draws an icon with a hover caption, coloured `hover_color` under the pointer.
fn action(
    id: &'static str,
    icon: IconName,
    caption: &'static str,
    hover_color: Hsla,
    cx: &App,
) -> Stateful<Div> {
    let muted = tokens(cx).muted;
    div()
        .id(id)
        .p(px(2.))
        .text_color(muted)
        .hover(move |style| style.text_color(hover_color))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(caption).build(window, cx))
        .child(Icon::new(icon).with_size(px(12.)).text_color(muted))
}
