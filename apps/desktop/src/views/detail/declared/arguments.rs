//! One argument of a template or a prompt, with the server's suggestions.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::theme::tokens;
use crate::views::{Workspace, mono};

/// Suggestions shown under one argument input.
const MAX_SUGGESTIONS: usize = 8;

/// Returns an argument input with the server's suggestions underneath.
///
/// A suggestion clicked fills the input.
pub(super) fn with_suggestions(
    workspace: &Workspace,
    arg: &str,
    control: AnyElement,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let values = workspace
        .selection
        .completion
        .suggestions
        .get(arg)
        .map(|values| {
            values
                .iter()
                .take(MAX_SUGGESTIONS)
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let chips: Vec<AnyElement> = values
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            let arg = arg.to_owned();
            mono(cx, 12., value.clone())
                .id(SharedString::from(format!("suggest-{arg}-{i}")))
                .text_color(theme.muted)
                .hover(|style| style.text_color(theme.fg))
                .cursor_pointer()
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.choose_suggestion(&arg, value.clone(), window, cx);
                }))
                .test_support()
                .into_any_element()
        })
        .collect();
    v_flex()
        .gap(px(4.))
        .child(control)
        .when(!chips.is_empty(), |element| {
            element.child(h_flex().gap(px(12.)).flex_wrap().children(chips))
        })
        .into_any_element()
}

pub(super) fn arg_row(
    cx: &Context<Workspace>,
    name: &str,
    required: bool,
    control: AnyElement,
) -> AnyElement {
    let theme = *tokens(cx);
    h_flex()
        .gap(px(16.))
        .child(
            h_flex()
                .w(px(140.))
                .flex_none()
                .gap(px(4.))
                .child(mono(cx, 12., name.to_owned()).text_color(theme.muted))
                .when(required, |element| {
                    element.child(div().text_size(px(12.)).text_color(theme.accent).child("*"))
                }),
        )
        .child(div().flex_1().min_w_0().child(control))
        .into_any_element()
}
