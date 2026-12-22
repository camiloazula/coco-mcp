//! The rows of the log drawer, from many messages to a narrow header.

use std::collections::BTreeMap;

use coco_mcp::state::{AppState, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use mcp_core::{Direction, EventKind, EventSink, ServerSpec};
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{capture, context, log_row, mock_binary, wait_for_request};

/// A server that sends a burst: everything already queued is filed in one
/// change. Clear lets go of the folds of the rows it removed, and deleting
/// the server lets go of everything kept for it.
pub(crate) fn chatty_server_flow() {
    use coco_mcp::calls::ResponseStatus;
    use coco_mcp::state::{Changed, Dir, Mode};
    use coco_mcp::views::fold_prefix;
    use mcp_store::{CallKind, CallRecord, CallStatus};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    let mock = mock_binary();
    let stdio = |command: String, args: Vec<String>| ServerSpec::Stdio {
        command,
        args,
        env: BTreeMap::default(),
        cwd: None,
    };
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let mut model = AppState::new(Some(bridge), None);
    let schema = vec!["--schema".into(), "v1".into()];
    model.add_demo_server(
        "chatty",
        stdio(mock.display().to_string(), schema),
        Status::Off,
    );
    model.add_demo_server("quiet", stdio("quiet".into(), vec![]), Status::Off);
    let mut cx = context();
    let mut workspace = None;
    let state = cx.update(|cx| cx.new(|_| model));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            workspace = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    let workspace = workspace.unwrap();
    cx.update(|cx| state.update(cx, |s, cx| s.connect(0, cx)));
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        if cx.update(|cx| state.read(cx).servers[0].status == Status::Connected) {
            break;
        }
    }
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(25));
        cx.run_until_parked();
    }
    let (id, quiet, logged) = cx.update(|cx| {
        let s = state.read(cx);
        assert_eq!(s.servers[0].status, Status::Connected);
        let ids = (
            s.servers[0].record.id.clone(),
            s.servers[1].record.id.clone(),
        );
        (ids.0, ids.1, s.servers[0].log.rows().len())
    });

    // Fifty notifications and the call around them, queued before the app
    // gets a turn: the log takes them in one change, not fifty-two.
    let changes = Rc::new(Cell::new(0));
    let counted = changes.clone();
    let counting = cx.update(|cx| {
        cx.subscribe(&state, move |_, _: &Changed, _| {
            counted.set(counted.get() + 1);
        })
    });
    let key = (id.clone(), Mode::Tools, "log".to_owned());
    let burst = json!({"level": "info", "message": "tick", "count": 50});
    cx.update(|cx| state.update(cx, |s, cx| s.call_tool("log".into(), burst, cx)));
    std::thread::sleep(Duration::from_millis(300));
    let mut answered = false;
    for _ in 0..200 {
        cx.run_until_parked();
        let (status, rows) = cx.update(|cx| {
            let s = state.read(cx);
            let status = s.responses.get(&key).map(|r| r.status.clone());
            (status, s.servers[0].log.rows().len())
        });
        if status == Some(ResponseStatus::Ok) && rows >= logged + 52 {
            answered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(counting);
    assert!(answered, "the call and its fifty notifications were logged");
    assert!(
        changes.get() < 10,
        "a burst of 52 messages took {} changes",
        changes.get()
    );

    // A payload fold is kept by row id, and goes with the row on Clear.
    // The drawer follows the newest rows, and among the requests the call
    // is one of those.
    let request = cx.update(|cx| {
        state.read(cx).servers[0]
            .log
            .rows()
            .iter()
            .rposition(|r| r.dir == Dir::Out && r.method == "tools/call")
            .unwrap()
    });
    let root = cx
        .update_window(handle.into(), |_, window, cx| {
            window.click("toggle-log", cx);
            window.render_frame(cx);
            window.click(coco_mcp::state::LogFilter::Requests.label(), cx);
            window.render_frame(cx);
            window.click(("log-row", request), cx);
            window.render_frame(cx);
            let row_id = state.read(cx).servers[0].log.rows()[request].row_id;
            assert!(state.read(cx).log_view.expanded.contains(&row_id));
            let root = format!("{}$", fold_prefix(&id, row_id));
            window.click(root.clone(), cx);
            window.render_frame(cx);
            root
        })
        .unwrap();
    assert!(cx.update(|cx| workspace.read(cx).tree_folds.collapsed.contains(&root)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("clear-log", cx);
        window.render_frame(cx);
        window.click(coco_mcp::state::LogFilter::All.label(), cx);
        window.render_frame(cx);
    })
    .unwrap();
    // The workspace hears what left once the click's update has finished.
    cx.update(|cx| {
        assert!(
            !workspace.read(cx).tree_folds.collapsed.contains(&root),
            "Clear let go of its rows' folds"
        );
        assert!(state.read(cx).log_view.expanded.is_empty());
    });
    // Row ids are per server, so another server's log opens with none.
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.toggle_log_row(s.servers[0].log.next_id(), cx);
            s.select_server(1, cx);
        });
        assert!(state.read(cx).log_view.expanded.is_empty());
        state.update(cx, |s, cx| s.select_server(0, cx));
    });

    // What the workspace kept for both servers, and a recorded call.
    cx.update(|cx| {
        state.update(cx, |s, _| {
            s.servers[0].history.push(CallRecord {
                id: "call-chatty".into(),
                server_id: id.clone(),
                kind: CallKind::Tool,
                name: "log".into(),
                args: json!({}),
                result: None,
                status: CallStatus::Ok,
                error: None,
                elapsed_ms: 1,
                at: time::OffsetDateTime::UNIX_EPOCH,
                agent: None,
            });
        });
        workspace.update(cx, |ws, _| {
            for key in [
                format!("{}$", fold_prefix(&id, 60)),
                format!("schema:{id}:log$"),
                "hist:call-chatty$".to_owned(),
                format!("schema:{quiet}:log$"),
            ] {
                ws.tree_folds.collapsed.insert(key);
            }
        });
    });
    // A request the server is waiting on when it is deleted.
    let elicit = (id.clone(), Mode::Tools, "elicit".to_owned());
    let question = json!({"question": "Still there?"});
    cx.update(|cx| state.update(cx, |s, cx| s.call_tool("elicit".into(), question, cx)));
    wait_for_request(&mut cx, handle, &state);
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.request_delete_selected(cx);
            s.confirm(cx);
        });
    });
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(25));
        cx.run_until_parked();
        if cx.update(|cx| state.read(cx).servers.len() == 1) {
            break;
        }
    }
    // The cancelled call comes back too, and must not bring anything back.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(25));
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("request-dialog").is_none(),
            "the dialog left with its server"
        );
        let s = state.read(cx);
        assert_eq!(s.servers.len(), 1, "the server was deleted");
        assert!(s.pending.is_empty(), "its request was dropped");
        assert!(
            s.responses.get(&key).is_none(),
            "its responses were dropped"
        );
        assert!(s.responses.get(&elicit).is_none());
        assert!(!s.responses.is_pending(&elicit));
        let ws = workspace.read(cx);
        assert!(
            ws.tree_folds
                .collapsed
                .iter()
                .all(|k| !k.contains(&id) && !k.contains("call-chatty")),
            "{:?}",
            ws.tree_folds.collapsed
        );
        assert!(
            ws.tree_folds
                .collapsed
                .contains(&format!("schema:{quiet}:log$"))
        );
    })
    .unwrap();
}

