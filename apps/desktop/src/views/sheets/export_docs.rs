//! Export Docs: static documentation of the selected server.
//!
//! It is a sheet over the main window, drawn like Settings.
//!
//! - It writes `index.html` and `spec.json` (see `mcp-docs`) into a folder
//!   chosen with the system's folder picker and remembered per server.
//! - It previews the page in the browser without touching that folder.
//! - It says, before anything is written, what the page will hold and what a
//!   reader would miss.
//!
//! The window cannot show the page itself: Coco draws no web content
//! (GUIDELINES.md, "No web engine"), so the preview is the real page in the
//! browser.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement,
    Styled, TestSupportExt as _, Window, div, px,
};
use mcp_core::Snapshot;
use mcp_docs::Readiness;
use mcp_store::Store;

use crate::actions::{Cancel, DIALOG, DialogAccept};
use crate::state::AppState;
use crate::theme::tokens;
use crate::views::detail::recorded_call::when_label;
use crate::views::muted;
use choices::Choices;
use option_rows::{folder_row, formats_row, include_row};
use parts::{footer, readiness};
use writing::Writing;

mod choices;
mod option_rows;
mod parts;
mod writing;

/// The largest the sheet grows to; a smaller window gives it less.
const MAX: (f32, f32) = (720., 660.);

/// The sheet's contents.
///
/// It emits [`DismissEvent`] when it asks to close; the window that holds it
/// drops it.
pub struct ExportDocs {
    focus: FocusHandle,
    store: Option<Store>,
    server_id: String,
    server_name: String,
    snapshot: Arc<Snapshot>,
    choices: Choices,
    writing: Writing,
    /// What the page will hold, read again when the sections change.
    ready: Readiness,
    /// The files in the folder an export would replace.
    replaced: Vec<&'static str>,
}

impl std::fmt::Debug for ExportDocs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportDocs")
            .field("server", &self.server_name)
            .field("folder", &self.choices.folder)
            .finish_non_exhaustive()
    }
}

/// The server a sheet documents, read off the model when it opens.
#[derive(Debug)]
pub struct Target {
    store: Option<Store>,
    server_id: String,
    server_name: String,
    snapshot: Arc<Snapshot>,
}

impl Target {
    /// Returns the selected server, or `None` when it has no snapshot to document.
    pub fn of(state: &AppState) -> Option<Self> {
        let server = state.server()?;
        Some(Self {
            store: state.store.clone(),
            server_id: server.record.id.clone(),
            server_name: server.record.name.clone(),
            snapshot: Arc::new(server.snapshot()?.clone()),
        })
    }
}

impl ExportDocs {
    /// Returns the sheet for `target`.
    pub fn new(target: Target, cx: &mut Context<Self>) -> Self {
        let Target {
            store,
            server_id,
            server_name,
            snapshot,
        } = target;
        let choices = Choices::new(&server_name);
        let mut sheet = Self {
            focus: cx.focus_handle(),
            store,
            ready: mcp_docs::readiness(&snapshot, choices.options.sections),
            replaced: Vec::new(),
            server_id,
            server_name,
            snapshot,
            choices,
            writing: Writing::default(),
        };
        sheet.check_folder();
        sheet.recall(cx);
        sheet
    }

    /// Reads what the page will hold and what the folder has again, after a
    /// change.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.ready = mcp_docs::readiness(&self.snapshot, self.choices.options.sections);
        self.writing.error = None;
        self.check_folder();
        cx.notify();
    }

    pub(super) fn check_folder(&mut self) {
        self.replaced = mcp_docs::existing(
            &self.choices.folder,
            &self.choices.options.formats.file_names(),
        );
    }
}

impl EventEmitter<DismissEvent> for ExportDocs {}

impl Focusable for ExportDocs {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ExportDocs {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *tokens(cx);
        let close = div()
            .id("close-export-docs")
            .p(px(4.))
            .rounded(px(3.))
            .text_color(theme.muted)
            .hover(move |style| style.text_color(theme.fg).bg(theme.hover))
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new("Close  Esc").build(window, cx))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .child(Icon::new(IconName::Close).with_size(px(16.)))
            .test_support();
        let title = v_flex()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Export docs"),
            )
            .child(muted(
                cx,
                12.,
                format!(
                    "{} · snapshot taken {}",
                    self.server_name,
                    when_label(self.snapshot.taken_at)
                ),
            ));
        div()
            .id("export-docs")
            .test_support()
            .key_context(DIALOG)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &DialogAccept, _, cx| this.export(cx)))
            .flex()
            .flex_col()
            .size_full()
            .max_w(px(MAX.0))
            .max_h(px(MAX.1))
            .bg(theme.bg)
            .text_color(theme.fg)
            .border_1()
            .border_color(theme.hair)
            .rounded(px(3.))
            .shadow_lg()
            .child(
                h_flex()
                    .flex_none()
                    .justify_between()
                    .items_start()
                    .pl(px(28.))
                    .pr(px(14.))
                    .pt(px(20.))
                    .child(title)
                    .child(close),
            )
            .child(
                div()
                    .id("export-docs-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.))
                    .pt(px(8.))
                    .pb(px(16.))
                    .child(include_row(self, cx))
                    .child(formats_row(self, cx))
                    .child(folder_row(self, cx))
                    .child(readiness(self, cx)),
            )
            .child(footer(self, cx))
    }
}

/// Returns the sheet over the window, on the dimmed backdrop Settings uses.
pub fn overlay(sheet: &Entity<ExportDocs>) -> AnyElement {
    super::settings::overlay_of("export-docs-overlay", sheet.clone())
}

#[cfg(test)]
mod tests;
