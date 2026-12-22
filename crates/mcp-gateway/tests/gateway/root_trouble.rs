//! The root when a server, an agent or a message lets it down.

use std::sync::Arc;
use std::time::Duration;

use mcp_gateway::{Bearer, Limits, NoAuth};
use mcp_mockserver::http::HttpAuth;
use serde_json::json;

use crate::harness::{initialize, messages, session_of, start, start_with, wait_for};
use crate::real_servers::{connector, http_mock};
use crate::rich_server::{Broken, Rich, ask, rich, root_of_two};

#[tokio::test]
async fn a_root_connection_the_agent_walked_away_from_is_closed() {
    let limits = Limits {
        idle: Duration::from_millis(150),
        sweep: Duration::from_millis(50),
        ..Limits::default()
    };
    let harness = start_with(vec![("a", rich("a")), ("b", rich("b"))], limits).await;
    let response = harness.post("", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    // A request no server answers, whose stream the agent drops.
    let hang = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
        "params": {"name": "b__hang", "arguments": {}}});
    let abandoned = harness.post("", Some(&session), &hang).await;
    assert_eq!(harness.gateway.connections(), 1);
    drop(abandoned);
    wait_for("the sweep to end the root", || {
        harness.gateway.connections() == 0
    })
    .await;
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_request_with_what_it_needs_missing_is_answered_not_left_waiting() {
    let (harness, session) = root_of_two().await;
    for (id, method, params) in [
        (2, "resources/read", json!({})),
        (3, "resources/subscribe", json!({"nothing": true})),
        (
            4,
            "completion/complete",
            json!({"ref": {"type": "ref/resource"}}),
        ),
        (
            5,
            "completion/complete",
            json!({"ref": {"type": "ref/prompt"}}),
        ),
        (
            6,
            "completion/complete",
            json!({"ref": {"type": "ref/other"}}),
        ),
        (7, "tools/call", json!({})),
    ] {
        let got = ask(&harness, &session, id, method, params).await;
        assert_eq!(got["error"]["code"], -32602, "{method}: {got}");
    }
    // And the connection is not held by them.
    assert_eq!(harness.gateway.connections(), 1);
    harness.gateway.stop().await;
}

