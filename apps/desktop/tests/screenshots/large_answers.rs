//! Answers of many rows and many kilobytes.

use std::collections::BTreeMap;

use coco_mcp::state::{AppState, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, point, px, size};
use mcp_core::ServerSpec;
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{clipboard, context, item_index, mock_binary, snap, wait_for_response};

/// A large result is drawn as soon as it is selected: every container of
/// its tree open, only the lines in view built, and the tree scrolls,
/// folds and copies.
pub(crate) fn large_result_flow() {
    use mcp_store::{CallKind, CallRecord, CallStatus};

    let mut cx = context();
    let mut state = demo_state(true);
    let server_id = state.servers[0].record.id.clone();
    let call = |id: &str, name: &str, result: serde_json::Value| CallRecord {
        id: id.into(),
        server_id: server_id.clone(),
        kind: CallKind::Tool,
        name: name.into(),
        args: json!({}),
        result: Some(result),
        status: CallStatus::Ok,
        error: None,
        elapsed_ms: 40,
        at: time::OffsetDateTime::UNIX_EPOCH,
        agent: None,
    };
    // Twenty thousand rows, led by an index longer than a screen.
    let rows: Vec<_> = (0..20_000).map(|i| json!({"id": i, "ok": true})).collect();
    let large = json!({"ids": (0..2_100).collect::<Vec<_>>(), "rows": rows});
    // Three thousand numbers: small in bytes, long in lines.
    let small = json!({"values": (0..3_000).collect::<Vec<_>>()});
    state.servers[0]
        .history
        .push(call("call-large", "list_rows", large));
    state.servers[0]
        .history
        .push(call("call-small", "list_values", small));

    let state = cx.update(|cx| cx.new(|_| state));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("mode", 3usize), cx);
        window.render_frame(cx);
    })
    .unwrap();

    let root = "hist:call-large$";
    let large_row = item_index(&mut cx, &state, "list_rows");
    let row = |i: usize| format!("rowhist:call-large$.rows[{i}]");
    let ids = "hist:call-large$.ids";
    let first_id = "rowhist:call-large$.ids[0]";
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", large_row), cx);
        window.render_frame(cx);
        assert!(window.try_find(root).is_some(), "drawn as selected");
        // Every container starts open, and only the lines in view are
        // built: the index fills the panel, and the rows are below it.
        assert!(window.try_find(first_id).is_some());
        assert!(window.try_find(row(0)).is_none(), "out of view");
        assert!(window.try_find(row(19_999)).is_none());
        // Folding the index brings the rows up; opening it again does
        // the reverse.
        window.click(ids, cx);
        window.render_frame(cx);
        assert!(window.try_find(first_id).is_none(), "folded");
        assert!(
            window.try_find(row(0)).is_some(),
            "the rows follow the folded index"
        );
        assert!(window.try_find(row(19_999)).is_none(), "still out of view");
        window.click(ids, cx);
        window.render_frame(cx);
        assert!(window.try_find(first_id).is_some(), "open again");
        assert!(window.try_find(row(0)).is_none());
        window.click(ids, cx);
        window.render_frame(cx);
        window.right_click("rowhist:call-large$.rows", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let entries = cx
        .update(|cx| coco_mcp::clip::menu(cx))
        .expect("a line has its copy menu")
        .0;
    let path = entries
        .iter()
        .find(|e| e.label == "Copy path")
        .map(|e| e.text.clone());
    assert_eq!(path.as_deref(), Some("$.rows"));
    cx.update(coco_mcp::clip::close_menu);

    // A wheel brings the end of the rows into view, and folding the rows
    // takes them all away.
    let rows = "hist:call-large$.rows";
    cx.update_window(handle.into(), |_, window, cx| {
        let bottom = point(px(0.), px(-4_000_000.));
        window.scroll(row(0), gpui_kit::ScrollDelta::Pixels(bottom), cx);
        window.render_frame(cx);
        assert!(
            window.try_find(row(19_999)).is_some(),
            "scrolled to the end"
        );
        assert!(
            window.try_find(row(0)).is_none(),
            "the start is out of view"
        );
        let top = point(px(0.), px(4_000_000.));
        window.scroll(row(19_999), gpui_kit::ScrollDelta::Pixels(top), cx);
        window.render_frame(cx);
        assert!(window.try_find(row(0)).is_some(), "and back");
        window.click(rows, cx);
        window.render_frame(cx);
        assert!(window.try_find(row(0)).is_none(), "folded");
        assert!(window.try_find(rows).is_some(), "on its one line");
    })
    .unwrap();
    snap(&mut cx, handle, "37-large-result");

    // A result small in bytes is drawn at once, every container open,
    // and still only as far as the view reaches.
    let small_row = item_index(&mut cx, &state, "list_values");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", small_row), cx);
        window.render_frame(cx);
        assert!(window.try_find("hist:call-small$").is_some());
        assert!(window.try_find("rowhist:call-small$.values[0]").is_some());
        assert!(
            window
                .try_find("rowhist:call-small$.values[2999]")
                .is_none(),
            "only the lines in view are built"
        );
    })
    .unwrap();
    // The folds are remembered for the row.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", large_row), cx);
        window.render_frame(cx);
        assert!(window.try_find(root).is_some(), "still shown");
        assert!(window.try_find(row(0)).is_none(), "still folded");
    })
    .unwrap();
}

/// A tool with a large answer, called live: the response is drawn as it
/// arrives, open from its first row, and copies whole.
pub(crate) fn live_large_result_flow() {
    use coco_mcp::calls::ResponseStatus;
    use std::time::Duration;

    let mock = mock_binary();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let mut model = AppState::new(Some(bridge), None);
    let spec = ServerSpec::Stdio {
        command: mock.display().to_string(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    model.add_demo_server("mock", spec, Status::Off);
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| model));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    cx.update(|cx| state.update(cx, |s, cx| s.connect(0, cx)));
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        if cx.update(|cx| state.read(cx).servers[0].status == Status::Connected) {
            break;
        }
    }
    cx.update(|cx| assert_eq!(state.read(cx).servers[0].status, Status::Connected));

    let rows = item_index(&mut cx, &state, "rows");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("item", rows), cx);
        window.render_frame(cx);
        window.click("$.count", cx);
        window.input("20000", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(
        wait_for_response(&mut cx, handle, &state),
        ResponseStatus::Ok
    );
    let prefix = cx.update(|cx| {
        let (server, mode, name) = state.read(cx).response_key().unwrap();
        format!("resp:{server}:{mode:?}:{name}")
    });
    let tree = format!("{prefix}c0$");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(tree.clone()).is_some(),
            "drawn as it arrives"
        );
        assert!(
            window.try_find(format!("row{prefix}c0$[0]")).is_some(),
            "open from the first row"
        );
        assert!(
            window.try_find(format!("row{prefix}c0$[19999]")).is_none(),
            "only the lines in view are built"
        );
        window.click(format!("{prefix}-copy"), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let copied: serde_json::Value =
        serde_json::from_str(&clipboard(&mut cx).unwrap_or_default()).unwrap();
    let text = copied["content"][0]["text"].as_str().unwrap_or_default();
    let listed: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        listed.as_array().map(Vec::len),
        Some(20_000),
        "the header copies the whole answer"
    );
    cx.update(|cx| state.update(cx, |s, cx| s.disconnect(0, cx)));
    cx.run_until_parked();
}
