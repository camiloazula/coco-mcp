//! The middle list: long, empty, changed since, and the palette over it.

use std::collections::BTreeMap;

use coco_mcp::persistence::Persistence;
use coco_mcp::state::{AppState, Status};
use coco_mcp::views::{Workspace, copy};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, HeadlessAppContext, point, px, size};
use mcp_core::ServerSpec;
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{
    capture, context, item_index, log_lines, mock_binary, snap, wait_for_response,
};

/// ⌘K: open, filter, confirm (dispatches the item's action), Esc closes.
pub(crate) fn palette_flow(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) {
    use coco_mcp::state::Mode;
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("commands", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("command-palette").is_some(),
            "palette opens"
        );
    })
    .unwrap();
    cx.run_until_parked();
    snap(cx, handle, "21-command-palette");
    cx.update_window(handle.into(), |_, window, cx| {
        window.input("show reso", cx);
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("command-palette").is_none(),
            "palette closes on confirm"
        );
    })
    .unwrap();
    assert_eq!(cx.update(|cx| state.read(cx).listing.mode), Mode::Resources);

    // Esc closes without acting; the theme survives a round trip.
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("cmd-k", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("command-palette").is_some());
        window.input("dark", cx);
        window.render_frame(cx);
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("command-palette").is_none(), "esc closes");
        window.press("cmd-t", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert!(
        !cx.update(|cx| state.read(cx).preferences.dark),
        "cmd-t flips to light"
    );
    snap(cx, handle, "22-light-live");
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("cmd-t", cx);
    })
    .unwrap();
}

