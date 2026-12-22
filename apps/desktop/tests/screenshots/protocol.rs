//! Headless flows for the protocol a live session carries beyond calls.
//!
//! - Cancelling, progress and output schemas.
//! - Lists that change, subscriptions and the server's log level.
//! - Completions, and a server that stops answering.
//! - The Server view and roots.
//! - Requests a server withdraws.
//!
//! Each drives the real UI against the mock server binary.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use coco_mcp::calls::ResponseStatus;
use coco_mcp::state::{AppState, Mode, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, HeadlessAppContext, SharedString, WindowHandle, px, size};
use mcp_core::ServerSpec;
use serde_json::{Value, json};

use crate::harness::{click_item, context, item_index, mock_binary, snap, wait_for_request};

/// A window on the mock server, started with `args` and connected.
///
/// Fields drop in order, and the context checks for leaked entities when it
/// drops, so it comes after every handle it owns.
pub(crate) struct Live {
    pub(crate) handle: WindowHandle<Root>,
    pub(crate) state: Entity<AppState>,
    pub(crate) workspace: Entity<Workspace>,
    pub(crate) store: mcp_store::Store,
    pub(crate) cx: HeadlessAppContext,
}

pub(crate) fn live(args: &[&str], keepalive: Option<Duration>) -> Live {
    live_in(mcp_core::ProtocolMode::Legacy, args, keepalive)
}

/// Starts as [`live`] does, with the server saved to connect in `protocol`.
pub(crate) fn live_in(
    protocol: mcp_core::ProtocolMode,
    args: &[&str],
    keepalive: Option<Duration>,
) -> Live {
    let mock = mock_binary();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let store = mcp_store::Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: mock.display().to_string(),
        args: args.iter().map(|word| (*word).to_owned()).collect(),
        env: BTreeMap::default(),
        cwd: None,
    };
    store
        .add_server_with(
            "mock",
            &spec,
            &mcp_core::ServerRequestPolicy::default(),
            protocol,
        )
        .unwrap();
    let mut model = AppState::new(Some(bridge), Some(store.clone()));
    model.connecting.keepalive = keepalive;
    let mut live = open(model, store);
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("the mock server connects", |state| {
        state.servers[0].status == Status::Connected
    });
    live
}

/// Returns a window on `model`, which `store` backs if anything does.
pub(crate) fn open(model: AppState, store: mcp_store::Store) -> Live {
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| model));
    let for_window = state.clone();
    let mut workspace = None;
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let view = cx.new(|cx| Workspace::new(for_window, window, cx));
            workspace = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    Live {
        cx,
        handle,
        state,
        workspace: workspace.unwrap(),
        store,
    }
}

