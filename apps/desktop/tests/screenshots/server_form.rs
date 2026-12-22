//! The form that adds and edits a server.

use std::collections::BTreeMap;
use std::path::PathBuf;

use coco_mcp::persistence::Persistence;
use coco_mcp::state::{AppState, Screen, Status};
use coco_mcp::views::Workspace;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, px, size};
use mcp_core::ServerSpec;

use crate::calls::{drive_calls, server_requests_flow};
use crate::harness::{context, mock_binary, out_dir, snap};
use crate::lists::{history_flow, palette_flow};

/// Drive the real UI: `+`, type a name and command, Connect, then watch
/// the session reach `Connected` against the mock server binary (built by
/// `just test`).
pub(crate) fn add_server_flow() {
    let mock = mock_binary();
    let mut cx = context();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    // An in-memory database so calls are recorded for the history flow.
    let store = mcp_store::Store::open_in_memory().unwrap();
    let state = cx.update(|cx| cx.new(|_| AppState::new(Some(bridge), Some(store))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("add-server", cx);
        window.render_frame(cx);
        window.click("name", cx);
        window.input("mock", cx);
        window.click("command", cx);
        window.input(&format!("{} --schema v1", mock.display()), cx);
        window.render_frame(cx);
    })
    .unwrap();
    let image = cx
        .capture_screenshot(handle.into())
        .expect("Metal rendering");
    image
        .save(out_dir().join("04-add-server-typed.png"))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // The row is saved off the UI thread; the server appears once it is.
    for _ in 0..100 {
        if cx.update(|cx| !state.read(cx).servers.is_empty()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(("server", 0usize)).is_some(),
            "server row appears"
        );
    })
    .unwrap();
    let mut connected = false;
    for _ in 0..100 {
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
    }
    let image = cx
        .capture_screenshot(handle.into())
        .expect("Metal rendering");
    image.save(out_dir().join("06-connected-live.png")).unwrap();
    assert!(connected, "mock server should connect through the bridge");
    drive_calls(&mut cx, handle, &state);
    server_requests_flow(&mut cx, handle, &state);
    history_flow(&mut cx, handle, &state);
    palette_flow(&mut cx, handle, &state);
    // Every call was recorded and both theme choices were written.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
    }
    assert_eq!(
        cx.update(|cx| state.read(cx).persistence.clone()),
        Persistence::Saved
    );
}

