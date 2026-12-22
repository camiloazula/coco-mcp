//! The Export Docs sheet opened, changed, written and closed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, WindowHandle};
use mcp_core::ServerSpec;
use mcp_docs::Options;
use serde_json::json;

use super::choices::{Remembered, setting_key};
use super::*;
use crate::state::Status;
use crate::views::Workspace;

/// Returns a window over one server, and the workspace in it.
///
/// The server has a snapshot whose `bare` tool has no description.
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
        let index = state.add_demo_server("weather", spec, Status::Off);
        state.servers[index].set_snapshot(Some(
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
    let mut opened = None;
    let handle = cx.add_window(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(state.clone(), window, cx));
        opened = Some(workspace.clone());
        Root::new(workspace, window, cx)
    });
    (handle, opened.unwrap())
}

fn sheet(cx: &mut TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<ExportDocs>> {
    cx.read(|cx| workspace.read(cx).sheets.export_docs())
}

#[gpui_kit::test]
fn the_sheet_opens_reads_and_closes(cx: &mut TestAppContext) {
    let (handle, workspace) = window(cx);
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
    let open = sheet(cx, &workspace).expect("⌘⇧E opened the sheet");
    cx.read(|cx| {
        let sheet = open.read(cx);
        assert_eq!(sheet.ready.summary(), "2 tools · 1 prompt");
        assert_eq!(
            sheet.ready.gaps[0].text(),
            "1 tool has no description: bare"
        );
        assert!(
            sheet.choices.folder.ends_with("weather-docs"),
            "{}",
            sheet.choices.folder.display()
        );
    });

    // A chip turns its section off, and the page's count follows.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("docs-tools", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.read(|cx| {
        let sheet = open.read(cx);
        assert!(!sheet.choices.options.sections.tools);
        assert_eq!(sheet.ready.summary(), "1 prompt");
        assert!(sheet.ready.gaps.is_empty());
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
    assert!(sheet(cx, &workspace).is_none());
}

#[gpui_kit::test]
fn export_writes_the_files_and_closes(cx: &mut TestAppContext) {
    let (handle, workspace) = window(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_action(Box::new(crate::actions::ExportDocs), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let open = sheet(cx, &workspace).expect("the action opened the sheet");
    let dir = std::env::temp_dir().join(format!("coco-export-docs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    open.update(cx, |sheet, cx| {
        sheet.choices.folder = dir.clone();
        sheet.refresh(cx);
        assert!(sheet.replaced.is_empty());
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
    assert!(sheet(cx, &workspace).is_none(), "the sheet closed");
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

/// Checks a chip changed while last time's choices are still being read.
///
/// It keeps its change; the folder read back fills in, and both are kept.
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
        sheet.change(cx, |options| options.sections.tools = false);
        sheet
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let sheet = sheet.read(cx);
        assert!(!sheet.choices.options.sections.tools, "the change stayed");
        assert!(
            sheet.choices.options.sections.prompts,
            "not replaced by last time's"
        );
        assert_eq!(sheet.choices.folder, kept, "the folder was filled in");
    });
    let saved: Remembered = store.get_setting(&setting_key("weather")).unwrap().unwrap();
    assert!(!saved.options.sections.tools);
    assert_eq!(saved.folder, Some(kept));
}

#[gpui_kit::test]
fn without_a_snapshot_it_says_why(cx: &mut TestAppContext) {
    let (handle, workspace) = window(cx);
    cx.update(|cx| {
        workspace
            .read(cx)
            .state
            .clone()
            .update(cx, |state, _| state.servers[0].set_snapshot(None));
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("cmd-shift-e", cx);
    })
    .unwrap();
    assert!(sheet(cx, &workspace).is_none());
    assert_eq!(
        cx.read(crate::clip::note).as_deref(),
        Some("No snapshot to document: connect the server first")
    );
}
