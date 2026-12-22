//! What the event log hears: notifications, timings and log levels.

use std::time::Duration;

use mcp_core::{EventKind, SessionOptions};
use mcp_mockserver::{COUNTER_URI, Schema};
use serde_json::json;

use crate::harness::connect;

#[tokio::test]
async fn subscriptions_and_notifications_reach_the_event_log() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut events = session.events();
    session.subscribe_resource(COUNTER_URI).await.unwrap();
    session.call_tool("bump", json!({})).await.unwrap();
    session
        .call_tool("log", json!({"level": "warning", "message": "careful"}))
        .await
        .unwrap();

    let mut saw_update = false;
    let mut saw_log = false;
    let mut saw_wire_notification = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(saw_update && saw_log && saw_wire_notification) {
        let event = tokio::time::timeout_at(deadline, events.recv())
            .await
            .expect("timed out waiting for events")
            .unwrap();
        match &event.kind {
            EventKind::ResourceUpdated { uri } if uri == COUNTER_URI => saw_update = true,
            EventKind::Log { level, data, .. } if level == "warning" => {
                assert_eq!(data, "careful");
                saw_log = true;
            }
            EventKind::Notification { method, .. }
                if method == "notifications/resources/updated" =>
            {
                saw_wire_notification = true;
            }
            _ => {}
        }
    }

    let counter = session.read_resource(COUNTER_URI).await.unwrap();
    assert_eq!(counter.contents[0]["text"], "1");
    session.unsubscribe_resource(COUNTER_URI).await.unwrap();
}

#[tokio::test]
async fn wire_events_carry_timing_and_state() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut events = session.events();
    session
        .call_tool("echo", json!({"text": "t"}))
        .await
        .unwrap();
    let mut request_seen = false;
    let mut response_seen = false;
    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(500), events.recv()).await
    {
        match event.kind {
            EventKind::Request { method, .. } if method == "tools/call" => request_seen = true,
            EventKind::Response {
                method, elapsed, ..
            } if method.as_deref() == Some("tools/call") => {
                assert!(elapsed.is_some());
                response_seen = true;
            }
            _ => {}
        }
        if request_seen && response_seen {
            break;
        }
    }
    assert!(request_seen && response_seen);
    assert_eq!(session.state(), mcp_core::ConnectionState::Connected);

    let mut watch = session.state_watch();
    session.close();
    tokio::time::timeout(Duration::from_secs(5), async {
        while *watch.borrow() == mcp_core::ConnectionState::Connected {
            watch.changed().await.unwrap();
        }
    })
    .await
    .expect("state change after close");
    assert_ne!(session.state(), mcp_core::ConnectionState::Connected);
}

#[tokio::test]
async fn the_log_level_is_set_on_the_server() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    session.set_log_level("error").await.unwrap();
    let quiet = session
        .call_tool("log", json!({"level": "info", "message": "hidden"}))
        .await
        .unwrap();
    assert_eq!(quiet.content[0]["text"], "logged=false");
    let loud = session
        .call_tool("log", json!({"level": "error", "message": "shown"}))
        .await
        .unwrap();
    assert_eq!(loud.content[0]["text"], "logged=true");
    assert!(matches!(
        session.set_log_level("chatty").await,
        Err(mcp_core::Error::InvalidArguments(_))
    ));
    assert_eq!(mcp_core::LOG_LEVELS[0], "debug");
}
