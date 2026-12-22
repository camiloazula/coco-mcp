//! How a session notices that its server stopped answering.

use std::time::Duration;

use mcp_core::{EventKind, Session, SessionOptions};
use mcp_mockserver::{Faults, MockServer, Schema};
use serde_json::json;

use crate::harness::{collect_until, connect, spec};

#[tokio::test]
async fn keepalive_fails_a_session_that_stopped_answering() {
    let faults = Faults {
        ignore_pings: true,
        ..Faults::default()
    };
    let options = SessionOptions {
        keepalive: Some(Duration::from_millis(100)),
        ..SessionOptions::default()
    };
    let session = Session::connect_with_transport(
        spec(),
        MockServer::serve_duplex_with(Schema::V1, faults),
        options,
    )
    .await
    .unwrap();
    let mut rx = session.events();
    let mut state = session.state_watch();
    tokio::time::timeout(
        Duration::from_secs(3),
        state.wait_for(|state| *state == mcp_core::ConnectionState::Failed),
    )
    .await
    .expect("the session fails")
    .unwrap();
    let events = collect_until(&mut rx, Duration::from_millis(500), |kind| {
        matches!(kind, EventKind::StateChange { .. })
    })
    .await;
    let detail = events.iter().find_map(|kind| match kind {
        EventKind::StateChange { detail, .. } => detail.clone(),
        _ => None,
    });
    assert!(detail.unwrap_or_default().contains("ping"));
    assert_eq!(session.state(), mcp_core::ConnectionState::Failed);
}

#[tokio::test]
async fn keepalive_leaves_a_live_session_connected() {
    let options = SessionOptions {
        keepalive: Some(Duration::from_millis(50)),
        ..SessionOptions::default()
    };
    let session = connect(Schema::V1, options).await;
    let mut rx = session.events();
    let events = collect_until(&mut rx, Duration::from_millis(600), |_| false).await;
    assert!(
        events.iter().any(|kind| matches!(
            kind,
            EventKind::Request { method, .. } if method == "ping"
        )),
        "a quiet server is pinged"
    );
    assert_eq!(session.state(), mcp_core::ConnectionState::Connected);
    // A slow call keeps the server busy with our request: no ping fails it.
    let slow = session
        .call_tool("sleep", json!({"millis": 300}))
        .await
        .unwrap();
    assert_eq!(slow.content[0]["text"], "slept 300ms");
    assert_eq!(session.state(), mcp_core::ConnectionState::Connected);
}