/// History mode: rows, detail, replay and "Open in form".
pub(crate) fn history_flow(
    cx: &mut HeadlessAppContext,
    handle: gpui_kit::WindowHandle<Root>,
    state: &gpui_kit::Entity<AppState>,
) {
    use coco_mcp::calls::ResponseStatus;
    use coco_mcp::state::Mode;
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("mode", 3usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    // Listed at once for a server saved this session; stored calls of a
    // server saved earlier would arrive off the UI thread.
    for _ in 0..200 {
        if cx.update(|cx| state.read(cx).count(Mode::History).is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    let count = cx.update(|cx| state.read(cx).count(Mode::History).unwrap());
    assert!(count >= 9, "calls were recorded: {count}");
    let newest = cx.update(|cx| state.read(cx).items()[0].label.clone());
    assert_eq!(newest, "elicit", "newest first");
    snap(cx, handle, "17-history");

    // Replay the `add` call: a fresh response appears under the row.
    let add = item_index(cx, state, "add");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", add), cx);
        window.render_frame(cx);
    })
    .unwrap();
    snap(cx, handle, "18-history-detail");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("replay", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    let value = cx
        .update(|cx| state.read(cx).response().unwrap().raw["structuredContent"]["value"].clone());
    assert_eq!(value, json!(5.5));
    let count_after = cx.update(|cx| state.read(cx).count(Mode::History).unwrap());
    assert_eq!(count_after, count + 1, "the replay is recorded too");

    // Open in form: back to Tools with `add` selected and its arguments loaded.
    let add = item_index(cx, state, "add");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", add), cx);
        window.render_frame(cx);
        window.click("open-call", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let (mode, name) = cx.update(|cx| {
        let s = state.read(cx);
        (s.listing.mode, s.selected_name())
    });
    assert_eq!(mode, Mode::Tools);
    assert_eq!(name.as_deref(), Some("add"));
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(wait_for_response(cx, handle, state), ResponseStatus::Ok);
    let value = cx
        .update(|cx| state.read(cx).response().unwrap().raw["structuredContent"]["value"].clone());
    assert_eq!(value, json!(5.5), "the loaded arguments were resent");
}

/// Connect to schema v1 of the mock with a stored v2 snapshot:
/// the banner reports the classified changes.
pub(crate) fn diff_banner_flow() {
    let mock = mock_binary();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let store = mcp_store::Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: mock.display().to_string(),
        args: vec!["--schema".into(), "v1".into()],
        env: BTreeMap::default(),
        cwd: None,
    };
    let record = store
        .add_server("mock", &spec, &mcp_core::ServerRequestPolicy::default())
        .unwrap();
    let previous = futures::executor::block_on(bridge.run(async {
        let spec = ServerSpec::Stdio {
            command: "in-process".into(),
            args: vec![],
            env: BTreeMap::default(),
            cwd: None,
        };
        let session = mcp_core::Session::connect_with_transport(
            spec,
            mcp_mockserver::MockServer::serve_duplex(mcp_mockserver::Schema::V2),
            mcp_core::SessionOptions::default(),
        )
        .await
        .unwrap();
        session.snapshot().await.unwrap()
    }))
    .unwrap();
    store.add_snapshot(&record.id, &previous).unwrap();

    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update(|cx| state.update(cx, |s, cx| s.connect(0, cx)));
    let mut connected = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let status = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                state.read(cx).servers[0].status.clone()
            })
            .unwrap();
        if status == Status::Connected {
            connected = true;
            break;
        }
        if let Status::Error(e) = status {
            panic!("connect failed: {e}");
        }
    }
    assert!(connected);
    let diff = cx.update(|cx| state.read(cx).visible_diff().cloned().unwrap());
    assert!(diff.has_breaking(), "{}", diff.summary());
    assert!(
        diff.changes()
            .iter()
            .any(|c| c.name == "multiply" && c.summary == "tool removed")
    );
    // The changed snapshot was stored; the store now has two.
    assert_eq!(store.list_snapshots(&record.id, 10).unwrap().len(), 2);
    snap(&mut cx, handle, "19-changed-banner");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("diff-details", cx);
    })
    .unwrap();
    snap(&mut cx, handle, "20-diff-details");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("diff-dismiss", cx);
        window.render_frame(cx);
        assert!(window.try_find("diff-details").is_none());
    })
    .unwrap();
    assert!(cx.update(|cx| state.read(cx).visible_diff().is_none()));

    // Disconnect: the pane shows the server's settings, whose Connect
    // button connects it again.
    let earlier = cx
        .update_window(handle.into(), |_, window, cx| {
            window.press("cmd-shift-r", cx);
            window.render_frame(cx);
            assert_eq!(state.read(cx).servers[0].status, Status::Off);
            assert!(window.try_find("connect").is_some(), "connect button shown");
            assert!(
                window.try_find("cancel-add").is_none(),
                "nothing to go back to"
            );
            log_lines(state.read(cx).servers[0].log.rows())
        })
        .unwrap();
    assert!(!earlier.is_empty(), "the first session logged");
    snap(&mut cx, handle, "29-disconnected");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let status = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                state.read(cx).servers[0].status.clone()
            })
            .unwrap();
        if status == Status::Connected {
            break;
        }
    }
    assert_eq!(
        cx.update(|cx| state.read(cx).servers[0].status.clone()),
        Status::Connected,
        "the button reconnects"
    );
    cx.update(|cx| {
        let log = state.read(cx).servers[0].log.rows();
        assert!(log.len() > earlier.len());
        assert_eq!(
            log_lines(&log[..earlier.len()]),
            earlier,
            "the first session's rows are kept"
        );
        assert!(
            log[earlier.len()].session_break,
            "a separator starts the new session"
        );
    });

    // Edit the server: the form opens prefilled, saving renames it in the
    // sidebar and the store and reconnects.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("edit-server", cx);
        window.render_frame(cx);
        assert_eq!(state.read(cx).form.editing, Some(0));
        assert!(window.try_find("name").is_some(), "edit form opens");
        assert!(
            window.try_find("command").is_some(),
            "stdio transport prefilled"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "26-edit-server");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("mock edited", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // Still connected from before until the save lands and reconnects.
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let (saved, status) = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let s = state.read(cx);
                (s.form.editing.is_none(), s.servers[0].status.clone())
            })
            .unwrap();
        if saved && status == Status::Connected {
            break;
        }
    }
    cx.update(|cx| {
        let s = state.read(cx);
        assert_eq!(
            s.servers[0].status,
            Status::Connected,
            "reconnected after save"
        );
        assert_eq!(s.servers[0].record.name, "mock edited");
        assert!(s.form.editing.is_none());
    });
    assert_eq!(
        store.get_server(&record.id).unwrap().unwrap().name,
        "mock edited",
        "the store row was updated"
    );

    // Delete the server: the bin opens a confirmation; Cancel keeps it,
    // Delete removes it from the sidebar and the store.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("delete-server", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("confirm-dialog").is_some(),
            "confirmation opens"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "23-delete-confirm");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("confirm-cancel", cx);
        window.render_frame(cx);
        assert!(window.try_find("confirm-dialog").is_none(), "cancel closes");
        assert!(window.try_find(("server", 0usize)).is_some(), "server kept");
    })
    .unwrap();
    // Hover the pencil long enough for its caption to appear.
    cx.update_window(handle.into(), |_, window, cx| {
        window.hover("edit-server", cx);
    })
    .unwrap();
    for _ in 0..12 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
    }
    snap(&mut cx, handle, "27-hover-caption");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("delete-server", cx);
        window.render_frame(cx);
        window.click("confirm-accept", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // The row is deleted off the UI thread; the server leaves the sidebar
    // once it is gone.
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        if cx.update(|cx| state.read(cx).servers.is_empty()) {
            break;
        }
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(("server", 0usize)).is_none(),
            "server removed"
        );
        assert!(
            window.try_find("delete-server").is_none(),
            "no bin without a server"
        );
    })
    .unwrap();
    assert!(cx.update(|cx| state.read(cx).servers.is_empty()));
    assert!(
        store.list_servers().unwrap().is_empty(),
        "store row deleted"
    );
    assert_eq!(
        cx.update(|cx| state.read(cx).persistence.clone()),
        Persistence::Saved,
        "every write of the flow reached the database"
    );
}

