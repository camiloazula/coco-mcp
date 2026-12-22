//! What the window says and keeps when the database or the keyring fails.

use std::collections::BTreeMap;

use coco_mcp::persistence::Persistence;
use coco_mcp::state::{AppState, Screen, Status};
use coco_mcp::views::Workspace;
use coco_mcp::views::copy::clipboard::copy_bearer_token;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, HeadlessAppContext, px, size};
use mcp_core::ServerSpec;

use crate::copying::import_small_config;
use crate::harness::{clipboard, context, item_index, mock_binary, snap, wait_for_response};

/// Drives the app over a database that could not be opened.
///
/// The status bar says so from the first frame. Nothing is added that could not
/// be kept, not even a token in the keyring.
pub(crate) fn persistence_unavailable_flow() {
    let mut cx = context();
    let secrets = std::sync::Arc::new(mcp_auth::MemoryStore::new());
    let mut model = AppState::without_database(
        None,
        "cannot open /nowhere/coco.db: permission denied".into(),
    );
    model.secrets = secrets.clone();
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
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("persistence").is_some(),
            "the status bar says nothing is saved"
        );
        window.click("add-server", cx);
        window.render_frame(cx);
        window.click("name", cx);
        window.input("mock", cx);
        window.click("command", cx);
        window.input("mcp-mockserver --schema v1", cx);
        window.click("connect", cx);
        window.render_frame(cx);
        assert!(window.try_find("form-error").is_some(), "the form says why");
    })
    .unwrap();
    cx.update(|cx| {
        let state = state.read(cx);
        assert!(state.servers.is_empty(), "nothing looks saved");
        assert_eq!(state.form.screen, Screen::AddServer, "the form stays open");
    });
    snap(&mut cx, handle, "32-persistence-unavailable");

    // A bearer token typed into the form, and one carried by an imported
    // file, stay out of the keyring when their server cannot be saved.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("transport-http", cx);
        window.render_frame(cx);
        window.click("url", cx);
        window.input("https://paid.test/mcp", cx);
        window.click("auth-bearer", cx);
        window.render_frame(cx);
        window.click("token", cx);
        window.input("s3cret", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| import_small_config(&workspace, cx));
    cx.update(|cx| {
        let state = state.read(cx);
        assert!(state.servers.is_empty(), "an import is refused too");
        assert!(matches!(state.persistence, Persistence::Unavailable(_)));
    });
    assert!(secrets.is_empty(), "no token was left in the keyring");
}

/// Drives the app over a database that is open but refuses a write.
///
/// The row of a connected server went missing, so neither its snapshot nor a
/// call to it can be stored. The status bar names the last write that failed.
pub(crate) fn failed_write_flow() {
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
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("persistence").is_none(),
            "nothing to report while writes succeed"
        );
    })
    .unwrap();

    // The row disappears behind the app's back.
    assert!(store.delete_server(&record.id).unwrap());
    cx.update(|cx| state.update(cx, |state, cx| state.connect(0, cx)));
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        let status = cx.update(|cx| state.read(cx).servers[0].status.clone());
        if status == Status::Connected {
            break;
        }
        if let Status::Error(error) = status {
            panic!("connect failed: {error}");
        }
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let state = state.read(cx);
        assert_eq!(state.servers[0].status, Status::Connected);
        match &state.persistence {
            Persistence::Failed(reason) => assert!(
                reason.starts_with("snapshot of `mock` was not stored"),
                "{reason}"
            ),
            other => panic!("expected a failed write, got {other:?}"),
        }
        assert!(
            window.try_find("persistence").is_some(),
            "the status bar shows the failure"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "33-persistence-failed");

    // The server still answers a call, but the call has no row to be
    // recorded against.
    let echo = item_index(&mut cx, &state, "echo");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("item", echo), cx);
        window.render_frame(cx);
        window.click("$.text", cx);
        window.input("unrecorded", cx);
        window.click("call", cx);
    })
    .unwrap();
    assert_eq!(
        wait_for_response(&mut cx, handle, &state),
        coco_mcp::calls::ResponseStatus::Ok
    );
    cx.update(|cx| {
        let state = state.read(cx);
        match &state.persistence {
            Persistence::Failed(reason) => assert!(
                reason.starts_with("call to `echo` was not recorded"),
                "{reason}"
            ),
            other => panic!("expected a failed write, got {other:?}"),
        }
        assert!(
            state.servers[0].history.calls().is_empty(),
            "nothing was recorded"
        );
    });
}

/// Checks that an edited server's stored bearer token is read off the UI
/// thread.
///
/// Until it arrives the form will not save an empty token. A token typed before
/// it arrives is kept, and Copy Bearer Token copies it once read.
pub(crate) fn stored_token_read_later_flow() {
    use mcp_auth::SecretStore as _;
    let store = mcp_store::Store::open_in_memory().unwrap();
    let remote = ServerSpec::Http {
        url: "https://remote.test/mcp".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::Bearer {
            keyring_id: "remote-token".into(),
        },
    };
    let policy = mcp_core::ServerRequestPolicy::default();
    store.add_server("remote", &remote, &policy).unwrap();
    let secrets = std::sync::Arc::new(mcp_auth::MemoryStore::new());
    secrets.set("remote-token", "old").unwrap();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let mut model = AppState::new(Some(bridge), Some(store));
    model.secrets = secrets.clone();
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
    let pump = |cx: &mut HeadlessAppContext| {
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            cx.run_until_parked();
        }
    };

    // Saved before the read lands: refused, and nothing is written.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
        window.render_frame(cx);
        assert!(
            window.find("token").value().unwrap_or_default().is_empty(),
            "not read on the UI thread"
        );
        window.click("connect", cx);
        window.render_frame(cx);
        assert!(window.try_find("form-error").is_some(), "the form says why");
    })
    .unwrap();
    pump(&mut cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("token").value(), Some("old"));
        assert!(
            window.try_find("form-error").is_none(),
            "the refusal goes once the token is read"
        );
        assert_eq!(
            state.read(cx).form.screen,
            Screen::AddServer,
            "still editing"
        );
    })
    .unwrap();
    assert_eq!(secrets.get("remote-token").unwrap().as_deref(), Some("old"));

    // A token typed before the read lands is not overwritten by it.
    cx.update(|cx| state.update(cx, AppState::cancel_add_server));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
        window.render_frame(cx);
        window.click("token", cx);
        window.input("typed", cx);
        window.render_frame(cx);
    })
    .unwrap();
    pump(&mut cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("token").value(), Some("typed"));
    })
    .unwrap();

    cx.update(|cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
        workspace.update(cx, |workspace, cx| copy_bearer_token(workspace, cx));
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("before"),
            "not read on the UI thread"
        );
    });
    pump(&mut cx);
    assert_eq!(clipboard(&mut cx).as_deref(), Some("old"));
}
