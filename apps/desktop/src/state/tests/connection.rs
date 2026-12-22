//! What a connection's status, refusals and settings pane say.

use super::*;
use crate::state::{Mode, SETTINGS_SECTION, incoming};

#[test]
fn status_text_matches_the_design_format() {
    let state = demo();
    assert_eq!(
        state.status_text(false),
        "weather · Connected · Last call 142 ms"
    );
    assert_eq!(AppState::new(None, None).status_text(false), "No server");
    // A failure shown under the settings is not repeated; otherwise the
    // line gives the reason.
    let mut state = demo();
    state.servers[0].status = Status::Error("The server ended the session.".into());
    assert_eq!(state.status_text(true), "weather · Error");
    assert_eq!(
        state.status_text(false),
        "weather · Error · The server ended the session."
    );
}

#[test]
fn a_connect_failure_is_explained_by_its_result_not_its_state_change() {
    let mut state = demo();
    let id = state.servers[0].record.id.clone();
    let sink = EventSink::new(8);
    let failed = |sink: &EventSink| {
        vec![incoming(sink.emit(EventKind::StateChange {
            state: ConnectionState::Failed,
            detail: Some("Send message error Transport [a::B<c::D>] error: refused".into()),
        }))]
    };
    // Connecting, the result says why; the event that races it only logs.
    state.servers[0].status = Status::Connecting;
    state.apply_events(&id, 0, failed(&sink));
    assert_eq!(state.servers[0].status, Status::Connecting);
    assert_eq!(state.servers[0].log.rows().last().unwrap().method, "failed");
    // A session that was up fails here, in the pane's words.
    state.servers[0].status = Status::Connected;
    state.apply_events(&id, 0, failed(&sink));
    assert_eq!(state.servers[0].status, Status::Error("Refused.".into()));
}

#[test]
fn new_settings_forget_the_old_servers_challenge() {
    let mut state = demo();
    state.servers[0].auth_challenge = Some("Bearer resource_metadata=\"a\"".into());
    let same = state.servers[0].record.clone();
    state.apply_edit(SavedServer {
        record: same.clone(),
        lost: Vec::new(),
    });
    assert!(state.servers[0].auth_challenge.is_some(), "the same server");
    let mut moved = same;
    moved.spec = ServerSpec::Http {
        url: "http://127.0.0.1:9/elsewhere".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::None,
    };
    state.apply_edit(SavedServer {
        record: moved,
        lost: Vec::new(),
    });
    assert_eq!(state.servers[0].auth_challenge, None, "another server");
}

#[test]
fn a_refusal_is_forgotten_by_the_next_failure_of_another_kind() {
    let mut state = demo();
    let entry = &mut state.servers[0];
    entry.connect_failed(&mcp_core::Error::AuthRequired {
        challenge: Some("Bearer realm=\"x\"".into()),
    });
    assert!(entry.unauthorized);
    entry.connect_failed(&mcp_core::Error::Credentials(
        "authorization timed out".into(),
    ));
    assert!(
        entry.unauthorized,
        "a sign-in that did not complete still wants one"
    );
    entry.connect_failed(&mcp_core::Error::Transport("connection refused".into()));
    assert!(!entry.unauthorized, "not a refusal");
    assert!(matches!(entry.status, Status::Error(_)));
    assert_eq!(
        entry.auth_challenge.as_deref(),
        Some("Bearer realm=\"x\""),
        "the next authorization still starts from the challenge"
    );
    entry.connect_failed(&mcp_core::Error::AuthRequired { challenge: None });
    entry.connect_stopped();
    assert!(!entry.unauthorized, "a connect that stopped is no refusal");
}

#[test]
fn the_settings_pane_is_the_selected_server_off_or_failed_outside_history() {
    let mut state = demo();
    assert_eq!(state.settings_pane(), None, "connected");
    assert!(state.list_opens());
    state.servers[0].status = Status::Connecting;
    assert_eq!(state.settings_pane(), None, "connecting");
    assert!(!state.list_opens(), "nothing to open yet");
    for status in [Status::Off, Status::Error("gone".into())] {
        state.servers[0].status = status;
        assert_eq!(state.settings_pane(), Some(0));
        assert!(!state.list_opens());
    }
    state.listing.mode = Mode::History;
    assert_eq!(state.settings_pane(), None, "History stays readable");
    assert!(state.list_opens());
}

#[test]
fn the_server_view_always_offers_its_settings() {
    let mut state = AppState::new(None, None);
    state.listing.mode = Mode::Server;
    assert!(state.items().is_empty(), "no server, no sections");
    state.add_demo_server("weather", stdio("weather"), Status::Off);
    let names = |state: &AppState| {
        state
            .items()
            .iter()
            .map(|item| item.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&state), [SETTINGS_SECTION], "never connected");
    let snapshot: Snapshot = serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "weather", "version": "1"},
        "capabilities": {},
        "takenAt": "2026-09-15T12:00:00Z"
    }))
    .unwrap();
    state.servers[0].set_snapshot(Some(snapshot));
    let names = names(&state);
    assert_eq!(names.first().map(String::as_str), Some("server"));
    assert_eq!(names.last().map(String::as_str), Some(SETTINGS_SECTION));
}

#[test]
fn a_connect_authorizes_from_the_challenge_the_server_sent() {
    let mut state = AppState::new(None, None);
    let spec = ServerSpec::Http {
        url: "https://remote.test/mcp".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::OAuth {
            keyring_id: "remote".into(),
        },
    };
    let index = state.add_demo_server("remote", spec, Status::Off);
    assert_eq!(state.oauth_options(index).challenge, None);
    let challenge = r#"Bearer resource_metadata="https://remote.test/meta""#;
    state.servers[index].auth_challenge = Some(challenge.into());
    assert_eq!(
        state.oauth_options(index).challenge.as_deref(),
        Some(challenge)
    );
}