impl Live {
    /// Pumps frames until `done` holds for the model.
    pub(crate) fn wait(&mut self, what: &str, done: impl Fn(&AppState) -> bool) {
        let state = self.state.clone();
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(25));
            self.cx.run_until_parked();
            let ok = self
                .cx
                .update_window(self.handle.into(), |_, window, cx| {
                    window.render_frame(cx);
                    done(state.read(cx))
                })
                .unwrap();
            if ok {
                return;
            }
        }
        panic!("timed out waiting until {what}");
    }

    /// Runs tasks until `done` holds for the model, and draws no frame.
    pub(crate) fn wait_unseen(&mut self, what: &str, done: impl Fn(&AppState) -> bool) {
        let state = self.state.clone();
        for _ in 0..400 {
            self.cx.run_until_parked();
            if self.cx.update(|cx| done(state.read(cx))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting until {what}");
    }

    /// Gives what is still on its way a quarter of a second to arrive.
    pub(crate) fn settle(&mut self) {
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(25));
            self.cx.run_until_parked();
        }
    }

    /// Pumps frames until `done` holds for what the window draws.
    pub(crate) fn until(
        &mut self,
        what: &str,
        done: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> bool,
    ) {
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(25));
            self.cx.run_until_parked();
            if self.ui(|window, cx| done(window, cx)) {
                return;
            }
        }
        panic!("timed out waiting until {what}");
    }

    /// Returns where the server with `id` is in the sidebar.
    pub(crate) fn index_of(&mut self, id: &str) -> usize {
        let state = self.state.clone();
        self.cx
            .update(|cx| state.read(cx).server_index(id))
            .unwrap()
    }

    /// Runs `action` against the window, with a frame drawn before and after.
    pub(crate) fn ui<R>(
        &mut self,
        action: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
    ) -> R {
        self.cx
            .update_window(self.handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let out = action(window, cx);
                window.render_frame(cx);
                out
            })
            .unwrap()
    }

    pub(crate) fn show(&mut self, mode: Mode) {
        let index = Mode::ALL.iter().position(|other| *other == mode).unwrap();
        self.ui(|window, cx| window.click(("mode", index), cx));
    }

    pub(crate) fn select(&mut self, mode: Mode, label: &str) {
        self.show(mode);
        let index = item_index(&mut self.cx, &self.state, label);
        self.ui(|window, cx| click_item(window, index, cx));
    }

    /// Selects tool `name` and calls it with `args`.
    ///
    /// The Call button does the same once the form is filled in.
    pub(crate) fn call(&mut self, name: &str, args: Value) {
        self.select(Mode::Tools, name);
        let name = name.to_owned();
        self.cx.update(|cx| {
            self.state
                .update(cx, |state, cx| state.call_tool(name, args, cx));
        });
    }

    /// Returns the selection's finished response.
    pub(crate) fn answered(&mut self) -> (ResponseStatus, Value) {
        self.wait("the response arrives", |state| {
            state
                .response()
                .is_some_and(|response| response.status != ResponseStatus::Pending)
        });
        self.cx.update(|cx| {
            let response = self.state.read(cx).response().unwrap();
            (response.status.clone(), response.raw.clone())
        })
    }

    pub(crate) fn text(&mut self) -> String {
        let (_, raw) = self.answered();
        raw["content"][0]["text"]
            .as_str()
            .or_else(|| raw["contents"][0]["text"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    pub(crate) fn logged(&mut self, method: &str) -> bool {
        self.cx.update(|cx| {
            self.state.read(cx).servers[0]
                .log
                .rows()
                .iter()
                .any(|row| row.method == method)
        })
    }
}

/// Drives a call that reports progress, shown with a running clock.
///
/// Cancel (the button, then ⌘.) stops it and tells the server.
pub(crate) fn cancel_and_progress_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("progress", json!({"steps": 200, "delay_ms": 40}));
    live.wait("progress is reported", |state| {
        state
            .response_waiting()
            .is_some_and(|waiting| waiting.progress.is_some())
    });
    live.ui(|window, _| {
        assert!(window.try_find("call-progress").is_some(), "progress shown");
        assert!(window.try_find("cancel-call").is_some(), "a way out");
    });
    snap(&mut live.cx, live.handle, "35-call-progress");
    live.ui(|window, cx| window.click("cancel-call", cx));
    assert_eq!(live.answered().0, ResponseStatus::Cancelled);
    live.wait("the cancellation is logged", |state| {
        state.servers[0]
            .log
            .rows()
            .iter()
            .any(|row| row.method == "notifications/cancelled")
    });

    // ⌘. does the same while the next call waits.
    live.call("sleep", json!({"millis": 5000}));
    live.wait("the call is sent", AppState::response_pending);
    live.ui(|window, cx| window.press("cmd-.", cx));
    assert_eq!(live.answered().0, ResponseStatus::Cancelled);
}

/// Checks that a result that breaks its tool's output schema is flagged.
///
/// The flag is above the result, and says where `structuredContent` breaks the
/// schema. A conforming result has none.
pub(crate) fn output_schema_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("add", json!({"a": 2, "b": 3}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.ui(|window, _| assert!(window.try_find("output-issues").is_none()));
    live.call("mistyped", json!({}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    let issues = live
        .cx
        .update(|cx| live.state.read(cx).response().unwrap().issues.clone());
    assert!(
        issues.iter().any(|issue| issue.starts_with("$.value")),
        "{issues:?}"
    );
    live.ui(|window, _| assert!(window.try_find("output-issues").is_some()));
    snap(&mut live.cx, live.handle, "36-output-schema");
}

/// Checks that a list a server says changed is read again in place.
///
/// The session stays, and the new item is marked until it is selected.
pub(crate) fn list_changed_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call("add_resource", json!({"name": "notes"}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.wait("the new resource is listed", |state| {
        state
            .snapshot()
            .is_some_and(|snap| snap.resource("mock://extra/notes").is_some())
    });
    live.show(Mode::Resources);
    let index = item_index(&mut live.cx, &live.state, "mock://extra/notes");
    live.ui(|window, _| {
        assert!(window.try_find(("changed", index)).is_some(), "marked");
    });
    snap(&mut live.cx, live.handle, "37-list-changed");
    live.ui(|window, cx| window.click(("item", index), cx));
    live.ui(|window, _| {
        assert!(window.try_find(("changed", index)).is_none(), "seen");
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert_eq!(state.servers[0].status, Status::Connected, "no reconnect");
    });
}

/// Checks that subscribing to a resource marks its row.
///
/// A change the server reports reads it again under the response already shown.
pub(crate) fn subscription_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.select(Mode::Resources, "mock://counter");
    live.ui(|window, cx| window.click("subscribe", cx));
    live.wait("the subscription is taken", |state| {
        state.servers[0].subscriptions.contains("mock://counter")
    });
    live.ui(|window, cx| window.click("call", cx));
    assert_eq!(live.text(), "0");
    live.call("bump", json!({}));
    assert_eq!(live.answered().0, ResponseStatus::Ok);
    live.select(Mode::Resources, "mock://counter");
    live.wait("the change is read again", |state| {
        state
            .response()
            .is_some_and(|response| response.raw["contents"][0]["text"] == "1")
    });
    live.ui(|window, _| {
        assert!(window.try_find("resource-updated").is_some());
    });
    snap(&mut live.cx, live.handle, "38-subscribed");
    live.ui(|window, cx| window.click("subscribe", cx));
    live.wait("the subscription ends", |state| {
        !state.servers[0].subscriptions.contains("mock://counter")
    });
}

/// Checks that the drawer sets the server's log level.
///
/// A server error it logs is shown, and filtered, as an error.
pub(crate) fn log_level_flow() {
    use coco_mcp::state::LogFilter;
    let mut live = live(&["--schema", "v1"], None);
    live.ui(|window, cx| window.click("toggle-log", cx));
    live.ui(|window, _| assert!(window.try_find("log-level").is_some()));
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.choose_log_level(Some("error"), cx));
    });
    live.wait("the level is set", |state| {
        state.servers[0].log_level.as_deref() == Some("error")
    });
    live.call("log", json!({"level": "info", "message": "quiet"}));
    assert_eq!(live.text(), "logged=false");
    live.call("log", json!({"level": "error", "message": "disk full"}));
    assert_eq!(live.text(), "logged=true");
    live.wait("the error is logged", |state| {
        state.servers[0]
            .log
            .rows()
            .iter()
            .any(|row| row.level.as_deref() == Some("error") && row.is_error)
    });
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.set_log_filter(LogFilter::Errors, cx));
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        let log = state.servers[0].log.rows();
        assert!(
            state
                .visible_log()
                .iter()
                .any(|&index| log[index].body.contains("disk full")),
            "the errors filter shows it"
        );
    });
    snap(&mut live.cx, live.handle, "39-log-level");
}

