//! Connections that half work, fail, chat or carry a token.

use std::collections::BTreeMap;

use coco_mcp::persistence::Persistence;
use coco_mcp::state::{AppState, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use mcp_core::ServerSpec;
use serde_json::json;

use crate::harness::{
    context, http_addr, item_index, log_lines, mock_binary, out_dir, snap, wait_for_failed_start,
    wait_for_response,
};

/// Drives a server whose resource list is broken.
///
/// It never implemented templates either. The session is kept, the resources
/// view says why it is empty, the partial snapshot does not become the
/// baseline, and tools still answer.
pub(crate) fn tolerant_connect_flow() {
    use coco_mcp::calls::ResponseStatus;
    use coco_mcp::state::Mode;
    let mock = mock_binary();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let store = mcp_store::Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: mock.display().to_string(),
        args: ["--schema", "v1", "--no-templates", "--broken-resources"]
            .map(String::from)
            .to_vec(),
        env: BTreeMap::default(),
        cwd: None,
    };
    let record = store
        .add_server("mock", &spec, &mcp_core::ServerRequestPolicy::default())
        .unwrap();
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update(|cx| state.update(cx, |state, cx| state.connect(0, cx)));
    let mut connected = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let status = cx.update(|cx| state.read(cx).servers[0].status.clone());
        if status == Status::Connected {
            connected = true;
            break;
        }
        if let Status::Error(error) = status {
            panic!("a failing list failed the connect: {error}");
        }
    }
    assert!(connected, "the server connects");
    cx.update(|cx| {
        let state = state.read(cx);
        let failures = state.list_failures(Mode::Resources);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].method, "resources/list");
        assert!(state.list_failures(Mode::Tools).is_empty());
        let status = state.status_text(false);
        assert!(status.contains("resources/list failed"), "{status}");
        assert_eq!(state.persistence, Persistence::Saved);
    });
    assert!(
        store.list_snapshots(&record.id, 10).unwrap().is_empty(),
        "a partial snapshot is not stored"
    );
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("list-failure").is_none(), "tools were read");
        window.click(("mode", 1usize), cx);
        window.render_frame(cx);
        assert_eq!(state.read(cx).listing.mode, Mode::Resources);
        assert!(
            window.try_find("list-failure").is_some(),
            "the list column says why it is empty"
        );
        assert!(
            window.try_find("list-failure-detail").is_some(),
            "so does the detail pane"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "34-list-failed");

    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("mode", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let echo = item_index(&mut cx, &state, "echo");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", echo), cx);
        window.render_frame(cx);
        window.click("$.text", cx);
        window.input("still here", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(
        wait_for_response(&mut cx, handle, &state),
        ResponseStatus::Ok
    );
}

/// Drives a mode with a failed list beside one that was read.
///
/// The list column names the failure above the items that arrived. The detail
/// pane asks for a selection instead of saying nothing could be listed, also
/// once the filter hides every row.
pub(crate) fn failed_list_beside_items_flow() {
    use coco_mcp::state::Mode;
    let mut model = AppState::new(None, None);
    let spec = ServerSpec::Stdio {
        command: "files".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let index = model.add_demo_server("files", spec, Status::Connected);
    let snapshot = serde_json::from_value(json!({
        "protocolVersion": "2025-06-18",
        "serverInfo": {"name": "files", "version": "1.0.0"},
        "capabilities": {"resources": {}},
        "resourceTemplates": [{"uriTemplate": "file:///{path}", "name": "file"}],
        "listFailures": [{"method": "resources/list", "error": "internal error"}],
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap();
    model.servers[index].set_snapshot(Some(snapshot));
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
        window.click(("mode", 1usize), cx);
        window.render_frame(cx);
        assert_eq!(state.read(cx).listing.mode, Mode::Resources);
        assert!(
            window.try_find("list-failure").is_some(),
            "the list column names the failure"
        );
        assert!(
            window.try_find(("item", 0usize)).is_some(),
            "above the template that was read"
        );
        assert!(
            window.try_find("list-failure-detail").is_none(),
            "the detail pane asks for a selection"
        );
        window.click("filter", cx);
        window.input("no such resource", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(state.read(cx).listing.filter, "no such resource");
        assert!(
            window.try_find(("item", 0usize)).is_none(),
            "the filter hides the template"
        );
        assert!(
            window.try_find("list-failure-detail").is_none(),
            "a hidden row is still there to select"
        );
    })
    .unwrap();
}

/// Drives a server that exits while starting.
///
/// Its stderr says why, and Retry keeps that explanation above a separator
/// instead of clearing it.
pub(crate) fn failed_connect_keeps_its_log_flow() {
    use coco_mcp::state::LogFilter;
    let mock = mock_binary();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let mut model = AppState::new(Some(bridge), None);
    model.add_demo_server(
        "mock",
        ServerSpec::Stdio {
            command: mock.display().to_string(),
            args: vec!["--bogus".into()],
            env: BTreeMap::default(),
            cwd: None,
        },
        Status::Off,
    );
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| model));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update(|cx| state.update(cx, |state, cx| state.connect(0, cx)));
    let first = wait_for_failed_start(&mut cx, &state, 0);
    assert!(
        first.iter().all(|row| !row.session_break),
        "a first connect has nothing to separate"
    );

    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let log = wait_for_failed_start(&mut cx, &state, first.len() + 1);
    assert_eq!(
        log_lines(&log[..first.len()]),
        log_lines(&first),
        "the failed session's stderr and failure are kept"
    );
    assert!(log[first.len()].session_break, "a separator follows them");

    let separator = ("log-row", first.len());
    // The drawer follows the newest rows; the Errors filter keeps both
    // sessions short enough for the separator to stay in view.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("toggle-log", cx);
        window.render_frame(cx);
        window.click(LogFilter::Errors.label(), cx);
        window.render_frame(cx);
        assert!(window.try_find(separator).is_some(), "the drawer draws it");
    })
    .unwrap();
    snap(&mut cx, handle, "36-log-session-break");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(LogFilter::Stderr.label(), cx);
        window.render_frame(cx);
        let state = state.read(cx);
        assert_eq!(state.log_view.filter, LogFilter::Stderr);
        assert!(
            state.visible_log().contains(&first.len()),
            "a filter does not hide where the sessions meet"
        );
    })
    .unwrap();
}

