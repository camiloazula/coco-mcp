//! Headless flows for what goes wrong.
//!
//! - A call the server refuses.
//! - A server that dies mid-session.
//! - Server requests that are cancelled, declined, queued behind each other or
//!   sent in URL mode.
//! - Replaying the reads and prompts History recorded.

use std::collections::BTreeMap;

use coco_mcp::calls::ResponseStatus;
use coco_mcp::state::{AppState, Mode, Screen, Status};
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Map, Value, json};

use crate::harness::{item_index, snap, wait_for_request};
use crate::protocol::{Live, live};

/// Returns the finished response of tool `name`, whether or not it is selected.
fn finished(live: &mut Live, name: &str) -> (ResponseStatus, Value) {
    let id = live
        .cx
        .update(|cx| live.state.read(cx).servers[0].record.id.clone());
    let key = (id, Mode::Tools, name.to_owned());
    let done = key.clone();
    live.wait(&format!("{name} answers"), move |state: &AppState| {
        state
            .responses
            .get(&done)
            .is_some_and(|response| response.status != ResponseStatus::Pending)
    });
    live.cx.update(|cx| {
        let response = live.state.read(cx).responses.get(&key).unwrap();
        (response.status.clone(), response.raw.clone())
    })
}

fn text(raw: &Value) -> String {
    raw["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Checks that a request the server refuses shows why in place of a result.
pub(crate) fn failed_call_flow() {
    let mut live = live(&["--schema", "v1"], None);
    // A URI the server does not have: it answers resource not found, a
    // JSON-RPC error rather than a result.
    live.select(Mode::Resources, "mock://text/hello");
    let read = |live: &mut Live, uri: &str| {
        let uri = uri.to_owned();
        live.cx.update(|cx| {
            live.state.update(cx, |state, cx| {
                state.read_resource("mock://text/hello".into(), uri, cx);
            });
        });
    };
    read(&mut live, "mock://nope");
    let (status, _) = live.answered();
    assert!(matches!(status, ResponseStatus::Failed(_)), "{status:?}");
    live.ui(|window, _| {
        assert!(
            window.try_find("call-error").is_some(),
            "the error is shown"
        );
    });
    snap(&mut live.cx, live.handle, "49-failed-call");
    // The next good read replaces it.
    read(&mut live, "mock://text/hello");
    assert!(live.text().starts_with("Hello"));
    live.ui(|window, _| assert!(window.try_find("call-error").is_none()));
}

/// Drives a server process that exits mid-session.
///
/// It leaves its log, says the server ended the session, and connects again.
pub(crate) fn crash_mid_session_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("stderr", json!({"lines": ["about to exit"]}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    let said = |state: &AppState| {
        state.servers[0]
            .log
            .rows()
            .iter()
            .any(|row| row.method == "stderr" && row.body == "about to exit")
    };
    live.wait("the stderr line is logged", said);
    live.call("exit", json!({"code": 3}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.wait("the session ends", |state| {
        state.servers[0].status != Status::Connected
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(said(state), "the log outlives the process");
        assert!(!state.response_pending());
        assert_eq!(
            state.servers[0].status,
            Status::Error("The server ended the session.".into()),
            "a crash is not a disconnect"
        );
        assert!(
            state.servers[0]
                .log
                .rows()
                .iter()
                .any(|row| row.method == "failed" && row.is_error),
            "the log says it failed, as the pane does"
        );
    });
    // The server is shown as its settings, the failure under the fields and
    // Connect as the way back.
    live.ui(|window, _| {
        assert!(window.try_find("connect-error").is_some(), "why");
        assert!(window.try_find("connect").is_some(), "a way back");
        // The settings are the pane: no pencil opens them again.
        assert!(window.try_find("edit-server").is_none());
        // The tools are the last connection's: said so, and not opened.
        assert!(window.try_find("list-stale").is_some());
    });
    let before = live.cx.update(|cx| live.state.read(cx).listing.selected);
    live.ui(|window, cx| window.click(("item", 0usize), cx));
    live.ui(|window, _| {
        assert_eq!(
            window.find("status-text").label(),
            Some("Connect the server to open it"),
            "a faint row says why"
        );
    });
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| state.move_item(1, cx));
        assert_eq!(
            live.state.read(cx).listing.selected,
            before,
            "neither a click nor a key selects a row"
        );
    });
    snap(&mut live.cx, live.handle, "50-server-exited");
    // With the settings as the pane, ⌘E (the menu, the palette) goes to
    // them rather than opening a second copy.
    live.ui(|window, cx| window.press("cmd-e", cx));
    live.ui(|window, _| {
        assert_eq!(
            window.find("name").focused(),
            Some(true),
            "the keyboard is in the form"
        );
    });
    live.cx.update(|cx| {
        assert_eq!(
            live.state.read(cx).form.screen,
            Screen::Detail,
            "no second form"
        );
    });
    reconnect_after_the_crash(&mut live);
}

/// Connects again after the crash: first with a command that fails, then as saved.
fn reconnect_after_the_crash(live: &mut Live) {
    // A reconnect that fails keeps the last connection's lists.
    let spec = live
        .cx
        .update(|cx| live.state.read(cx).servers[0].record.spec.clone());
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.servers[0].record.spec = mcp_core::ServerSpec::Stdio {
                command: "/nonexistent/coco-mock".into(),
                args: Vec::new(),
                env: BTreeMap::default(),
                cwd: None,
            };
            state.connect(0, cx);
        });
    });
    live.wait("the reconnect fails", |state| {
        matches!(state.servers[0].status, Status::Error(_))
    });
    live.ui(|window, _| {
        assert!(
            window.try_find("list-stale").is_some(),
            "the lists are kept"
        );
    });
    live.cx.update(|cx| {
        assert!(live.state.read(cx).items_total() > 0);
        live.state
            .update(cx, |state, _| state.servers[0].record.spec = spec);
    });
    // The pane's Connect, with the settings as saved, just connects: the
    // tool selected before the crash is selected again, nothing is saved.
    let tool = live.cx.update(|cx| live.state.read(cx).selected_name());
    live.ui(|window, cx| window.click("connect", cx));
    live.wait("it connects again", |state| {
        state.servers[0].status == Status::Connected
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert_eq!(
            state.selected_name(),
            tool,
            "the selection outlives the crash"
        );
        assert_eq!(state.form.screen, Screen::Detail, "no edit form was opened");
    });
    live.ui(|window, _| {
        assert!(
            window.try_find("list-stale").is_none(),
            "the rows open again"
        );
        assert!(window.try_find("edit-server").is_some());
    });
    live.call("echo", json!({"text": "back"}));
    assert_eq!(live.text(), "back");
}