/// An edit the database refuses (a name already taken) keeps the form
/// open with the reason and leaves the server's bearer token as it was,
/// although a new one was typed. The row is written off the UI thread, as
/// in the app, so the form hears of the refusal after the click; with the
/// name fixed, the same form saves, and headers it did not touch (one a
/// `Name: value` line cannot hold) are saved as stored.
pub(crate) fn refused_edit_keeps_its_token_flow() {
    use mcp_auth::SecretStore as _;
    let store = mcp_store::Store::open_in_memory().unwrap();
    let policy = mcp_core::ServerRequestPolicy::default();
    let weather = ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    store.add_server("weather", &weather, &policy).unwrap();
    let remote = ServerSpec::Http {
        url: "https://remote.test/mcp".into(),
        headers: [("X-Note".to_owned(), " first\nSecond: line".to_owned())].into(),
        auth: mcp_core::AuthRef::Bearer {
            keyring_id: "remote-token".into(),
        },
    };
    let record = store.add_server("remote", &remote, &policy).unwrap();
    let secrets = std::sync::Arc::new(mcp_auth::MemoryStore::new());
    secrets.set("remote-token", "old").unwrap();
    let bridge = coco_mcp::bridge::Bridge::new().unwrap();
    let mut model = AppState::new(Some(bridge), Some(store.clone()));
    model.secrets = secrets.clone();
    let remote_ix = model
        .servers
        .iter()
        .position(|s| s.record.id == record.id)
        .unwrap();
    model.selected_server = Some(remote_ix);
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
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
        window.render_frame(cx);
    })
    .unwrap();
    // The stored token is read off the UI thread and filled in once it is.
    let mut prefilled = None;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
        prefilled = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.find("token").value().map(str::to_owned)
            })
            .unwrap();
        if prefilled.as_deref().is_some_and(|token| !token.is_empty()) {
            break;
        }
    }
    assert_eq!(prefilled.as_deref(), Some("old"), "the stored token");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("weather", cx);
        window.click("token", cx);
        window.press("cmd-a", cx);
        window.input("new", cx);
        window.click("connect", cx);
        window.render_frame(cx);
        assert!(
            window.try_find("form-error").is_none(),
            "the database has not answered yet"
        );
    })
    .unwrap();
    let mut refused = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
        refused = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.try_find("form-error").is_some()
            })
            .unwrap();
        if refused {
            break;
        }
    }
    assert!(refused, "the form says why");
    cx.update(|cx| {
        let s = state.read(cx);
        assert_eq!(s.form.screen, Screen::AddServer, "the form stays open");
        assert_eq!(s.servers[remote_ix].record.name, "remote");
        assert_eq!(s.persistence, Persistence::Saved);
    });
    assert_eq!(
        secrets.get("remote-token").unwrap().as_deref(),
        Some("old"),
        "the server keeps the token it had"
    );
    assert_eq!(secrets.len(), 1);
    let stored = store.get_server(&record.id).unwrap().unwrap();
    assert_eq!(stored.name, "remote");

    // The refusal left the form free to save again.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("name", cx);
        window.press("cmd-a", cx);
        window.input("remote-api", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // Saved, the server is connected with the form kept open; its host
    // cannot be reached, so the form stays with the failure under the
    // fields rather than closing.
    for _ in 0..400 {
        if cx.update(|cx| matches!(state.read(cx).servers[remote_ix].status, Status::Error(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let s = state.read(cx);
        assert!(matches!(s.servers[remote_ix].status, Status::Error(_)));
        assert_eq!(
            s.form.screen,
            Screen::AddServer,
            "the form stays until connected"
        );
        assert_eq!(s.form.editing, Some(remote_ix));
        assert_eq!(s.servers[remote_ix].record.name, "remote-api");
        assert_eq!(s.persistence, Persistence::Saved);
        assert!(
            window.try_find("connect-error").is_some(),
            "the failure is under the fields"
        );
    })
    .unwrap();
    let stored = store.get_server(&record.id).unwrap().unwrap();
    assert_eq!(stored.name, "remote-api");
    assert_eq!(stored.spec, remote, "only the name changed");
    assert_eq!(
        secrets.get("remote-token").unwrap().as_deref(),
        Some("new"),
        "the typed token is stored once the row is"
    );
    assert_eq!(secrets.len(), 1);
}

/// An imported stdio server saved through the edit form without a
/// change keeps its arguments (one with a space, one with line breaks a
/// single-line input cannot show), its working directory and its
/// environment (a certificate whose lines a `KEY=value` line cannot hold,
/// one of them ending in base64 padding, and a value with surrounding
/// spaces). Retyped with shell quoting, each quoted argument stays whole
/// and the untouched environment stays as stored; a line a shell could
/// not split is refused.
/// The settings pane names its server by id. A save keeps the keyring
/// entry the server has now, even one an earlier save from the same
/// form made; and after a delete, the server that takes the deleted
/// one's place in the list gets its own settings, not the deleted one's.
pub(crate) fn pane_form_follows_its_server_flow() {
    use coco_mcp::state::Mode;
    use mcp_core::AuthRef;
    let store = mcp_store::Store::open_in_memory().unwrap();
    let http = |url: &str, auth| ServerSpec::Http {
        url: url.into(),
        headers: BTreeMap::default(),
        auth,
    };
    let policy = mcp_core::ServerRequestPolicy::default();
    let alpha = store
        .add_server(
            "alpha",
            &http("http://127.0.0.1:9/a", AuthRef::None),
            &policy,
        )
        .unwrap();
    let beta_spec = http("http://127.0.0.1:9/b", AuthRef::None);
    let beta = store.add_server("beta", &beta_spec, &policy).unwrap();
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(None, Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| s.select_server(0, cx));
        window.render_frame(cx);
        assert_eq!(window.find("name").value(), Some("alpha"));
    })
    .unwrap();

    // Never connected, the Server view lists only its own Settings row:
    // no "last connection" note, and the row goes to the settings.
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| s.set_mode(Mode::Server, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("list-stale").is_none(),
            "nothing was declared"
        );
        window.click(("item", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("name").focused(), Some(true), "the settings");
        assert_eq!(state.read(cx).form.screen, Screen::Detail);
        state.update(cx, |s, cx| s.set_mode(Mode::Tools, cx));
    })
    .unwrap();

    // An earlier save from this form gave the server an OAuth entry
    // (and the login stored there); the pane's form is still the same.
    let oauth = AuthRef::OAuth {
        keyring_id: "alpha-login".into(),
    };
    let mut saved = alpha.clone();
    saved.spec = http("http://127.0.0.1:9/a", oauth.clone());
    store.update_server(&saved).unwrap();
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.servers[0].record = saved.clone();
            cx.notify();
        });
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("auth-oauth", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    match store.get_server(&alpha.id).unwrap().unwrap().spec {
        ServerSpec::Http { auth, .. } => {
            assert_eq!(auth, oauth, "the entry holding the login is kept");
        }
        other => panic!("expected an HTTP spec, got {other:?}"),
    }

    // Delete alpha: beta moves into its place in the list and is shown
    // as its own settings, which Connect saves unchanged.
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| s.select_server(0, cx));
        window.render_frame(cx);
        window.click("delete-server", cx);
        window.render_frame(cx);
        window.click("confirm-accept", cx);
        window.render_frame(cx);
    })
    .unwrap();
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        if cx.update(|cx| state.read(cx).servers.len() == 1) {
            break;
        }
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(state.read(cx).selected_server, Some(0));
        assert_eq!(
            window.find("name").value(),
            Some("beta"),
            "the pane shows the server now selected"
        );
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let kept = store.get_server(&beta.id).unwrap().unwrap();
    assert_eq!(kept.name, "beta", "beta was not overwritten");
    assert_eq!(kept.spec, beta_spec);
    assert!(store.get_server(&alpha.id).unwrap().is_none());
}