#[tokio::test]
async fn what_a_tool_linked_is_still_served_after_the_lists_are_read_again() {
    let (harness, session) = root_of_two().await;
    ask(
        &harness,
        &session,
        2,
        "tools/call",
        json!({"name": "a__echo", "arguments": {}}),
    )
    .await;
    // Listing again forgets what was listed, not what a result linked.
    ask(&harness, &session, 3, "resources/list", json!({})).await;
    ask(&harness, &session, 4, "resources/templates/list", json!({})).await;
    let read = ask(
        &harness,
        &session,
        5,
        "resources/read",
        json!({"uri": "linked://a/x"}),
    )
    .await;
    assert_eq!(read["result"]["contents"][0]["text"], "a read", "{read}");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn reads_of_uris_nobody_listed_yet_that_arrive_together_all_find_their_server() {
    let (harness, session) = root_of_two().await;
    let harness = Arc::new(harness);
    let mut tasks = Vec::new();
    for id in 10..16 {
        let (harness, session) = (harness.clone(), session.clone());
        tasks.push(tokio::spawn(async move {
            ask(
                &harness,
                &session,
                id,
                "resources/read",
                json!({"uri": "own://b/doc"}),
            )
            .await
        }));
    }
    for task in tasks {
        let read = task.await.unwrap();
        assert_eq!(read["result"]["contents"][0]["text"], "b read", "{read}");
    }
    harness.gateway.stop().await;
}

#[tokio::test]
async fn ids_the_gateway_makes_for_itself_are_not_the_agents_to_use() {
    let (harness, session) = root_of_two().await;
    for reserved in ["coco:3", "coco-0-1"] {
        let message = json!({"jsonrpc": "2.0", "id": reserved, "method": "tools/list"});
        let got = messages(harness.post("", Some(&session), &message).await).await;
        assert_eq!(got[0]["error"]["code"], -32600, "{reserved}: {got:?}");
    }
    // Other string ids are the agent's, and come back as they went.
    let message = json!({"jsonrpc": "2.0", "id": "my-id", "method": "ping"});
    let got = messages(harness.post("", Some(&session), &message).await).await;
    assert_eq!(got[0]["id"], "my-id");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_that_cancels_its_own_request_names_it_as_the_agent_knows_it() {
    let (harness, session) = root_of_two().await;
    let call = json!({"jsonrpc": "2.0", "id": 30, "method": "tools/call",
        "params": {"name": "b__ask_then_cancel", "arguments": {}}});
    let response = harness.post("", Some(&session), &call).await;
    use futures::StreamExt as _;
    let mut stream = response.bytes_stream();
    let mut seen = String::new();
    let got = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = stream.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            if seen.contains("notifications/cancelled") {
                break;
            }
        }
    })
    .await;
    assert!(got.is_ok(), "{seen}");
    // The request was `coco-1-0`; the cancellation says so.
    assert!(seen.contains("\"id\":\"coco-1-0\""), "{seen}");
    assert!(seen.contains("\"requestId\":\"coco-1-0\""), "{seen}");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_that_goes_away_mid_request_fails_it_and_leaves_the_others() {
    let (harness, session) = root_of_two().await;
    let die = ask(
        &harness,
        &session,
        2,
        "tools/call",
        json!({"name": "b__die", "arguments": {}}),
    )
    .await;
    assert_eq!(die["error"]["code"], -32603);
    assert!(
        die["error"]["message"]
            .as_str()
            .unwrap()
            .contains("went away"),
        "{die}"
    );
    assert!(
        harness
            .observer
            .of("b")
            .iter()
            .any(|line| line.starts_with("closed"))
    );
    // a goes on; b's tools are gone from the list and calls to it fail.
    let echo = ask(
        &harness,
        &session,
        3,
        "tools/call",
        json!({"name": "a__echo", "arguments": {}}),
    )
    .await;
    assert!(echo.get("result").is_some(), "{echo}");
    let tools = ask(&harness, &session, 4, "tools/list", json!({})).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(names.iter().all(|n| n.starts_with("a__")), "{names:?}");
    // With every server gone the root is over.
    ask(
        &harness,
        &session,
        5,
        "tools/call",
        json!({"name": "a__die", "arguments": {}}),
    )
    .await;
    wait_for("the root to end", || harness.gateway.connections() == 0).await;
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_list_that_fails_leaves_that_server_out_and_not_the_answer() {
    let broken = Arc::new(Rich {
        namespace: "broken",
        prompts: false,
        pages: false,
        version: "2025-11-25",
        fail_lists: true,
    });
    let harness = start(vec![("a", rich("a")), ("broken", broken)]).await;
    let response = harness.post("", None, &initialize()).await;
    let session = session_of(&response);
    messages(response).await;
    let tools = ask(&harness, &session, 2, "tools/list", json!({})).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a__echo", "a__only_a"]);
    assert!(
        harness
            .observer
            .of("broken")
            .iter()
            .any(|line| line.contains("left out of the list") && line.contains("list is broken"))
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_that_cannot_open_leaves_a_trace_in_its_log() {
    let harness = start(vec![("a", rich("a")), ("broken", Arc::new(Broken))]).await;
    let response = harness.post("", None, &initialize()).await;
    messages(response).await;
    // That an agent reached for it, who, why it could not be opened, and that
    // it is gone: in that order, so a log can show all of it.
    let lines = harness.observer.of("broken");
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(lines[0], "opened broken");
    assert_eq!(lines[1], "client test-agent 9.1");
    assert!(lines[2].contains("could not open") && lines[2].contains("it will not start"));
    assert_eq!(lines[3], "closed could not be opened");
    harness.gateway.stop().await;
}

/// Returns a server that answers every POST without answering the request.
///
/// Its event stream carries a notification and ends.
async fn unanswering_sse_server() -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                // The request: its head, then the body it announces.
                let mut seen = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let Ok(n) = socket.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    seen.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&seen).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end]
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if seen.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let body = "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{}}\n\n";
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nmcp-session-id: up-1\r\nconnection: close\r\n\r\n";
                let _ = socket.write_all(format!("{head}{body}").as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    url
}

#[tokio::test]
async fn an_event_stream_that_ends_without_an_answer_is_answered_with_an_error() {
    let url = unanswering_sse_server().await;
    let harness = start(vec![("web", connector(&url, Arc::new(NoAuth)))]).await;
    let response = harness.post("web", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let got = tokio::time::timeout(Duration::from_secs(5), messages(response))
        .await
        .expect("the stream ended instead of hanging");
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0]["method"], "notifications/progress");
    assert_eq!(got[1]["id"], 1);
    assert!(
        got[1]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("ended before it answered")
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn servers_over_http_are_merged_at_the_root_too() {
    let one = http_mock(HttpAuth::None).await;
    let two = http_mock(HttpAuth::Bearer("two-secret".into())).await;
    let harness = start(vec![
        ("one", connector(&one.url, Arc::new(NoAuth))),
        (
            "two",
            connector(&two.url, Arc::new(Bearer("two-secret".into()))),
        ),
    ])
    .await;
    let response = harness.post("", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let session = session_of(&response);
    messages(response).await;
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(harness.post("", Some(&session), &note).await.status(), 202);
    let tools = ask(&harness, &session, 2, "tools/list", json!({})).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"one__echo") && names.contains(&"two__echo"),
        "{names:?}"
    );
    let echoed = ask(
        &harness,
        &session,
        3,
        "tools/call",
        json!({"name": "two__echo", "arguments": {"text": "over http"}}),
    )
    .await;
    assert_eq!(
        echoed["result"]["content"][0]["text"], "over http",
        "{echoed}"
    );
    harness.gateway.stop().await;
    one.shutdown();
    two.shutdown();
}