/// Checks that the edit form's button says what saving will do.
///
/// It speaks of the session as it is now: Save & reconnect while connected.
/// Once the row's plug has disconnected the server under the open form it says
/// Connect, and back again.
pub(crate) fn edit_form_follows_the_session_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.cx
        .update(|cx| live.state.update(cx, AppState::show_edit_selected));
    live.ui(|window, _| {
        assert_eq!(window.find("connect").label(), Some("Save & reconnect"));
    });
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.toggle_connection(0, cx));
    });
    live.ui(|window, _| {
        assert_eq!(
            window.find("connect").label(),
            Some("Connect"),
            "no session to end"
        );
    });
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.toggle_connection(0, cx));
    });
    live.wait("connected again", |state| {
        state.servers[0].status == Status::Connected
    });
    live.ui(|window, _| {
        assert_eq!(window.find("connect").label(), Some("Save & reconnect"));
    });
}

/// Drives server requests the user does not simply accept.
///
/// - Esc cancels, and Decline declines.
/// - A second request waits for the first.
/// - Roots can be sent empty.
/// - A URL elicitation shows the URL it would open.
pub(crate) fn request_outcomes_flow() {
    let mut live = live(&["--schema", "v1"], None);

    live.call("elicit", json!({"question": "stay?"}));
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.ui(|window, cx| window.press("escape", cx));
    assert_eq!(live.text(), "cancelled");

    // Two requests at once: the second waits behind the first. It is sent
    // once the first has arrived, so they are always shown in this order.
    live.show(Mode::Tools);
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.call_tool("elicit".into(), json!({"question": "first?"}), cx);
        });
    });
    live.wait("the first request arrives", |state| {
        state.pending.len() == 1
    });
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.call_tool("sample".into(), json!({"prompt": "second"}), cx);
        });
    });
    live.wait("both requests arrive", |state| state.pending.len() == 2);
    let sampling_shown = |live: &mut Live| {
        live.cx.update(|cx| {
            matches!(
                live.state
                    .read(cx)
                    .current_request()
                    .map(|request| &request.request.kind),
                Some(mcp_core::ServerRequestKind::Sampling(_))
            )
        })
    };
    assert!(
        !sampling_shown(&mut live),
        "the elicitation, which came first"
    );
    snap(&mut live.cx, live.handle, "51-queued-requests");
    live.ui(|window, cx| window.click("req-decline", cx));
    live.wait("the first is answered", |state| state.pending.len() == 1);
    assert!(sampling_shown(&mut live), "the sampling request is next");
    live.ui(|window, cx| window.click("req-cancel", cx));
    assert_eq!(text(&finished(&mut live, "elicit").1), "declined");
    let refused = text(&finished(&mut live, "sample").1);
    assert!(refused.starts_with("sampling error"), "{refused}");
    live.ui(|window, _| assert!(window.try_find("request-dialog").is_none()));

    // Roots answered with none at all.
    live.call("roots", json!({}));
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.cx.update(|cx| {
        live.workspace
            .update(cx, coco_mcp::views::Workspace::decline_request);
    });
    let roots: Value = serde_json::from_str(&live.text()).unwrap();
    assert_eq!(roots["roots"], json!([]));

    // A URL elicitation is shown for what it is, and declining it opens
    // nothing.
    live.call(
        "elicit",
        json!({"question": "verify?", "url": "https://example.com/verify"}),
    );
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(matches!(
            state.current_request().map(|request| &request.request.kind),
            Some(mcp_core::ServerRequestKind::Elicitation {
                mode: mcp_core::ElicitationMode::Url { .. },
                ..
            })
        ));
    });
    snap(&mut live.cx, live.handle, "52-url-elicitation");
    live.ui(|window, cx| window.click("req-decline", cx));
    assert_eq!(live.text(), "declined");
}