/// A saved server's recorded calls are not read at startup. History says
/// it is reading them, they arrive off the UI thread newest first, and an
/// export asked for from another mode waits for them.
pub(crate) fn lazy_history_flow() {
    use coco_mcp::state::{HistoryLoad, Mode};
    use coco_mcp::views::copy::Export;
    let store = mcp_store::Store::open_in_memory().unwrap();
    let policy = mcp_core::ServerRequestPolicy::default();
    for name in ["weather", "files"] {
        let spec = ServerSpec::Stdio {
            command: name.into(),
            args: vec![],
            env: BTreeMap::default(),
            cwd: None,
        };
        let record = store.add_server(name, &spec, &policy).unwrap();
        for call in ["first", "second", "third"] {
            store
                .record_call(mcp_store::NewCall {
                    server_id: record.id.clone(),
                    kind: mcp_store::CallKind::Tool,
                    name: format!("{name}-{call}"),
                    args: json!({}),
                    result: None,
                    status: mcp_store::CallStatus::Ok,
                    error: None,
                    elapsed_ms: 1,
                    agent: None,
                })
                .unwrap();
        }
    }
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let model = AppState::new(Some(bridge), Some(store.clone()));
    let index = |name: &str| {
        model
            .servers
            .iter()
            .position(|s| s.record.name == name)
            .unwrap()
    };
    let (weather, files) = (index("weather"), index("files"));
    let newest_first: Vec<String> = store
        .list_calls(Some(&model.servers[weather].record.id), 10)
        .unwrap()
        .into_iter()
        .map(|call| call.id)
        .collect();
    for entry in &model.servers {
        assert!(entry.history.calls().is_empty(), "nothing read at startup");
        assert_eq!(entry.history.load(), HistoryLoad::Unread);
    }
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| model));
    let state_for_window = state.clone();
    let mut workspace = None;
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            workspace = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    let workspace = workspace.unwrap();
    cx.update(|cx| state.update(cx, |s, cx| s.select_server(weather, cx)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            state.read(cx).servers[weather].history.load(),
            HistoryLoad::Unread,
            "selecting a server in Tools reads nothing"
        );
        window.click(("mode", 3usize), cx);
        window.render_frame(cx);
        assert!(window.try_find("history-loading").is_some(), "reading");
        let s = state.read(cx);
        assert_eq!(s.servers[weather].history.load(), HistoryLoad::Loading);
        assert_eq!(s.count(Mode::History), None);

        // A call recorded while the stored ones are read (here the newest
        // of them, which the read then lists once) stays out of sight:
        // no count, no key selects it, and no detail is drawn for it.
        let id = s.servers[weather].record.id.clone();
        let newest = store.list_calls(Some(&id), 1).unwrap().remove(0);
        state.update(cx, |s, cx| {
            s.servers[weather].history.push(newest);
            assert_eq!(s.list_count(), "", "no count while reading");
            s.move_item(1, cx);
            assert_eq!(s.listing.selected, None, "no key selects an undrawn row");
            s.listing.selected = Some(0);
            cx.notify();
        });
        window.render_frame(cx);
        assert!(
            window.try_find("history-loading").is_some(),
            "still reading"
        );
        assert!(window.try_find("open-call").is_none(), "no call detail");
    })
    .unwrap();
    let wait_until_read = |cx: &mut HeadlessAppContext, ix: usize| {
        for _ in 0..200 {
            if cx.update(|cx| state.read(cx).servers[ix].history.load() == HistoryLoad::Read) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.run_until_parked();
        }
        panic!("history was not read");
    };
    wait_until_read(&mut cx, weather);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("history-loading").is_none());
        assert!(window.try_find(("item", 0usize)).is_some(), "rows drawn");
        assert!(
            window.try_find("open-call").is_some(),
            "the selected call is shown once read"
        );
        assert_eq!(
            state.read(cx).list_count(),
            format!("{0}/{0}", newest_first.len())
        );
    })
    .unwrap();
    let (listed, exported) = cx.update(|cx| {
        let names: Vec<String> = state
            .read(cx)
            .items()
            .iter()
            .map(|i| i.name.clone())
            .collect();
        (
            names,
            workspace.read_with(cx, |ws, cx| copy::export(ws, Export::History, cx)),
        )
    });
    assert_eq!(listed, newest_first, "newest first");
    let (_, body) = exported.expect("the read history exports");
    assert_eq!(String::from_utf8(body).unwrap().lines().count(), 3);

    // From Tools, another saved server's history export starts reading
    // its calls and waits for them, and stays that server's export when
    // the selection moves on before they arrive.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("mode", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| state.update(cx, |s, cx| s.select_server(files, cx)));
    let mut export =
        cx.update(|cx| workspace.update(cx, |ws, cx| copy::export_ready(ws, Export::History, cx)));
    assert_eq!(export.try_recv(), Ok(None), "waits for the read");
    cx.update(|cx| {
        assert_eq!(
            state.read(cx).servers[files].history.load(),
            HistoryLoad::Loading,
            "the export started the read"
        );
        state.update(cx, |s, cx| s.select_server(weather, cx));
    });
    wait_until_read(&mut cx, files);
    cx.run_until_parked();
    let (name, body) = export
        .try_recv()
        .unwrap()
        .expect("resolved once read")
        .expect("the files history exports");
    assert_eq!(name, "files-history.jsonl", "the server it was asked for");
    let body = String::from_utf8(body).unwrap();
    assert_eq!(body.lines().count(), 3);
    assert!(body.lines().all(|line| line.contains("files-")));
    let mut again = cx.update(|cx| state.update(cx, |s, cx| s.history_ready(files, cx)));
    assert_eq!(
        again.try_recv(),
        Ok(Some(())),
        "a read history is ready at once"
    );
}

