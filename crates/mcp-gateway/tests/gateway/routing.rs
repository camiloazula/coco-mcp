//! What travels between one agent and one server, and in which order.

use std::time::Duration;

use serde_json::json;

use crate::fake_server::{fake, reply};
use crate::harness::{initialize, messages, session_of, start, wait_for};

#[tokio::test]
async fn a_request_is_answered_on_a_stream_in_the_order_the_server_said_it() {
    let harness = start(vec![("fake", fake())]).await;
    let response = harness.post("fake", None, &initialize()).await;
    let session = session_of(&response);
    let answer = messages(response).await;
    assert_eq!(answer, [reply(&json!(1), json!({"ok": "initialize"}))]);

    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let accepted = harness.post("fake", Some(&session), &note).await;
    assert_eq!(accepted.status(), 202);

    let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {}});
    let got = messages(harness.post("fake", Some(&session), &call).await).await;
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["method"], "notifications/progress", "said first");
    assert_eq!(got[1], reply(&json!(7), json!({"ok": "tools/call"})));

    assert_eq!(
        harness.observer.log(),
        [
            "opened fake",
            "client test-agent 9.1",
            "-> initialize",
            "<- result 1",
            "-> notifications/initialized",
            "-> tools/call",
            "<- notifications/progress",
            "<- result 7",
        ]
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn what_the_server_says_alone_goes_to_the_agents_stream() {
    let harness = start(vec![("fake", fake())]).await;
    let response = harness.post("fake", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;

    let listening = harness
        .request(reqwest::Method::GET, "fake")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    assert_eq!(listening.status(), 200);
    let again = harness
        .request(reqwest::Method::GET, "fake")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 409, "one stream at a time");

    let notify = json!({"jsonrpc": "2.0", "id": 2, "method": "notify"});
    let got = messages(harness.post("fake", Some(&session), &notify).await).await;
    assert_eq!(got, [reply(&json!(2), json!({"ok": "notify"}))]);

    // The notification came after the answer, with no request waiting.
    let mut stream = listening.bytes_stream();
    use futures::StreamExt as _;
    let chunk = tokio::time::timeout(Duration::from_secs(5), async {
        let mut seen = String::new();
        while let Some(chunk) = stream.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            if seen.contains("list_changed") {
                break;
            }
        }
        seen
    })
    .await
    .expect("the stream carried it");
    assert!(
        chunk.contains("notifications/tools/list_changed"),
        "{chunk}"
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn what_nobody_is_waiting_for_is_kept_until_a_stream_opens() {
    let harness = start(vec![("fake", fake())]).await;
    let response = harness.post("fake", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    let notify = json!({"jsonrpc": "2.0", "id": 2, "method": "notify"});
    messages(harness.post("fake", Some(&session), &notify).await).await;
    wait_for("the notification", || {
        harness
            .observer
            .log()
            .iter()
            .any(|line| line == "<- notifications/tools/list_changed")
    })
    .await;

    let listening = harness
        .request(reqwest::Method::GET, "fake")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    use futures::StreamExt as _;
    let mut stream = listening.bytes_stream();
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("delivered")
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&first).contains("list_changed"));
    harness.gateway.stop().await;
}
