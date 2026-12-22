//! The drawer's 28px header: the count, and at the right its controls.

use gpui_kit::assets::IconName;
use gpui_kit::component::select::Select;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};

use super::log_search;
use crate::features::{Availability, DEPRECATED, Feature};
use crate::state::{AppState, LogFilter};
use crate::theme::tokens;
use crate::views::{Workspace, mono};

/// Draws the header: chevron, "Log", the count, and the controls.
///
/// The zoom and the show or hide button are always there; the filters, the
/// level and Clear only while the drawer is open.
pub(crate) fn header(
    workspace: &Workspace,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let is_open = state.log_view.is_open;
    let count = message_count(state);
    let model = workspace.state.clone();
    let chevron = Icon::new(if is_open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    });
    h_flex()
        .id("log-header")
        .h(px(28.))
        .flex_none()
        .px(px(12.))
        .gap(px(12.))
        .text_size(px(12.))
        .text_color(theme.fg)
        .bg(theme.sunk)
        .border_t_1()
        .border_color(theme.hair)
        .hover(|style| style.bg(theme.hover))
        .on_click(move |_, _, cx| model.update(cx, AppState::toggle_drawer))
        .child(
            div()
                .w(px(10.))
                .text_color(theme.muted)
                .child(chevron.with_size(px(10.)).text_color(theme.muted)),
        )
        .child("Log")
        .child(
            mono(cx, 11., count)
                .id("log-count")
                .text_color(theme.muted)
                .test_support(),
        )
        .child(div().flex_1())
        .when(is_open, |element| {
            element.child(log_search::field(workspace, cx))
        })
        .child(controls(workspace, window, cx))
        .test_support()
        .into_any_element()
}

/// Returns how many messages there are, and how many pass the filter.
fn message_count(state: &AppState) -> String {
    let (shown, total) = state.log_counts();
    if state.log_is_filtered() {
        format!("{shown}/{total} messages")
    } else {
        format!("{total} messages")
    }
}

/// Draws the filters, the level, Clear and the two buttons as one group.
///
/// A click anywhere inside it, including the gaps, must not reach the
/// header, which toggles the drawer.
fn controls(workspace: &Workspace, window: &Window, cx: &Context<Workspace>) -> impl IntoElement {
    let view = &workspace.state.read(cx).log_view;
    let (toggle_icon, toggle_caption) = if view.is_open {
        (IconName::PanelBottomClose, "Hide logs")
    } else {
        (IconName::PanelBottomOpen, "Show logs")
    };
    let (zoom_icon, zoom_caption) = if view.is_zoomed {
        (IconName::Minimize2, "Zoom out")
    } else {
        (IconName::Maximize2, "Zoom the log over the columns")
    };
    let button =
        |id, icon, caption, change| icon_button(workspace, id, (icon, caption), change, cx);
    h_flex()
        .id("log-controls")
        .h_full()
        .items_center()
        .gap(px(12.))
        .on_click(|_, _, cx| cx.stop_propagation())
        .when(view.is_open, |element| {
            element
                .child(h_flex().gap(px(10.)).children(filters(workspace, cx)))
                .children(deprecated_note(workspace, window, cx))
                .child(div().mr(px(12.)).child(level_dropdown(workspace, cx)))
                .child(button(
                    "clear-log",
                    IconName::Trash,
                    "Clear logs",
                    AppState::clear_log,
                ))
        })
        .child(button(
            "zoom-log",
            zoom_icon,
            zoom_caption,
            AppState::toggle_drawer_zoom,
        ))
        .child(button(
            "toggle-log",
            toggle_icon,
            toggle_caption,
            AppState::toggle_drawer,
        ))
        .test_support()
}

/// Draws an icon button, muted until hovered, that makes `change`.
fn icon_button(
    workspace: &Workspace,
    id: &'static str,
    (icon, caption): (IconName, &'static str),
    change: fn(&mut AppState, &mut Context<AppState>),
    cx: &Context<Workspace>,
) -> impl IntoElement + use<> {
    let theme = *tokens(cx);
    let model = workspace.state.clone();
    div()
        .id(id)
        .p(px(2.))
        .text_color(theme.muted)
        .hover(move |style| style.text_color(theme.fg))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(caption).build(window, cx))
        .child(Icon::new(icon).with_size(px(12.)))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            model.update(cx, change);
        })
        .test_support()
}

/// Draws one word for each kind of message the log can be narrowed to.
fn filters(workspace: &Workspace, cx: &Context<Workspace>) -> [AnyElement; LogFilter::ALL.len()] {
    let theme = *tokens(cx);
    let chosen = workspace.state.read(cx).log_view.filter;
    LogFilter::ALL.map(|filter| {
        let model = workspace.state.clone();
        let color = if filter == chosen {
            theme.fg
        } else {
            theme.muted
        };
        div()
            .id(filter.label())
            .text_size(px(11.))
            .text_color(color)
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                // The header's own click toggles the drawer; keep it open.
                cx.stop_propagation();
                model.update(cx, |state, cx| state.set_log_filter(filter, cx));
            })
            .child(crate::views::capitalized(filter.label()))
            .test_support()
            .into_any_element()
    })
}

/// Draws the dropdown that hides messages below the chosen level.
///
/// It hides those already shown too, and asks a server that accepts it to
/// send from that level. Rows without a level (requests, stderr) always
/// pass. The caption says which of the two it does for this server.
fn level_dropdown(workspace: &Workspace, cx: &Context<Workspace>) -> impl IntoElement + use<> {
    let caption: SharedString = match workspace.state.read(cx).features().get(Feature::LogLevel) {
        Availability::Unavailable(reason) => {
            format!("Hides lower levels in the drawer · {reason}").into()
        }
        Availability::Deprecated(how) => format!("{DEPRECATED} · {how}").into(),
        _ => "Hides lower levels and asks the server to send from the chosen one".into(),
    };
    div()
        .id("log-level")
        .w(px(112.))
        .tooltip(move |window, cx| Tooltip::new(caption.clone()).build(window, cx))
        .child(Select::new(&workspace.log_drawer.level.select).xsmall())
        .test_support()
}

/// Draws the note that the server's log level is deprecated.
///
/// In a window too narrow for it beside the text filter, the note gives way:
/// the dropdown's caption says the same.
fn deprecated_note(
    workspace: &Workspace,
    window: &Window,
    cx: &Context<Workspace>,
) -> Option<impl IntoElement> {
    let level = workspace.state.read(cx).features().get(Feature::LogLevel);
    let has_room = window.viewport_size().width >= px(log_search::ROOMY);
    (level.is_deprecated() && has_room).then(|| {
        div()
            .id("log-level-deprecated")
            .text_size(px(11.))
            .text_color(tokens(cx).muted)
            .child(DEPRECATED)
            .test_support()
    })
}