/// An agent's traffic through the gateway, in the log, under its name.
pub(crate) fn log_agent_rows() {
    let mut s = demo_state(true);
    let sink = EventSink::new(64);
    let traffic = [
        EventKind::Request {
            direction: Direction::Outbound,
            id: json!(1),
            method: "tools/call".into(),
            params: Some(json!({"name": "get_forecast", "arguments": {"city": "Oslo"}})),
        },
        EventKind::Response {
            direction: Direction::Inbound,
            id: json!(1),
            method: Some("tools/call".into()),
            result: json!({"content": [{"type": "text", "text": "{\"low\":-2}"}]}),
            elapsed: None,
        },
    ];
    for kind in traffic {
        let event = sink.emit(kind);
        let mut row = log_row(&event).unwrap();
        row.agent = Some("some-agent".into());
        s.servers[0].log.push(row);
    }
    s.log_view.is_open = true;
    s.log_view.expanded.clear();
    capture("76-log-agent", s, true);
}

/// At the window's smallest the drawer's text filter gives way, the
/// header keeps its buttons, and on a server whose level is deprecated
/// the note makes room for the field.
pub(crate) fn narrow_log_header_flow() {
    let modern = |state: &mut AppState| {
        let mut snapshot = serde_json::to_value(state.servers[0].snapshot().unwrap()).unwrap();
        snapshot["protocolVersion"] = json!("2026-07-28");
        snapshot["capabilities"]["logging"] = json!({});
        state.servers[0].set_snapshot(Some(serde_json::from_value(snapshot).unwrap()));
    };
    for (width, deprecated, note) in [
        (800., false, false),
        (800., true, false),
        (960., true, true),
    ] {
        let mut cx = context();
        let mut state = demo_state(true);
        state.log_view.is_open = true;
        if deprecated {
            modern(&mut state);
        }
        let handle = cx
            .open_window(size(px(width), px(500.)), |window, cx| {
                let state = cx.new(|_| state);
                let workspace = cx.new(|cx| Workspace::new(state, window, cx));
                cx.new(|cx| Root::new(workspace, window, cx))
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let what = format!("{width} wide, deprecated: {deprecated}");
            let toggle = window.find("toggle-log").bounds();
            assert!(toggle.right() <= px(width - 12.), "{what}: {toggle:?}");
            let field = window.find("log-filter").bounds();
            assert!(field.size.width >= px(112.), "{what}: {field:?}");
            let count = window.find("log-count").bounds();
            assert!(count.right() <= field.left(), "{what}: {count:?} {field:?}");
            assert_eq!(
                window.try_find("log-level-deprecated").is_some(),
                note,
                "{what}"
            );
        })
        .unwrap();
    }
}