/// Drives completion of prompt arguments and template variables.
///
/// The server completes them as they are typed; a suggestion fills the input.
pub(crate) fn completion_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.select(Mode::Prompts, "greet");
    live.ui(|window, cx| {
        window.click("arg-name", cx);
        window.input("G", cx);
    });
    let workspace = live.workspace.clone();
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(25));
        live.cx.run_until_parked();
        let found = live.cx.update(|cx| {
            workspace
                .read(cx)
                .selection
                .completion
                .suggestions
                .get("name")
                .cloned()
        });
        if found.is_some() {
            break;
        }
    }
    live.cx.update(|cx| {
        let suggestions = workspace
            .read(cx)
            .selection
            .completion
            .suggestions
            .get("name")
            .cloned();
        assert_eq!(
            suggestions,
            Some(vec!["Grace".to_owned(), "Guido".to_owned()])
        );
    });
    snap(&mut live.cx, live.handle, "40-completions");
    live.ui(|window, cx| window.click(SharedString::from("suggest-name-1"), cx));
    live.ui(|window, _| {
        assert_eq!(window.find("arg-name").value(), Some("Guido"));
    });

    live.select(Mode::Resources, "mock://item/{id}");
    live.ui(|window, cx| {
        window.click("var-id", cx);
        window.input("4", cx);
    });
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(25));
        live.cx.run_until_parked();
        let found = live.cx.update(|cx| {
            workspace
                .read(cx)
                .selection
                .completion
                .suggestions
                .get("id")
                .cloned()
        });
        if found.is_some() {
            break;
        }
    }
    live.cx.update(|cx| {
        let suggestions = workspace
            .read(cx)
            .selection
            .completion
            .suggestions
            .get("id")
            .cloned();
        assert_eq!(suggestions, Some(vec!["42".to_owned()]));
    });
}

