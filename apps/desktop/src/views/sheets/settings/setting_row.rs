//! The row every section is drawn with, and the choices beside it.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, ElementId, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};

use super::Settings;
use crate::theme::tokens;
use crate::views::{muted, text_tab};

/// How an option of a choice stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// The one in force.
    Chosen,
    /// One that can be picked.
    Offered,
    /// One that does nothing now.
    Unavailable,
}

impl Standing {
    /// Returns how an option that `is_chosen` stands among its choice's.
    pub(super) fn chosen_if(is_chosen: bool) -> Self {
        if is_chosen {
            Self::Chosen
        } else {
            Self::Offered
        }
    }
}

/// Draws one option of a choice, as the app's other two-way choices are.
pub(super) fn choice(
    id: impl Into<ElementId>,
    label: &'static str,
    standing: Standing,
    cx: &mut Context<Settings>,
    on: impl Fn(&mut Settings, &mut Window, &mut Context<Settings>) + 'static,
) -> AnyElement {
    let is_available = standing != Standing::Unavailable;
    text_tab(cx, label, standing == Standing::Chosen)
        .id(id.into())
        .py(px(4.))
        .when(!is_available, |element| element.opacity(0.5))
        .when(is_available, |element| {
            element.on_click(cx.listener(move |this, _, window, cx| on(this, window, cx)))
        })
        .test_support()
        .into_any_element()
}

/// Returns a row of the sheet.
///
/// Its title is at the left with the description under it, and the control at
/// the right.
pub(super) fn row(
    title: impl Into<SharedString>,
    description: Vec<AnyElement>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    let theme = *tokens(cx);
    h_flex()
        .py(px(12.))
        .gap(px(24.))
        .border_b_1()
        .border_color(theme.hair)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.fg)
                        .child(title.into()),
                )
                .children(description),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// Returns a description line under a row's title.
pub(super) fn note(cx: &App, text: impl Into<SharedString>) -> AnyElement {
    muted(cx, 12., text).whitespace_normal().into_any_element()
}
