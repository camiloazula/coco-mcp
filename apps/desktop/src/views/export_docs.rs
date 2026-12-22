//! Export Docs: static documentation of the selected server, as a sheet over
//! the main window drawn like Settings. It writes `index.html` and
//! `spec.json` (see `mcp-docs`) into a folder chosen with the system's folder
//! picker and remembered per server, previews the page in the browser
//! without touching that folder, and says before anything is written what
//! the page will hold and what a reader would miss.
//!
//! The window cannot show the page itself: Coco draws no web content
//! (GUIDELINES.md, "No web engine"), so the preview is the real page in the browser.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, DismissEvent, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, TestSupportExt as _, Window,
    div, px,
};
use mcp_core::Snapshot;
use mcp_docs::{Gap, Options, Readiness};
use mcp_store::Store;
use serde::{Deserialize, Serialize};

use crate::actions::{Cancel, DIALOG, DialogAccept};
use crate::state::AppState;
use crate::theme::tokens;
use crate::views::history::when_label;
use crate::views::{accent_button, muted};

mod files;
mod parts;
mod rows;

use parts::secondary_button;

/// The largest the sheet grows to; a smaller window gives it less.
const MAX: (f32, f32) = (720., 660.);

/// What is kept for a server between exports.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Remembered {
    folder: Option<PathBuf>,
    options: Options,
}

/// The settings key a server's choices are kept under.
fn setting_key(server_id: &str) -> String {
    format!("docs-export.{server_id}")
}

/// Where a server's docs go before a folder was chosen:
/// `~/Documents/<server>-docs`.
fn default_folder(server: &str) -> PathBuf {
    let base = directories::UserDirs::new()
        .and_then(|d| {
            d.document_dir()
                .map(Path::to_path_buf)
                .or_else(|| Some(d.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(mcp_docs::folder_name(server))
}

/// The folder a preview is written to, apart from the chosen one.
fn preview_folder(server: &str) -> PathBuf {
    std::env::temp_dir()
        .join("coco-docs-preview")
        .join(mcp_docs::folder_name(server))
}

/// The sheet's contents. It emits [`DismissEvent`] when it asks to close;
/// the window that holds it drops it.
pub struct ExportDocs {
    focus: FocusHandle,
    store: Option<Store>,
    server_id: String,
    server_name: String,
    snapshot: Arc<Snapshot>,
    options: Options,
    folder: PathBuf,
    /// What the page will hold, read again when the sections change.
    ready: Readiness,
    /// The files in the folder an export would replace.
    replaced: Vec<&'static str>,
    /// An export or a preview is being written.
    busy: bool,
    /// Why the last export or preview failed.
    error: Option<String>,
    /// The options or the folder were changed here, so the choices read
    /// back from last time must not replace them.
    touched_options: bool,
    touched_folder: bool,
    /// Last time's choices were read back (or there is no store to read).
    recalled: bool,
    _subs: Vec<Subscription>,
}

impl std::fmt::Debug for ExportDocs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportDocs")
            .field("server", &self.server_name)
            .field("folder", &self.folder)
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
    /// The selected server, or `None` when it has no snapshot to document.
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
    /// The sheet for `target`.
    pub fn new(target: Target, cx: &mut Context<Self>) -> Self {
        let Target {
            store,
            server_id,
            server_name,
            snapshot,
        } = target;
        let options = Options::default();
        let folder = default_folder(&server_name);
        let mut sheet = Self {
            focus: cx.focus_handle(),
            store,
            ready: mcp_docs::readiness(&snapshot, options.sections),
            replaced: Vec::new(),
            server_id,
            server_name,
            snapshot,
            options,
            folder,
            busy: false,
            error: None,
            touched_options: false,
            touched_folder: false,
            recalled: false,
            _subs: Vec::new(),
        };
        sheet.check_folder();
        sheet.recall(cx);
        sheet
    }

    /// Read what the page will hold and what the folder has again, after a
    /// change.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.ready = mcp_docs::readiness(&self.snapshot, self.options.sections);
        self.error = None;
        self.check_folder();
        cx.notify();
    }

    pub(super) fn check_folder(&mut self) {
        self.replaced = mcp_docs::existing(&self.folder, &self.options.formats.file_names());
    }

    /// Change the choices and keep them.
    pub(super) fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Options)) {
        edit(&mut self.options);
        self.touched_options = true;
        self.refresh(cx);
        self.remember(cx);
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
        let t = *tokens(cx);
        let close = div()
            .id("close-export-docs")
            .p(px(4.))
            .rounded(px(3.))
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg).bg(t.hover))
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
            .bg(t.bg)
            .text_color(t.fg)
            .border_1()
            .border_color(t.hair)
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
                    .child(self.include_row(cx))
                    .child(self.formats_row(cx))
                    .child(self.folder_row(cx))
                    .child(self.readiness(cx)),
            )
            .child(self.footer(cx))
    }
}

/// The sheet over the window, on the dimmed backdrop Settings uses.
pub fn overlay(sheet: &Entity<ExportDocs>) -> AnyElement {
    crate::views::settings::overlay_of("export-docs-overlay", sheet.clone())
}

#[cfg(test)]
mod tests;