/// Checks that a server that stops answering is shown as failed.
///
/// Its transport stays open. The keepalive notices, so it does not go on
/// reading as connected.
pub(crate) fn keepalive_flow() {
    let mut live = live(
        &["--schema", "v1", "--ignore-pings"],
        Some(Duration::from_millis(200)),
    );
    live.wait(
        "the silent server is noticed",
        |state| matches!(&state.servers[0].status, Status::Error(error) if error.contains("stopped answering")),
    );
    live.ui(|window, _| {
        assert!(window.try_find("connect-error").is_some(), "the failure");
        assert!(window.try_find("connect").is_some(), "Connect offered");
    });
}

/// Drives the Server view.
///
/// It shows what the server said about itself and which lists came back. Roots
/// saved there are stored, announced to the server and offered when it asks.
pub(crate) fn server_view_flow() {
    let mut live = live(&["--schema", "v1", "--no-templates"], None);
    live.show(Mode::Server);
    live.ui(|window, _| {
        assert!(window.try_find("server-instructions").is_some());
        for index in 0..4usize {
            assert!(window.try_find(("list-status", index)).is_some());
        }
    });
    snap(&mut live.cx, live.handle, "41-server-view");
    live.select(Mode::Server, "Roots");
    live.ui(|window, cx| {
        window.click("server-roots", cx);
        window.input("file:///tmp/project", cx);
        window.click("save-roots", cx);
    });
    let id = live
        .cx
        .update(|cx| live.state.read(cx).servers[0].record.id.clone());
    live.wait("the server is told", |state| {
        state.servers[0]
            .log
            .rows()
            .iter()
            .any(|row| row.method == "notifications/roots/list_changed")
    });
    let stored: Option<Vec<mcp_core::Root>> =
        live.store.get_setting(&format!("roots.{id}")).unwrap();
    assert_eq!(
        stored.map(|roots| roots.into_iter().map(|root| root.uri).collect::<Vec<_>>()),
        Some(vec!["file:///tmp/project".to_owned()])
    );

    // When the server asks, the dialog offers the saved roots.
    live.call("roots", json!({}));
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.ui(|window, cx| window.click("req-accept", cx));
    assert!(live.text().contains("file:///tmp/project"));
    assert!(live.logged("roots/list"));
}

/// Checks that a request the server withdraws closes its dialog unanswered.
pub(crate) fn withdrawn_request_flow() {
    let mut live = live(&["--schema", "v1"], None);
    live.call(
        "elicit",
        json!({"question": "still there?", "timeout_ms": 400}),
    );
    wait_for_request(&mut live.cx, live.handle, &live.state);
    live.wait("the dialog closes on its own", |state| {
        state.current_request().is_none()
    });
    live.ui(|window, _| {
        assert!(window.try_find("request-dialog").is_none());
    });
    assert_eq!(live.text(), "withdrawn");
}

/// Drives a server that turns a connect away for want of authorization.
///
/// It is shown as its settings, where credentials are set. One with OAuth also
/// offers Authorize, which runs the browser flow again, stored credentials
/// dropped.
pub(crate) fn authorize_flow() {
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let server = futures::executor::block_on(bridge.run(async move {
        let addr = crate::harness::http_addr(1);
        mcp_mockserver::http::serve_http_at(
            mcp_mockserver::Schema::V1,
            mcp_mockserver::http::HttpAuth::OAuth { expires_in: 3600 },
            &addr,
        )
        .await
    }))
    .unwrap()
    .unwrap();
    let opened = Arc::new(AtomicU32::new(0));
    let counter = opened.clone();
    let mut model = AppState::new(Some(bridge), None);
    // Stands in for the browser: follows the authorization URL, which the
    // mock authorization server answers by redirecting to the app's listener.
    model.connecting.oauth_open = Some(Arc::new(move |url: String| {
        counter.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            let _ = reqwest::Client::new().get(url).send().await;
        });
    }));
    let http = |auth| ServerSpec::Http {
        url: server.url.clone(),
        headers: BTreeMap::default(),
        auth,
    };
    model.add_demo_server("plain", http(mcp_core::AuthRef::None), Status::Off);
    let oauth = mcp_core::AuthRef::OAuth {
        keyring_id: "remote-oauth".into(),
    };
    model.add_demo_server("oauth", http(oauth), Status::Off);
    let mut live = open(model, mcp_store::Store::open_in_memory().unwrap());
    plain_server_shows_its_settings(&mut live);
    authorize_waits_for_a_save(&mut live, &opened);
    authorize_signs_in_again(&mut live, &opened);
    server.revoke_tokens();
    revoked_login_ends_the_session(&mut live);
    abandoned_sign_in_can_be_retried(&mut live);
    server.shutdown();
}

