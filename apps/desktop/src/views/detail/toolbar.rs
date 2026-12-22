//! The toolbar over a detail: its tabs, and the button that sends.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled,
    TestSupportExt as _, px,
};

use crate::clip;
use crate::theme::tokens;
use crate::views::copy::clipboard::copy_request;
use crate::views::{Workspace, accent_button, kbd, text_tab};

/// Which tabs a detail's toolbar offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tabs {
    /// `Form`, `Raw` and `Schema`, for a tool.
    Tool,
    /// `Detail` and `Schema`, for a resource, template or prompt.
    Declared,
}

/// Returns the toolbar: the tabs at left, `⌘⏎` and the action button at right.
pub(super) fn toolbar(
    workspace: &Workspace,
    cx: &mut Context<Workspace>,
    tabs: Tabs,
    action: &'static str,
) -> Div {
    let theme = *tokens(cx);
    let schema_tab = workspace.selection.schema_tab;
    let raw = !schema_tab
        && workspace
            .selection
            .form
            .as_ref()
            .is_some_and(|form| form.read(cx).raw_mode);
    let pending = workspace.state.read(cx).response_pending();
    h_flex()
        .h(px(36.))
        .flex_none()
        .px(px(24.))
        .justify_between()
        .border_t_1()
        .border_b_1()
        .border_color(theme.hair)
        .child(
            h_flex()
                .gap(px(16.))
                .when(tabs == Tabs::Declared, |element| {
                    element
                        .child(
                            text_tab(cx, "Detail", !schema_tab)
                                .id("tab-detail")
                                .on_click(cx.listener(|this, _, _, cx| this.set_detail_tab(cx)))
                                .test_support(),
                        )
                        .child(
                            text_tab(cx, "Schema", schema_tab)
                                .id("tab-schema")
                                .on_click(cx.listener(|this, _, _, cx| this.set_schema_tab(cx)))
                                .test_support(),
                        )
                })
                .when(tabs == Tabs::Tool, |element| {
                    element
                        .child(
                            text_tab(cx, "Form", !raw && !schema_tab)
                                .id("tab-form")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_raw(false, window, cx);
                                }))
                                .test_support(),
                        )
                        .child(
                            text_tab(cx, "Raw", raw)
                                .id("tab-raw")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_raw(true, window, cx);
                                }))
                                .test_support(),
                        )
                        .child(
                            text_tab(cx, "Schema", schema_tab)
                                .id("tab-schema")
                                .on_click(cx.listener(|this, _, _, cx| this.set_schema_tab(cx)))
                                .test_support(),
                        )
                }),
        )
        .child(
            h_flex()
                .gap(px(10.))
                .items_center()
                // The request as it stands, before it is sent: the shape a
                // bug report or a test fixture needs.
                .child(
                    clip::icon_button(
                        cx,
                        "copy-request",
                        gpui_kit::assets::IconName::Copy,
                        "Copy the request as JSON-RPC",
                    )
                    .on_click(cx.listener(|this, _, _, cx| copy_request(this, cx)))
                    .test_support(),
                )
                .child(kbd(cx, "⌘⏎"))
                .child(
                    accent_button(cx, action, 24.)
                        .id("call")
                        .when(pending, |element| element.opacity(0.5))
                        .on_click(cx.listener(|this, _, window, cx| this.perform_call(window, cx)))
                        .test_support(),
                ),
        )
}