pub(crate) fn edit_form_round_trip_flow() {
    let store = mcp_store::Store::open_in_memory().unwrap();
    let stored_env: BTreeMap<String, String> = [
        ("LOG", "debug"),
        (
            "CERT",
            "-----BEGIN CERTIFICATE-----\nMIIBAB==\n-----END CERTIFICATE-----",
        ),
        ("PADDED", "  spaced  "),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .into();
    let spec = ServerSpec::Stdio {
        command: "srv".into(),
        args: ["--verbose", "server name", "it's", "{\n  \"a\": 1\n}"]
            .map(String::from)
            .to_vec(),
        env: stored_env.clone(),
        cwd: Some("/tmp/work dir".into()),
    };
    let record = store
        .add_server("files", &spec, &mcp_core::ServerRequestPolicy::default())
        .unwrap();
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(None, Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
        window.render_frame(cx);
        assert!(
            window.try_find("cwd").is_some(),
            "the working directory has a field"
        );
    })
    .unwrap();
    snap(&mut cx, handle, "35-edit-server-cwd");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        cx.update(|cx| state.read(cx).form.editing.is_none()),
        "saved"
    );
    assert_eq!(
        store.get_server(&record.id).unwrap().unwrap().spec,
        spec,
        "an untouched save changes nothing"
    );

    cx.update_window(handle.into(), |_, window, cx| {
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
        window.render_frame(cx);
        window.click("command", cx);
        window.press("cmd-a", cx);
        window.input(r#"srv --verbose "other name" 'it'\''s'"#, cx);
        window.click("cwd", cx);
        window.press("cmd-a", cx);
        window.input("/srv/other dir", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    match store.get_server(&record.id).unwrap().unwrap().spec {
        ServerSpec::Stdio {
            command,
            args,
            env,
            cwd,
        } => {
            assert_eq!(command, "srv");
            assert_eq!(args, ["--verbose", "other name", "it's"]);
            assert_eq!(env, stored_env, "the untouched environment stays as stored");
            assert_eq!(cwd, Some(PathBuf::from("/srv/other dir")));
        }
        other => panic!("expected a stdio spec, got {other:?}"),
    }

    cx.update_window(handle.into(), |_, window, cx| {
        window.click("add-server", cx);
        window.render_frame(cx);
        window.click("name", cx);
        window.input("broken", cx);
        window.click("command", cx);
        window.input(r#"srv "unclosed"#, cx);
        window.click("connect", cx);
        window.render_frame(cx);
        assert!(window.try_find("form-error").is_some(), "the form says why");
    })
    .unwrap();
    cx.update(|cx| {
        let s = state.read(cx);
        assert_eq!(s.servers.len(), 1, "nothing was added");
        assert_eq!(s.form.screen, Screen::AddServer, "the form stays open");
    });
    assert_eq!(store.list_servers().unwrap().len(), 1);
}

/// The form belongs to the server it was opened for. `+` while a server
/// is being edited opens an empty form that adds one; switching from
/// adding to editing prefills the form, working directory included.
pub(crate) fn form_follows_its_target_flow() {
    let store = mcp_store::Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: "srv".into(),
        args: vec!["--verbose".into(), "server name".into()],
        env: BTreeMap::default(),
        cwd: Some("/tmp/work dir".into()),
    };
    let record = store
        .add_server("files", &spec, &mcp_core::ServerRequestPolicy::default())
        .unwrap();
    let mut cx = context();
    let state = cx.update(|cx| cx.new(|_| AppState::new(None, Some(store.clone()))));
    let state_for_window = state.clone();
    let handle = cx
        .open_window(size(px(1200.), px(760.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state_for_window, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx))
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("server", 0usize), cx);
        window.render_frame(cx);
        // Off, the pane is its settings already; open the edit screen itself.
        state.update(cx, AppState::show_edit_selected);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("cwd").value(), Some("/tmp/work dir"));
        window.click("add-server", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(state.read(cx).form.editing, None);
        assert!(
            window.find("cwd").value().unwrap_or_default().is_empty(),
            "the form no longer shows the edited server"
        );
        window.click("name", cx);
        window.input("other", cx);
        window.click("command", cx);
        window.input("srv other", cx);
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    for _ in 0..100 {
        if cx.update(|cx| state.read(cx).servers.len() == 2) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    assert_eq!(
        store.list_servers().unwrap().len(),
        2,
        "Save added a server"
    );
    assert_eq!(
        store.get_server(&record.id).unwrap().unwrap().spec,
        spec,
        "the server that was being edited is unchanged"
    );

    // The pencil is hidden while the form is open, so the switch from
    // adding to editing comes from the model.
    let files = cx.update(|cx| {
        let s = state.read(cx);
        s.servers.iter().position(|e| e.record.id == record.id)
    });
    let files = files.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("server", files), cx);
        window.render_frame(cx);
        window.click("add-server", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("edit-server").is_none());
        assert!(window.find("cwd").value().unwrap_or_default().is_empty());
    })
    .unwrap();
    cx.update(|cx| state.update(cx, AppState::show_edit_selected));
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("cwd").value(),
            Some("/tmp/work dir"),
            "the form is prefilled"
        );
        window.click("connect", cx);
        window.render_frame(cx);
    })
    .unwrap();
    // The form closes once the saved server connects, not on the save.
    for _ in 0..400 {
        if cx.update(|cx| state.read(cx).form.editing.is_none()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let s = state.read(cx);
        assert_eq!(s.form.editing, None, "saved in place");
        assert_eq!(s.form.screen, Screen::Detail);
        assert_eq!(s.servers.len(), 2);
    });
    assert_eq!(store.list_servers().unwrap().len(), 2);
    assert_eq!(store.get_server(&record.id).unwrap().unwrap().spec, spec);
}
