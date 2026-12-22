//! One row of the middle list.

use gpui_kit::component::h_flex;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::actions::EditServer;
use crate::state::{AppState, Item};
use crate::theme::tokens;
use crate::views::mono;

/// What one row is drawn from.
pub(super) struct Row<'a> {
    pub(super) index: usize,
    pub(super) item: &'a Item,
    pub(super) selected: Option<usize>,
    /// The row opens its detail (see `AppState::list_opens`).
    pub(super) opens: bool,
    /// The Server view's Settings row, the app's own.
    pub(super) settings: bool,
    /// Why a row that opens nothing does not.
    pub(super) why: &'static str,
}

/// Returns one 28px row, with the accent bar when selected.
///
/// A row that opens nothing is drawn faint and says why on hover and when
/// pressed. The Server view's Settings row is the exception, because it is the
/// app's own. Without a session it goes to the settings the pane shows, as Edit
/// Server does.
pub(super) fn item_row(row: Row<'_>, entity: &Entity<AppState>, cx: &App) -> AnyElement {
    let Row {
        index,
        item,
        selected,
        opens,
        settings,
        why,
    } = row;
    let theme = *tokens(cx);
    let is_selected = selected == Some(index);
    let entity = entity.clone();
    h_flex()
        .id(("item", index))
        .relative()
        .w_full()
        .h(px(28.))
        .px(px(12.))
        .text_color(if item.failed {
            theme.err
        } else if is_selected {
            theme.fg
        } else {
            theme.muted
        })
        .font_weight(if is_selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .when(is_selected, |element| element.bg(theme.sel))
        .when(opens, |element| {
            element
                .hover(|style| style.bg(theme.hover))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |state, cx| state.open_item(index, cx));
                })
        })
        .when(!opens && settings, |element| {
            element
                .hover(|style| style.bg(theme.hover))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(EditServer), cx);
                })
        })
        .when(!opens && !settings, |element| {
            element
                .opacity(0.5)
                .cursor_default()
                .tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
                .on_click(move |_, _, cx| crate::clip::announce_nothing(why, cx))
        })
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(6.))
                .bottom(px(6.))
                .w(px(2.))
                .when(is_selected, |element| element.bg(theme.accent)),
        )
        .gap(px(8.))
        .child(
            mono(cx, 12., item.label.clone())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        // A resource the session is subscribed to.
        .when(item.watched, |element| {
            element.child(
                mono(cx, 11., "Subscribed")
                    .flex_none()
                    .text_color(theme.muted),
            )
        })
        // An item the server added or altered since it was last selected.
        .when(item.changed, |element| {
            element.child(
                div()
                    .id(("changed", index))
                    .flex_none()
                    .size(px(7.))
                    .rounded_full()
                    .bg(theme.accent)
                    .test_support(),
            )
        })
        // The agent that made a call through the gateway.
        .children(item.agent.clone().map(|agent| {
            mono(cx, 11., agent)
                .flex_none()
                .max_w(px(96.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(theme.accent)
        }))
        .children(
            item.meta
                .clone()
                .map(|mime_type| mono(cx, 11., mime_type).flex_none().text_color(theme.muted)),
        )
        .test_support()
        .into_any_element()
}