/// Checks that a resource read and a prompt get are recorded and replayed.
pub(crate) fn replay_reads_and_prompts_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.select(Mode::Resources, "mock://text/hello");
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.read_resource("mock://text/hello".into(), "mock://text/hello".into(), cx);
        });
    });
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.select(Mode::Prompts, "greet");
    let mut args = Map::new();
    args.insert("name".into(), json!("Ada"));
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.get_prompt("greet".into(), args, cx));
    });
    assert_eq!(live.answered().0, ResponseStatus::Ok);

    live.show(Mode::History);
    live.wait("both are recorded", |state| {
        state.count(Mode::History) == Some(2)
    });
    for (name, recorded) in [("greet", 3), ("mock://text/hello", 4)] {
        let index = item_index(&mut live.cx, &live.state, name);
        live.ui(|window, cx| window.click(("item", index), cx));
        live.ui(|window, cx| window.click("replay", cx));
        live.wait(&format!("{name} is replayed"), move |state| {
            state.count(Mode::History) == Some(recorded)
        });
        assert_eq!(live.answered().0, ResponseStatus::Ok, "{name}");
    }
    let (_, raw) = live.answered();
    assert!(
        raw["contents"][0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Hello")),
        "{raw}"
    );
}

/// Returns a window on the `n`th HTTP server ([`crate::harness::http_addr`]).
///
/// The server wants `expected` as its bearer token, and `held` is saved as the
/// token to send.
fn bearer_live(n: u16, expected: &str, held: &str) -> (mcp_mockserver::http::HttpServer, Live) {
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let auth = mcp_mockserver::http::HttpAuth::Bearer(expected.into());
    let server = futures::executor::block_on(bridge.run(async move {
        let addr = crate::harness::http_addr(n);
        mcp_mockserver::http::serve_http_at(mcp_mockserver::Schema::V1, auth, &addr).await
    }))
    .unwrap()
    .unwrap();
    let mut model = AppState::new(Some(bridge), None);
    model.add_demo_server(
        "remote",
        mcp_core::ServerSpec::Http {
            url: server.url.clone(),
            headers: BTreeMap::default(),
            auth: mcp_core::AuthRef::Bearer {
                keyring_id: "remote-token".into(),
            },
        },
        Status::Off,
    );
    model.secrets.set("remote-token", held).unwrap();
    let live = crate::protocol::open(model, mcp_store::Store::open_in_memory().unwrap());
    (server, live)
}

