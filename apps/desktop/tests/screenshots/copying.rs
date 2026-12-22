//! What is copied, exported and imported.

use std::collections::BTreeMap;

use coco_mcp::state::{LogRow, Status};
use coco_mcp::views::copy::import::import_config;
use coco_mcp::views::{Workspace, copy};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use mcp_core::{Direction, EventKind, EventSink, ServerSpec};
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{clipboard, context, log_row, snap};

/// Copying and exporting: the two ways data leaves the app. Drives
/// the clipboard through the real UI and the exports through the payload
/// builders the menu bar and the palette also call.
pub(crate) fn copy_and_export_flow() {
    use coco_mcp::views::copy::Export;
    use mcp_core::AuthRef;
    use mcp_store::{CallKind, CallRecord, CallStatus};

    let mut cx = context();
    let mut state = demo_state(true);
    // One wire message and one recorded call, so both streams export.
    let sink = EventSink::new(8);
    let event = sink.emit(EventKind::Request {
        direction: Direction::Outbound,
        id: json!(1),
        method: "tools/call".into(),
        params: Some(json!({"name": "get_weather", "arguments": {"city": "Paris"}})),
    });
    state.servers[0].log.push(log_row(&event).unwrap());
    let server_id = state.servers[0].record.id.clone();
    state.servers[0].history.push(CallRecord {
        id: "call-1".into(),
        server_id,
        kind: CallKind::Tool,
        name: "get_weather".into(),
        args: json!({"city": "Paris"}),
        result: Some(json!({"structuredContent": {"c": 18}})),
        status: CallStatus::Ok,
        error: None,
        elapsed_ms: 7,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    // An HTTP server with a bearer token: nothing that leaves the app may
    // carry it unless the action is the one named for it.
    let snapshot = state.servers[0].snapshot().cloned();
    let remote = state.add_demo_server(
        "remote",
        ServerSpec::Http {
            url: "https://api.example.com/mcp".into(),
            headers: BTreeMap::default(),
            auth: AuthRef::Bearer {
                keyring_id: "remote-token".into(),
            },
        },
        Status::Connected,
    );
    state.servers[remote].set_snapshot(snapshot);
    state.secrets.set("remote-token", "s3cret").unwrap();

    let mut workspace = None;
    let state = cx.update(|cx| cx.new(|_| state));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            workspace = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    let workspace = workspace.unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();

    // Exports: the name is derived from the server, the body from the model.
    let exports = cx.update(|cx| {
        workspace.read_with(cx, |ws, cx| {
            [Export::Snapshot, Export::Log, Export::History].map(|kind| {
                copy::export(ws, kind, cx).map(|(n, b)| (n, String::from_utf8(b).unwrap()))
            })
        })
    });
    let [snapshot, log, history] = exports;
    let (name, body) = snapshot.expect("a connected server has a snapshot");
    assert_eq!(name, "weather-snapshot.json");
    assert!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["tools"]
            .as_array()
            .is_some_and(|t| !t.is_empty()),
        "the snapshot carries the tools it was diffed on"
    );
    let (name, body) = log.expect("one row was pushed");
    assert_eq!(name, "weather-log.jsonl");
    // One line per message, oldest first, so the row pushed above is last.
    let last = body.lines().next_back().unwrap();
    let line: serde_json::Value = serde_json::from_str(last).unwrap();
    assert_eq!(line["direction"], "out");
    assert_eq!(line["method"], "tools/call");
    assert_eq!(line["payload"]["arguments"]["city"], "Paris");
    // A reconnect's separator is written as a note, so a saved log still
    // shows where each session started.
    let log = cx.update(|cx| {
        state.update(cx, |s, _| {
            let at = time::OffsetDateTime::UNIX_EPOCH;
            s.servers[0].log.push(LogRow::session_break(at));
        });
        workspace.read_with(cx, |ws, cx| copy::export(ws, Export::Log, cx))
    });
    let body = String::from_utf8(log.expect("the log has rows").1).unwrap();
    let last = body.lines().next_back().unwrap();
    let line: serde_json::Value = serde_json::from_str(last).unwrap();
    assert_eq!(line["direction"], "note");
    assert_eq!(line["method"], "session");
    let (name, body) = history.expect("one call was recorded");
    assert_eq!(name, "weather-history.jsonl");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body.trim()).unwrap()["name"],
        "get_weather"
    );

    // Nothing is exported when there is nothing to write.
    cx.update(|cx| {
        state.update(cx, |s, cx| s.select_server(remote, cx));
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // A request needs a selected tool, and its form is built by the
        // render that follows the selection.
        window.click(("item", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let (config, log, curl) = cx.update(|cx| {
        workspace.update(cx, |ws, cx| {
            (
                copy::export(ws, Export::Config, cx)
                    .map(|(n, b)| (n, String::from_utf8(b).unwrap())),
                copy::export(ws, Export::Log, cx),
                copy::request_curl(ws, cx),
            )
        })
    });
    assert!(log.is_none(), "the remote server has logged nothing");
    let (name, body) = config.expect("every server exports a config");
    assert_eq!(name, "remote-config.json");
    assert!(body.contains("Bearer <token>"), "{body}");
    assert!(!body.contains("s3cret"), "the token stays in the keyring");
    let curl = curl.expect("an HTTP server can be reproduced with curl");
    assert!(curl.contains("$MCP_TOKEN"), "{curl}");
    assert!(!curl.contains("s3cret"), "the token stays in the keyring");
    assert!(curl.contains("text/event-stream"), "{curl}");
    // The one action named for the token does produce it.
    let token = cx.update(|cx| workspace.read_with(cx, copy::bearer_token));
    assert_eq!(token.as_deref(), Some("s3cret"));

    // A client configuration read back in: the servers it names are added,
    // its token reaches the keyring, and nothing is connected behind our
    // back.
    let before = cx.update(|cx| state.read(cx).servers.len());
    cx.update(|cx| import_small_config(&workspace, cx));
    let (count, imported) = cx.update(|cx| {
        let s = state.read(cx);
        (
            s.servers.len(),
            s.servers
                .iter()
                .map(|e| e.record.name.clone())
                .collect::<Vec<_>>(),
        )
    });
    // `weather` is already in the sidebar and `broken` describes nothing,
    // so two of the four entries are added.
    assert_eq!(count, before + 2, "two new servers: {imported:?}");
    assert_eq!(
        imported.iter().filter(|n| *n == "weather").count(),
        1,
        "a name already in the sidebar is not added twice"
    );
    assert!(imported.contains(&"notes".to_owned()));
    assert!(imported.contains(&"paid".to_owned()));
    let paid = cx.update(|cx| {
        let s = state.read(cx);
        let entry = s.servers.iter().find(|e| e.record.name == "paid").unwrap();
        let id = coco_mcp::state::keyring_id(&entry.record.spec).unwrap();
        (
            entry.status.clone(),
            s.secrets.get(&id).ok().flatten(),
            entry.record.policy.clone(),
        )
    });
    assert_eq!(paid.0, Status::Off, "an import connects nothing");
    assert_eq!(
        paid.2,
        mcp_core::ServerRequestPolicy::default(),
        "an imported server gets the same request policy as `coco import-config` writes"
    );
    assert_eq!(paid.2.sampling, mcp_core::SamplingPolicy::Prompt);
    assert_eq!(
        paid.1.as_deref(),
        Some("from-the-file"),
        "the token in the file reaches the keyring"
    );

    // The import selected the first server it added; go back to the HTTP
    // one for the rest of the flow.
    cx.update(|cx| {
        state.update(cx, |s, cx| s.select_server(remote, cx));
    });

    // A logged request copies as the whole frame, and as the curl that
    // would send it again.
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.servers[remote].log.push(log_row(&event).unwrap());
            s.log_view.is_open = true;
            cx.notify();
        });
    });
    // The drawer follows the newest row, so address the one just logged.
    let newest = cx.update(|cx| state.read(cx).servers[remote].log.rows().len() - 1);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.right_click(("log-row", newest), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let entries = cx
        .update(|cx| coco_mcp::clip::menu(cx))
        .expect("right-clicking a row opens the menu")
        .0;
    let labels: Vec<String> = entries.iter().map(|e| e.label.to_string()).collect();
    assert_eq!(
        labels,
        [
            "Copy message",
            "Copy as JSON-RPC",
            "Copy as curl",
            "Copy line"
        ]
    );
    let entry = |label: &str| {
        entries
            .iter()
            .find(|e| e.label == label)
            .map(|e| e.text.clone())
            .unwrap()
    };
    let frame: serde_json::Value = serde_json::from_str(&entry("Copy as JSON-RPC")).unwrap();
    assert_eq!(frame["jsonrpc"], "2.0");
    assert_eq!(frame["id"], json!(1));
    assert_eq!(frame["method"], "tools/call");
    assert_eq!(frame["params"]["arguments"]["city"], "Paris");
    let curl = entry("Copy as curl");
    assert!(curl.contains("https://api.example.com/mcp"), "{curl}");
    assert!(curl.contains(r#""method":"tools/call""#), "{curl}");
    assert!(
        curl.contains("$MCP_TOKEN") && !curl.contains("s3cret"),
        "{curl}"
    );
    cx.update(coco_mcp::clip::close_menu);

    // A payload past the row limit keeps only its head, and every way out
    // of the log says how large the message was.
    let large = sink.emit(EventKind::Request {
        direction: Direction::Outbound,
        id: json!(2),
        method: "tools/call".into(),
        params: Some(json!({"name": "upload", "arguments": {"blob": "x".repeat(200 * 1024)}})),
    });
    let row = log_row(&large).unwrap();
    let original = row.truncated.expect("a 200 KB payload is cut");
    let size = coco_mcp::state::size_label(original);
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.servers[remote].log.push(row);
            cx.notify();
        });
    });
    let newest = cx.update(|cx| state.read(cx).servers[remote].log.rows().len() - 1);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.right_click(("log-row", newest), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let entries = cx
        .update(|cx| coco_mcp::clip::menu(cx))
        .expect("the large row has a menu too")
        .0;
    assert!(
        entries.iter().all(|e| e.label != "Copy as curl"),
        "a cut request does not copy as curl"
    );
    let message = &entries[0];
    assert_eq!(message.label, "Copy message");
    assert!(message.text.contains(&size), "{size}: {}", message.text);
    assert!(message.text.contains("originalBytes"));
    cx.update(coco_mcp::clip::close_menu);
    let log = cx.update(|cx| workspace.read_with(cx, |ws, cx| copy::export(ws, Export::Log, cx)));
    let body = String::from_utf8(log.expect("the remote server has logged").1).unwrap();
    let line: serde_json::Value = serde_json::from_str(body.lines().next_back().unwrap()).unwrap();
    assert_eq!(line["payload"]["originalBytes"], original);
    assert!(
        body.len() < 100 * 1024,
        "the export writes the head, not the payload"
    );
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("toggle-log", cx);
        window.render_frame(cx);
    })
    .unwrap();

    // A node of any tree copies from its own right-click menu.
    let row = cx.update(|cx| {
        let id = state.read(cx).servers[remote].record.id.clone();
        format!("rowschema:{id}:get_weather$.type")
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", 0usize), cx);
        window.render_frame(cx);
        window.click("tab-schema", cx);
        window.render_frame(cx);
        window.right_click(row.clone(), cx);
        window.render_frame(cx);
    })
    .unwrap();
    snap(&mut cx, handle, "31-copy-menu");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("copy-menu", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        clipboard(&mut cx).as_deref(),
        Some("object"),
        "a string node copies without its quotes"
    );
    assert!(
        cx.update(|cx| coco_mcp::clip::note(cx)).is_some(),
        "the status bar says what was copied"
    );
    assert!(
        cx.update(|cx| coco_mcp::clip::menu(cx).is_none()),
        "choosing an entry closes the menu"
    );
}

/// Read a small client configuration, the way the File menu does once
/// the open panel has handed back a file.
pub(crate) fn import_small_config(workspace: &gpui_kit::Entity<Workspace>, cx: &mut gpui_kit::App) {
    workspace.update(cx, |ws, cx| {
        import_config(
            ws,
            r#"{"mcpServers": {
                    "notes": {"command": "srv", "args": ["--verbose", "filesystem-server"]},
                    "paid": {"url": "https://paid.test/mcp",
                             "headers": {"Authorization": "Bearer from-the-file"}},
                    "weather": {"command": "already-there"},
                    "broken": {}
                }}"#,
            cx,
        );
    });
}
