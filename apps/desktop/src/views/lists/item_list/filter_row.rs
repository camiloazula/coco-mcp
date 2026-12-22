//! The row above the list: the filter, the count and the list's actions.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, TestSupportExt as _, div, px,
};

use crate::state::{AppState, Mode};
use crate::theme::tokens;
use crate::views::{Workspace, mono};

/// Draws the filter with the count and the actions of the shown list.
pub(super) fn filter_row(
    workspace: &Workspace,
    filter: &Entity<InputState>,
    cx: &Context<Workspace>,
) -> impl IntoElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    // The History list clears from where it is read, not only from the menu.
    let is_clearable =
        state.listing.mode == Mode::History && !state.history_reading() && state.items_total() > 0;
    // Lists of what the server declared can name their rows either way.
    let has_two_names = matches!(
        state.listing.mode,
        Mode::Tools | Mode::Resources | Mode::Prompts
    );
    h_flex()
        .h(px(36.))
        .flex_none()
        .px(px(12.))
        .gap(px(8.))
        .border_b_1()
        .border_color(theme.hair)
        .text_color(theme.muted)
        .child(
            Icon::new(gpui_kit::component::IconName::Search)
                .with_size(px(13.))
                .text_color(theme.muted),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(filter)
                    .id("filter")
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .w_full(),
            ),
        )
        .child(mono(cx, 11., state.list_count()))
        .when(has_two_names, |row| {
            row.child(names_button(state.preferences.display_names, cx))
        })
        .when(is_clearable, |row| row.child(clear_button(cx)))
}

/// Draws the switch between identifiers and display names.
///
/// It is in the accent colour while the rows show display names. The
/// caption says what a click does.
fn names_button(on: bool, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    let caption = if on {
        "Show identifiers"
    } else {
        "Show display names"
    };
    div()
        .id("display-names")
        .p(px(2.))
        .text_color(if on { theme.accent } else { theme.muted })
        .hover(move |style| style.text_color(if on { theme.accent } else { theme.fg }))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(caption).build(window, cx))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_display_names(!on, cx));
        }))
        .child(Icon::new(IconName::Tag).with_size(px(12.)))
        .test_support()
}

/// Draws the button that clears the history, after asking.
fn clear_button(cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    div()
        .id("clear-history")
        .p(px(2.))
        .text_color(theme.muted)
        .hover(|style| style.text_color(theme.err))
        .cursor_pointer()
        .tooltip(|window, cx| Tooltip::new("Clear history… (asks first)").build(window, cx))
        .on_click(cx.listener(|this, _, _, cx| {
            this.state.update(cx, AppState::request_clear_history);
        }))
        .child(Icon::new(IconName::Trash).with_size(px(12.)))
        .test_support()
}