/// Returns the failure text of the selected server.
fn failure(live: &mut Live) -> String {
    live.cx
        .update(|cx| match &live.state.read(cx).servers[0].status {
            Status::Error(text) => text.clone(),
            other => panic!("not failed: {other:?}"),
        })
}

/// Checks that a bearer token the server refuses is named as the problem.
///
/// A sentence says so, under the fields of the settings the pane shows.
pub(crate) fn refused_token_flow() {
    let (_server, mut live) = bearer_live(2, "s3cret", "expired");
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("the token is refused", |state| {
        matches!(state.servers[0].status, Status::Error(_))
    });
    let text = failure(&mut live);
    assert_eq!(
        text,
        "The server refused the token. Update it in the server settings."
    );
    live.ui(|window, _| {
        assert!(window.try_find("token").is_some(), "the token to update");
        assert!(window.try_find("connect-error").is_some(), "the failure");
        assert!(window.try_find("authorize").is_none());
    });
    snap(&mut live.cx, live.handle, "68-token-refused");
    // The list opens nothing for a server that is not connected: Enter
    // there moves the keyboard into the settings, at the refused token.
    live.ui(|window, cx| window.press("enter", cx));
    live.ui(|window, _| {
        assert_eq!(
            window.find("token").focused(),
            Some(true),
            "the token to update"
        );
    });
}

/// Checks that a token the server stops accepting fails the next call.
///
/// It does so mid-session in the same words, so the pane points at the setting
/// rather than at the transport.
pub(crate) fn expired_token_flow() {
    let (server, mut live) = bearer_live(3, "s3cret", "s3cret");
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("connected", |state| {
        state.servers[0].status == Status::Connected
    });
    server.revoke_tokens();
    live.call("add", json!({"a": 1, "b": 2}));
    match live.answered().0 {
        ResponseStatus::Failed(text) => assert_eq!(
            text,
            "The server refused the token. Update it in the server settings."
        ),
        other => panic!("{other:?}"),
    }
    snap(&mut live.cx, live.handle, "68-token-expired");
}