/// A server with three thousand tools: the list builds only the rows in
/// view, a wheel brings later rows in, and a key that moves the selection
/// past the bottom edge scrolls it back into view. A recorded call opened
/// in the form selects its tool far down the list and scrolls it into view.
pub(crate) fn long_list_flow() {
    use coco_mcp::state::Mode;

    let mut model = demo_state(true);
    let tools: Vec<_> = (0..3_000)
        .map(|i| json!({"name": format!("tool-{i:04}"), "inputSchema": {"type": "object"}}))
        .collect();
    let snapshot = serde_json::from_value(json!({
        "protocolVersion": "2025-06-18",
        "serverInfo": {"name": "weather", "version": "0.4.1"},
        "capabilities": {"tools": {}},
        "tools": tools,
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap();
    model.servers[0].set_snapshot(Some(snapshot));
    let server_id = model.servers[0].record.id.clone();
    model.servers[0].history.push(mcp_store::CallRecord {
        id: "call-far".into(),
        server_id,
        kind: mcp_store::CallKind::Tool,
        name: "tool-2500".into(),
        args: json!({}),
        result: Some(json!({"content": []})),
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 3,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    });
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| model));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("item", 0usize)).is_some());
        assert!(
            window.try_find(("item", 2999usize)).is_none(),
            "rows out of view are not built"
        );
        window.click(("item", 3usize), cx);
        assert_eq!(state.read(cx).selected_name().as_deref(), Some("tool-0003"));

        let down = point(px(0.), px(-2800.));
        window.scroll("item-rows", gpui_kit::ScrollDelta::Pixels(down), cx);
        window.render_frame(cx);
        assert!(window.try_find(("item", 100usize)).is_some(), "scrolled");
        assert!(window.try_find(("item", 0usize)).is_none());

        window.click(("item", 100usize), cx);
        for _ in 0..40 {
            window.press("down", cx);
        }
        window.render_frame(cx);
        assert_eq!(state.read(cx).listing.selected, Some(140));
        let row = window.find(("item", 140usize));
        assert!(row.visible(), "the selection is scrolled into view");

        state.update(cx, |s, cx| {
            s.set_mode(Mode::History, cx);
            let ix = s.items().iter().position(|i| i.name == "call-far");
            s.select_item(ix.unwrap(), cx);
        });
        window.render_frame(cx);
        window.click("open-call", cx);
        window.render_frame(cx);
        let s = state.read(cx);
        assert_eq!(s.listing.mode, Mode::Tools);
        assert_eq!(s.selected_name().as_deref(), Some("tool-2500"));
        let ix = s.listing.selected.unwrap();
        let row = window.find(("item", ix));
        assert!(
            row.visible(),
            "the tool opened by name is scrolled into view"
        );
    })
    .unwrap();
}