/// Drives the HTTP transport with a bearer token typed into the form.
///
/// The token is kept in the (in-memory) secret store and the mock requires it.
pub(crate) fn http_bearer_flow() {
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let server = futures::executor::block_on(bridge.run(async move {
        let addr = http_addr(0);
        mcp_mockserver::http::serve_http_at(
            mcp_mockserver::Schema::V2,
            mcp_mockserver::http::HttpAuth::Bearer("s3cret".into()),
            &addr,
        )
        .await
    }))
    .unwrap()
    .unwrap();
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), None)));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    let url = server.url.clone();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("add-server", cx);
        window.render_frame(cx);
        window.click("name", cx);
        window.input("remote", cx);
        window.click("transport-http", cx);
        window.render_frame(cx);
        window.click("url", cx);
        window.input(&url, cx);
        window.click("auth-bearer", cx);
        window.render_frame(cx);
        window.click("token", cx);
        window.input("s3cret", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.capture_screenshot(handle.into())
        .unwrap()
        .save(out_dir().join("13-add-http-bearer.png"))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let mut connected = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        // No server until its row is saved off the UI thread.
        let status = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                state
                    .read(cx)
                    .servers
                    .first()
                    .map(|server| server.status.clone())
            })
            .unwrap();
        if status == Some(Status::Connected) {
            connected = true;
            break;
        }
        if let Some(Status::Error(error)) = status {
            panic!("connect failed: {error}");
        }
    }
    assert!(connected, "http bearer server should connect");
    cx.update(|cx| {
        let state = state.read(cx);
        assert!(
            state
                .secrets
                .get(&secret_key(&state.servers[0].record.spec))
                .unwrap()
                .is_some()
        );
        assert!(
            state.servers[0]
                .snapshot()
                .unwrap()
                .tool("multiply")
                .is_some()
        );
    });
    cx.capture_screenshot(handle.into())
        .unwrap()
        .save(out_dir().join("14-http-connected.png"))
        .unwrap();
    server.shutdown();
}

fn secret_key(spec: &ServerSpec) -> String {
    match spec {
        ServerSpec::Http {
            auth: mcp_core::AuthRef::Bearer { keyring_id },
            ..
        } => keyring_id.clone(),
        other => panic!("expected bearer spec, got {other:?}"),
    }
}
