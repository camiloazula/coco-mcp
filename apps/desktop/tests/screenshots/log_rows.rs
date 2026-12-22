//! The rows of the log drawer, from many messages to a narrow header.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use coco_mcp::calls::ResponseStatus;
use coco_mcp::state::{AppState, Changed, Dir, Mode, Status};
use coco_mcp::views::{Workspace, fold_prefix};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use mcp_core::{Direction, EventKind, EventSink, ServerSpec};
use mcp_store::{CallKind, CallRecord, CallStatus};
use serde_json::json;

use crate::demo::demo_state;
use crate::harness::{capture, context, log_row, mock_binary, wait_for_request};
use crate::protocol::{Live, open};

/// Drives a server that sends a burst.
///
/// Everything already queued is filed in one change. Clear lets go of the folds
/// of the rows it removed, and deleting the server lets go of everything kept
/// for it.
pub(crate) fn chatty_server_flow() {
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
    let mut live = open(model, mcp_store::Store::open_in_memory().unwrap());
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("the server connects", |state| {
        state.servers[0].status == Status::Connected
    });
    live.settle();
    let (id, quiet, logged) = live.cx.update(|cx| {
        let state = live.state.read(cx);
        let ids = (
            state.servers[0].record.id.clone(),
            state.servers[1].record.id.clone(),
        );
        (ids.0, ids.1, state.servers[0].log.rows().len())
    });
    burst_is_filed_together(&mut live, &id, logged);
    clear_lets_go_of_folds(&mut live, &id);
    delete_lets_go_of_the_server(&mut live, &id, &quiet);
}

/// Files fifty notifications and the call around them in a few changes.
fn burst_is_filed_together(live: &mut Live, id: &str, logged: usize) {
    // Fifty notifications and the call around them, queued before the app
    // gets a turn: the log takes them in one change, not fifty-two.
    let changes = Rc::new(Cell::new(0));
    let counted = changes.clone();
    let counting = live.cx.update(|cx| {
        cx.subscribe(&live.state, move |_, _: &Changed, _| {
            counted.set(counted.get() + 1);
        })
    });
    let key = (id.to_owned(), Mode::Tools, "log".to_owned());
    let burst = json!({"level": "info", "message": "tick", "count": 50});
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.call_tool("log".into(), burst, cx));
    });
    std::thread::sleep(Duration::from_millis(300));
    live.wait_unseen("the call and its fifty notifications are logged", |state| {
        let status = state
            .responses
            .get(&key)
            .map(|response| response.status.clone());
        status == Some(ResponseStatus::Ok) && state.servers[0].log.rows().len() >= logged + 52
    });
    drop(counting);
    assert!(
        changes.get() < 10,
        "a burst of 52 messages took {} changes",
        changes.get()
    );
}

/// Drops the folds of the rows that Clear removes.
fn clear_lets_go_of_folds(live: &mut Live, id: &str) {
    // A payload fold is kept by row id, and goes with the row on Clear.
    // The drawer follows the newest rows, and among the requests the call
    // is one of those.
    let request = live.cx.update(|cx| {
        live.state.read(cx).servers[0]
            .log
            .rows()
            .iter()
            .rposition(|row| row.dir == Dir::Out && row.method == "tools/call")
            .unwrap()
    });
    let root = live
        .cx
        .update_window(live.handle.into(), |_, window, cx| {
            window.click("toggle-log", cx);
            window.render_frame(cx);
            window.click(coco_mcp::state::LogFilter::Requests.label(), cx);
            window.render_frame(cx);
            window.click(("log-row", request), cx);
            window.render_frame(cx);
            let row_id = live.state.read(cx).servers[0].log.rows()[request].row_id;
            assert!(live.state.read(cx).log_view.expanded.contains(&row_id));
            let root = format!("{}$", fold_prefix(id, row_id));
            window.click(root.clone(), cx);
            window.render_frame(cx);
            root
        })
        .unwrap();
    assert!(
        live.cx
            .update(|cx| live.workspace.read(cx).tree_folds.collapsed.contains(&root))
    );
    live.cx
        .update_window(live.handle.into(), |_, window, cx| {
            window.click("clear-log", cx);
            window.render_frame(cx);
            window.click(coco_mcp::state::LogFilter::All.label(), cx);
            window.render_frame(cx);
        })
        .unwrap();
    // The workspace hears what left once the click's update has finished.
    live.cx.update(|cx| {
        assert!(
            !live.workspace.read(cx).tree_folds.collapsed.contains(&root),
            "Clear let go of its rows' folds"
        );
        assert!(live.state.read(cx).log_view.expanded.is_empty());
    });
    // Row ids are per server, so another server's log opens with none.
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.toggle_log_row(state.servers[0].log.next_id(), cx);
            state.select_server(1, cx);
        });
        assert!(live.state.read(cx).log_view.expanded.is_empty());
        live.state
            .update(cx, |state, cx| state.select_server(0, cx));
    });
}

/// Drops everything kept for a server once it is deleted.
fn delete_lets_go_of_the_server(live: &mut Live, id: &str, quiet: &str) {
    // What the workspace kept for both servers, and a recorded call.
    live.cx.update(|cx| {
        live.state.update(cx, |state, _| {
            state.servers[0].history.push(CallRecord {
                id: "call-chatty".into(),
                server_id: id.to_owned(),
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
        live.workspace.update(cx, |workspace, _| {
            for key in [
                format!("{}$", fold_prefix(id, 60)),
                format!("schema:{id}:log$"),
                "hist:call-chatty$".to_owned(),
                format!("schema:{quiet}:log$"),
            ] {
                workspace.tree_folds.collapsed.insert(key);
            }
        });
    });
    let key = (id.to_owned(), Mode::Tools, "log".to_owned());
    // A request the server is waiting on when it is deleted.
    let elicit = (id.to_owned(), Mode::Tools, "elicit".to_owned());
    let question = json!({"question": "Still there?"});
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.call_tool("elicit".into(), question, cx);
        });
    });
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.request_delete_selected(cx);
            state.confirm(cx);
        });
    });
    live.wait("the server is deleted", |state| state.servers.len() == 1);
    // The cancelled call comes back too, and must not bring anything back.
    live.settle();
    live.cx
        .update_window(live.handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("request-dialog").is_none(),
                "the dialog left with its server"
            );
            let state = live.state.read(cx);
            assert_eq!(state.servers.len(), 1, "the server was deleted");
            assert!(state.pending.is_empty(), "its request was dropped");
            assert!(
                state.responses.get(&key).is_none(),
                "its responses were dropped"
            );
            assert!(state.responses.get(&elicit).is_none());
            assert!(!state.responses.is_pending(&elicit));
            let workspace = live.workspace.read(cx);
            assert!(
                workspace
                    .tree_folds
                    .collapsed
                    .iter()
                    .all(|key| !key.contains(id) && !key.contains("call-chatty")),
                "{:?}",
                workspace.tree_folds.collapsed
            );
            assert!(
                workspace
                    .tree_folds
                    .collapsed
                    .contains(&format!("schema:{quiet}:log$"))
            );
        })
        .unwrap();
}

/// Draws an agent's traffic through the gateway, in the log, under its name.
pub(crate) fn log_agent_rows() {
    let mut state = demo_state(true);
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
        state.servers[0].log.push(row);
    }
    state.log_view.is_open = true;
    state.log_view.expanded.clear();
    capture("76-log-agent", state, true);
}

/// Drives the drawer's header at the window's smallest.
///
/// The text filter gives way and the header keeps its buttons. On a server
/// whose level is deprecated the note makes room for the field.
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
