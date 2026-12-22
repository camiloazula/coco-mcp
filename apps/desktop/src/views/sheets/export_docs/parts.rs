//! The readiness panel and the footer with its two buttons.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, ElementId, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use mcp_docs::Gap;

use super::ExportDocs;
use crate::theme::tokens;
use crate::views::accent_button;

impl ExportDocs {
    /// The error, if any, and the two buttons.
    pub(super) fn footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *tokens(cx);
        let nothing = self.options.formats.file_names().is_empty();
        // A button that cannot be pressed says why in its tooltip.
        let export_tip = if self.busy {
            "Exporting…"
        } else if nothing {
            "Choose a format to write under Formats"
        } else {
            "Export  ⌘⏎"
        };
        let export = accent_button(cx, if self.busy { "Exporting…" } else { "Export" }, 28.)
            .id("export-docs-export")
            .when(nothing || self.busy, |el| el.opacity(0.5))
            .when(!nothing && !self.busy, |el| {
                el.on_click(cx.listener(|this, _, _, cx| this.export(cx)))
            })
            .tooltip(move |window, cx| Tooltip::new(export_tip).build(window, cx))
            .test_support();
        let html = self.options.formats.html;
        let preview_tip = if html {
            "Write the page to a temporary folder and open it"
        } else {
            "The preview is the page: turn on HTML page under Formats"
        };
        let preview = secondary_button(cx, "export-docs-preview", "Preview in browser")
            .when(!html, |el| el.opacity(0.5))
            .when(html, |el| {
                el.on_click(cx.listener(|this, _, _, cx| this.preview(cx)))
            })
            .tooltip(move |window, cx| Tooltip::new(preview_tip).build(window, cx))
            .test_support();
        h_flex()
            .flex_none()
            .gap(px(10.))
            .px(px(28.))
            .py(px(14.))
            .border_t_1()
            .border_color(t.hair)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(t.err)
                    .children(self.error.clone()),
            )
            .child(preview)
            .child(export)
            .into_any_element()
    }

    /// What the page will hold, and each gap a reader would trip on.
    pub(super) fn readiness(&self, cx: &App) -> AnyElement {
        let t = *tokens(cx);
        let gaps = self.ready.gaps.iter().enumerate().map(|(i, gap)| {
            let failed = matches!(gap, Gap::ListFailed { .. });
            // A failed list is a warning; a missing description, a note.
            let mark = if failed {
                Icon::new(IconName::TriangleAlert)
                    .with_size(px(12.))
                    .into_any_element()
            } else {
                div()
                    .size(px(4.))
                    .rounded_full()
                    .bg(t.muted)
                    .into_any_element()
            };
            h_flex()
                .id(("docs-gap", i))
                .items_start()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(if failed { t.err } else { t.muted })
                .child(
                    h_flex()
                        .flex_none()
                        .w(px(12.))
                        .h(px(18.))
                        .justify_center()
                        .items_center()
                        .child(mark),
                )
                .child(div().min_w_0().whitespace_normal().child(gap.text()))
                .test_support()
        });
        v_flex()
            .id("docs-readiness")
            .mt(px(16.))
            .p(px(14.))
            .gap(px(6.))
            .rounded(px(3.))
            .bg(t.sunk)
            .border_1()
            .border_color(t.hair)
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.muted)
                            .child("What the page will hold"),
                    )
                    .when(self.ready.gaps.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.))
                                .text_color(t.accent)
                                .child("Nothing missing"),
                        )
                    }),
            )
            .child(
                div()
                    .id("docs-summary")
                    .text_size(px(13.))
                    .child(self.ready.summary())
                    .test_support(),
            )
            .children(gaps)
            .test_support()
            .into_any_element()
    }
}

/// An outlined button, the quieter partner of [`accent_button`].
pub(super) fn secondary_button(
    cx: &App,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let t = *tokens(cx);
    h_flex()
        .id(id.into())
        .h(px(28.))
        .px(px(12.))
        .rounded(px(3.))
        .border_1()
        .border_color(t.hair)
        .text_size(px(12.))
        .text_color(t.fg)
        .hover(move |s| s.bg(t.hover))
        .cursor_pointer()
        .child(label.into())
}
