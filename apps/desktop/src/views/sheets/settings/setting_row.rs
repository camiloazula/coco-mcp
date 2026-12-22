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

/// One option of a choice, drawn as the app's other two-way choices are.
/// A disabled one does nothing.
pub(super) fn choice(
    id: impl Into<ElementId>,
    label: &'static str,
    chosen: bool,
    enabled: bool,
    cx: &mut Context<Settings>,
    on: impl Fn(&mut Settings, &mut Window, &mut Context<Settings>) + 'static,
) -> AnyElement {
    text_tab(cx, label, chosen)
        .id(id.into())
        .py(px(4.))
        .when(!enabled, |el| el.opacity(0.5))
        .when(enabled, |el| {
            el.on_click(cx.listener(move |this, _, window, cx| on(this, window, cx)))
        })
        .test_support()
        .into_any_element()
}

/// A row: its title with the description under it at the left, and the
/// control at the right.
pub(super) fn row(
    title: impl Into<SharedString>,
    description: Vec<AnyElement>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    let t = *tokens(cx);
    h_flex()
        .py(px(12.))
        .gap(px(24.))
        .border_b_1()
        .border_color(t.hair)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .children(description),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A description line under a row's title.
pub(super) fn note(cx: &App, text: impl Into<SharedString>) -> AnyElement {
    muted(cx, 12., text).whitespace_normal().into_any_element()
}