/// History, with calls agents made through the gateway beside one made
/// in Coco: the agent's name in the list, and whose call it was in the
/// detail, where it can be replayed.
pub(crate) fn history_agent_calls() {
    use coco_mcp::state::Mode;
    use mcp_store::{CallKind, CallRecord, CallStatus};
    let mut s = demo_state(true);
    let server_id = s.servers[0].record.id.clone();
    let call = |id: &str,
                name: &str,
                args: serde_json::Value,
                result: serde_json::Value,
                status: CallStatus,
                agent: Option<&str>| CallRecord {
        id: id.into(),
        server_id: server_id.clone(),
        kind: CallKind::Tool,
        name: name.into(),
        args,
        result: Some(result),
        error: None,
        elapsed_ms: 140,
        at: time::OffsetDateTime::UNIX_EPOCH,
        status,
        agent: agent.map(str::to_owned),
    };
    let text = |t: &str| json!({"content": [{"type": "text", "text": t}]});
    s.servers[0].history.push(call(
        "c1",
        "search_city",
        json!({"query": "Bergen"}),
        text("Bergen, NO"),
        CallStatus::Ok,
        None,
    ));
    s.servers[0].history.push(call(
        "c2",
        "get_alerts",
        json!({"region": "NO-46"}),
        json!({"isError": true, "content": [{"type": "text", "text": "upstream timeout"}]}),
        CallStatus::ToolError,
        Some("cursor"),
    ));
    s.servers[0].history.push(call(
        "c3",
        "get_forecast",
        json!({"city": "Oslo", "days": 3}),
        text("Oslo: -2 to 1 C, light snow"),
        CallStatus::Ok,
        Some("some-agent"),
    ));
    s.servers[0].history.push(call(
        "c4",
        "get_weather",
        json!({"city": "Oslo", "units": "metric"}),
        text("{\"temp\":-1.4}"),
        CallStatus::Ok,
        Some("some-agent"),
    ));
    s.listing.mode = Mode::History;
    s.listing.selected = Some(1);
    capture("77-history-agent", s, true);
}
