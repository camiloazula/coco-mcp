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
mod tests {
    use std::collections::BTreeMap;

    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};
    use mcp_core::ServerSpec;
    use serde_json::json;

    use super::*;
    use crate::state::Status;
    use crate::views::Workspace;

    /// A window over one server with a snapshot whose `bare` tool has no
    /// description, and the workspace in it.
    fn window(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<Workspace>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::install(cx).unwrap();
            crate::actions::bind(cx);
        });
        let state = cx.new(|_| {
            let mut state = AppState::new(None, None);
            let spec = ServerSpec::Stdio {
                command: "weather".into(),
                args: vec![],
                env: BTreeMap::default(),
                cwd: None,
            };
            let ix = state.add_demo_server("weather", spec, Status::Off);
            state.servers[ix].set_snapshot(Some(
                serde_json::from_value(json!({
                    "protocolVersion": "2025-11-25",
                    "serverInfo": {"name": "weather", "version": "0.4.1"},
                    "capabilities": {"tools": {}},
                    "tools": [
                        {"name": "get_weather", "description": "Today's weather.",
                         "inputSchema": {"type": "object", "properties": {
                             "city": {"type": "string", "description": "Where."}}}},
                        {"name": "bare", "inputSchema": {"type": "object"}}
                    ],
                    "prompts": [{"name": "brief", "description": "A brief."}],
                    "takenAt": "2026-09-11T12:00:00Z"
                }))
                .unwrap(),
            ));
            state
        });
        let mut workspace = None;
        let handle = cx.add_window(|window, cx| {
            let ws = cx.new(|cx| Workspace::new(state.clone(), window, cx));
            workspace = Some(ws.clone());
            Root::new(ws, window, cx)
        });
        (handle, workspace.unwrap())
    }

    fn sheet(cx: &mut TestAppContext, ws: &Entity<Workspace>) -> Option<Entity<ExportDocs>> {
        cx.read(|cx| ws.read(cx).export_docs.as_ref().map(|(s, _)| s.clone()))
    }

    #[gpui_kit::test]
    fn the_sheet_opens_reads_and_closes(cx: &mut TestAppContext) {
        let (handle, ws) = window(cx);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.press("cmd-shift-e", cx);
            window.render_frame(cx);
            for id in [
                "export-docs-overlay",
                "export-docs",
                "close-export-docs",
                "docs-tools",
                "docs-capabilities",
                "docs-html",
                "docs-markdown",
                "docs-spec",
                "docs-folder",
                "docs-choose-folder",
                "docs-readiness",
                "docs-summary",
                "export-docs-preview",
                "export-docs-export",
            ] {
                assert!(window.try_find(id).is_some(), "{id} is drawn");
            }
            assert!(window.try_find(("docs-gap", 0usize)).is_some(), "the gap");
            assert!(window.try_find(("docs-gap", 1usize)).is_none(), "one gap");
        })
        .unwrap();
        let open = sheet(cx, &ws).expect("⌘⇧E opened the sheet");
        cx.read(|cx| {
            let s = open.read(cx);
            assert_eq!(s.ready.summary(), "2 tools · 1 prompt");
            assert_eq!(s.ready.gaps[0].text(), "1 tool has no description: bare");
            assert!(s.folder.ends_with("weather-docs"), "{}", s.folder.display());
        });

        // A chip turns its section off, and the page's count follows.
        cx.update_window(handle.into(), |_, window, cx| {
            window.click("docs-tools", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = open.read(cx);
            assert!(!s.options.sections.tools);
            assert_eq!(s.ready.summary(), "1 prompt");
            assert!(s.ready.gaps.is_empty());
        });

        // The sheet holds the keyboard, so Esc closes it.
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("export-docs").is_none(), "closed");
        })
        .unwrap();
        assert!(sheet(cx, &ws).is_none());
    }

    #[gpui_kit::test]
    fn export_writes_the_files_and_closes(cx: &mut TestAppContext) {
        let (handle, ws) = window(cx);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_action(Box::new(crate::actions::ExportDocs), cx);
            window.render_frame(cx);
        })
        .unwrap();
        let open = sheet(cx, &ws).expect("the action opened the sheet");
        let dir = std::env::temp_dir().join(format!("coco-export-docs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        open.update(cx, |s, cx| {
            s.folder = dir.clone();
            s.refresh(cx);
            assert!(s.replaced.is_empty());
        });
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.press("cmd-enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let page = std::fs::read_to_string(dir.join(mcp_docs::HTML_FILE)).unwrap();
        assert!(page.contains("id=\"tool-get_weather\""));
        assert!(dir.join(mcp_docs::SPEC_FILE).is_file());
        assert!(sheet(cx, &ws).is_none(), "the sheet closed");
        let written = cx.read(crate::clip::written);
        assert_eq!(
            written,
            Some((dir.clone(), Some(dir.join(mcp_docs::HTML_FILE)))),
            "the status bar can open the page and the folder"
        );
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("written-open").is_some());
            assert!(window.try_find("written-folder").is_some());
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A chip changed while last time's choices are still being read keeps
    /// its change; the folder read back fills in, and both are kept.
    #[gpui_kit::test]
    fn a_change_made_before_the_choices_are_read_back_stays(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::install(cx).unwrap();
        });
        let store = Store::open_in_memory().unwrap();
        let kept = PathBuf::from("/tmp/kept-docs");
        let mut options = Options::default();
        options.sections.prompts = false;
        store
            .set_setting(
                &setting_key("weather"),
                &Remembered {
                    folder: Some(kept.clone()),
                    options,
                },
            )
            .unwrap();
        let snapshot: Snapshot = serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "serverInfo": {"name": "weather"},
            "capabilities": {},
            "takenAt": "2026-09-11T12:00:00Z"
        }))
        .unwrap();
        let target = Target {
            store: Some(store.clone()),
            server_id: "weather".into(),
            server_name: "weather".into(),
            snapshot: Arc::new(snapshot),
        };
        let sheet = cx.new(|cx| {
            let mut sheet = ExportDocs::new(target, cx);
            sheet.change(cx, |o| o.sections.tools = false);
            sheet
        });
        cx.run_until_parked();
        cx.read(|cx| {
            let s = sheet.read(cx);
            assert!(!s.options.sections.tools, "the change stayed");
            assert!(s.options.sections.prompts, "not replaced by last time's");
            assert_eq!(s.folder, kept, "the folder was filled in");
        });
        let saved: Remembered = store.get_setting(&setting_key("weather")).unwrap().unwrap();
        assert!(!saved.options.sections.tools);
        assert_eq!(saved.folder, Some(kept));
    }

    #[gpui_kit::test]
    fn without_a_snapshot_it_says_why(cx: &mut TestAppContext) {
        let (handle, ws) = window(cx);
        cx.update(|cx| {
            ws.read(cx)
                .state
                .clone()
                .update(cx, |s, _| s.servers[0].set_snapshot(None));
        });
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.press("cmd-shift-e", cx);
        })
        .unwrap();
        assert!(sheet(cx, &ws).is_none());
        assert_eq!(
            cx.read(crate::clip::note).as_deref(),
            Some("No snapshot to document: connect the server first")
        );
    }
}