/// Checks that a server that cannot be reached is named by its address.
///
/// It is named in a sentence, with the transport's reason after it and none of
/// its type paths.
pub(crate) fn unreachable_server_flow() {
    let mut model = AppState::new(Some(coco_mcp::bridge::Bridge::new().unwrap()), None);
    model.add_demo_server(
        "nowhere",
        mcp_core::ServerSpec::Http {
            url: "http://127.0.0.1:9/mcp".into(),
            headers: BTreeMap::default(),
            auth: mcp_core::AuthRef::None,
        },
        Status::Off,
    );
    let mut live = crate::protocol::open(model, mcp_store::Store::open_in_memory().unwrap());
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("the connect fails", |state| {
        matches!(state.servers[0].status, Status::Error(_))
    });
    let text = failure(&mut live);
    assert!(
        text.starts_with("Could not reach the server at http://127.0.0.1:9/mcp: "),
        "{text}"
    );
    assert!(!text.contains('['), "no type paths: {text}");
    // The cause, not the layers that only say where it happened.
    assert_eq!(
        text,
        "Could not reach the server at http://127.0.0.1:9/mcp: connection refused."
    );
    snap(&mut live.cx, live.handle, "68-unreachable");

    // Connecting again from outside the form (as ⌘R or the plug do) keeps
    // the pane's form, and what was typed in it, through the connect.
    live.ui(|window, cx| {
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("still typing", cx);
    });
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.ui(|window, _| {
        assert_eq!(
            window.find("name").value(),
            Some("still typing"),
            "kept while connecting"
        );
    });
    live.wait("the connect fails again", |state| {
        matches!(state.servers[0].status, Status::Error(_))
    });
    live.ui(|window, _| {
        assert_eq!(
            window.find("name").value(),
            Some("still typing"),
            "kept after it failed"
        );
    });

    // The status bar leaves out a reason written under the fields. It gives the
    // reason whenever it is not on screen: the form shows its own error, or the
    // zoomed log covers the pane.
    let reason = "connection refused";
    let status = |live: &mut Live| {
        let mut text = String::new();
        live.ui(|window, _| {
            window
                .find("status-text")
                .label()
                .unwrap_or_default()
                .clone_into(&mut text);
        });
        text
    };
    assert!(
        !status(&mut live).contains(reason),
        "said once, under the fields"
    );
    live.ui(|window, cx| {
        window.click("url", cx);
        window.press("cmd-a", cx);
        window.press("backspace", cx);
        window.click("connect", cx);
    });
    live.ui(|window, _| {
        assert!(
            window.try_find("connect-error").is_none(),
            "the form's own error"
        );
    });
    assert!(status(&mut live).contains(reason), "{}", status(&mut live));
    live.ui(|window, cx| {
        window.click("url", cx);
        window.input("http://127.0.0.1:9/mcp", cx);
        window.click("connect", cx);
    });
    live.wait("the connect fails once more", |state| {
        matches!(state.servers[0].status, Status::Error(_))
    });
    assert!(!status(&mut live).contains(reason));
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.log_view.is_open = true;
            state.log_view.is_zoomed = true;
            cx.notify();
        });
    });
    assert!(
        status(&mut live).contains(reason),
        "the zoomed log covers the pane"
    );
}

/// Checks that a server saved from the form connects with the form kept open.
///
/// A command that cannot start leaves the form there with the failure under its
/// fields. Once the command is fixed and connects, the form closes.
pub(crate) fn form_stays_until_connected_flow() {
    let store = mcp_store::Store::open_in_memory().unwrap();
    let model = AppState::new(
        Some(coco_mcp::bridge::Bridge::new().unwrap()),
        Some(store.clone()),
    );
    let mut live = crate::protocol::open(model, store);
    live.ui(|window, cx| {
        window.click("add-server", cx);
        window.render_frame(cx);
        window.click("name", cx);
        window.input("local", cx);
        window.click("command", cx);
        window.input("nope-not-a-server", cx);
        window.click("connect", cx);
    });
    live.wait("the connect fails", |state| {
        matches!(
            state.servers.first().map(|server| &server.status),
            Some(Status::Error(_))
        )
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert_eq!(state.form.screen, Screen::AddServer, "the form stays");
        assert_eq!(state.form.editing, Some(0), "on the saved server");
    });
    live.ui(|window, _| {
        assert!(
            window.try_find("connect-error").is_some(),
            "the failure is under the fields"
        );
        assert!(window.try_find("connect").is_some(), "ready to try again");
    });
    snap(&mut live.cx, live.handle, "69-form-connect-failed");

    let mock = crate::harness::mock_binary().display().to_string();
    live.ui(|window, cx| {
        window.click("command", cx);
        window.press("cmd-a", cx);
        window.input(&mock, cx);
        window.click("connect", cx);
    });
    live.wait("the fixed command connects", |state| {
        state.servers[0].status == Status::Connected
    });
    live.wait("the form closes", |state| {
        state.form.screen == Screen::Detail && state.form.editing.is_none()
    });
    assert_eq!(
        live.store.list_servers().unwrap().len(),
        1,
        "saved in place, not added again"
    );
}