/// Shows the settings of a server without OAuth, with nothing to log in to.
fn plain_server_shows_its_settings(live: &mut Live) {
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.connect(0, cx)));
    live.wait("the server turns the connect away", |state| {
        state.servers[0].unauthorized && matches!(state.servers[0].status, Status::Error(_))
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(
            state.servers[0].auth_challenge.is_some(),
            "its challenge is kept"
        );
    });
    live.ui(|window, _| {
        assert!(window.try_find("connect").is_some(), "the settings");
        assert!(window.try_find("connect-error").is_some(), "the failure");
        assert!(window.try_find("authorize").is_none(), "no OAuth to redo");
    });
    snap(&mut live.cx, live.handle, "42-authorize");
}

/// Offers Authorize to an OAuth server, which waits for an unsaved change.
fn authorize_waits_for_a_save(live: &mut Live, opened: &AtomicU32) {
    // An OAuth server that turned the login away: its settings, and
    // Authorize beside Connect, which runs the browser flow.
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.selected_server = Some(1);
            state.servers[1].connect_failed(&mcp_core::Error::AuthRequired { challenge: None });
            cx.notify();
        });
    });
    live.ui(|window, _| {
        assert!(window.try_find("connect-error").is_some(), "the failure");
        assert!(window.try_find("authorize").is_some(), "the login to redo");
    });
    snap(&mut live.cx, live.handle, "42-authorize-oauth");
    // With a change in the fields, Authorize waits for Connect to save it
    // rather than signing in with the saved settings and dropping it.
    live.ui(|window, cx| {
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("renamed", cx);
    });
    live.ui(|window, cx| window.click("authorize", cx));
    live.cx.run_until_parked();
    assert_eq!(
        opened.load(Ordering::Relaxed),
        0,
        "no sign-in over an unsaved change"
    );
    live.ui(|window, cx| {
        assert_eq!(
            window.find("name").value(),
            Some("renamed"),
            "the change stays"
        );
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("oauth", cx);
    });
    live.ui(|window, cx| window.click("authorize", cx));
}

/// Signs in again on request, with the stored credentials dropped.
fn authorize_signs_in_again(live: &mut Live, opened: &AtomicU32) {
    live.wait("the OAuth server connects", |state| {
        state.servers[1].status == Status::Connected
    });
    assert_eq!(opened.load(Ordering::Relaxed), 1, "one browser round trip");
    live.cx
        .update(|cx| live.state.update(cx, |state, cx| state.authorize(1, cx)));
    live.wait("it authorizes again and connects", |state| {
        state.servers[1].status == Status::Connected && state.servers[1].session.is_some()
    });
    for _ in 0..200 {
        if opened.load(Ordering::Relaxed) >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
        live.cx.run_until_parked();
    }
    assert_eq!(
        opened.load(Ordering::Relaxed),
        2,
        "the stored credentials were dropped and the flow ran again"
    );
}

/// Ends the session once the server no longer takes its login.
fn revoked_login_ends_the_session(live: &mut Live) {
    // Mid-session, a login the server no longer takes ends the session: the
    // server is shown as its settings, wanting a sign-in, with Authorize.
    live.cx.update(|cx| {
        live.state
            .update(cx, |state, cx| state.select_server(1, cx));
    });
    live.call("add", json!({"a": 1, "b": 2}));
    live.wait("the refusal ends the session", |state| {
        matches!(state.servers[1].status, Status::Error(_))
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(state.servers[1].unauthorized && state.servers[1].session.is_none());
    });
    live.ui(|window, _| {
        assert!(window.try_find("authorize").is_some(), "the way forward");
    });
}

/// Keeps Authorize after a sign-in that is never completed.
fn abandoned_sign_in_can_be_retried(live: &mut Live) {
    // A sign-in that is never completed (the browser tab closed) is not a
    // server that could not be reached: the server still wants signing in,
    // and Authorize stays.
    live.cx.update(|cx| {
        live.state.update(cx, |state, cx| {
            state.connecting.oauth_open = Some(Arc::new(|_: String| {}));
            state.connecting.oauth_timeout = Some(Duration::from_millis(300));
            state.authorize(1, cx);
        });
    });
    live.wait("the sign-in gives up", |state| {
        matches!(state.servers[1].status, Status::Error(_))
    });
    live.cx.update(|cx| {
        let state = live.state.read(cx);
        assert!(state.servers[1].unauthorized, "it still wants signing in");
        assert!(
            matches!(&state.servers[1].status, Status::Error(error) if error.starts_with("The sign-in did not complete: authorization timed out")),
            "{:?}",
            state.servers[1].status
        );
    });
    live.ui(|window, _| {
        assert!(window.try_find("authorize").is_some(), "Authorize stays");
    });
}
