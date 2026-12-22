//! Who the gateway lets in, and which messages it turns away.

use std::sync::Arc;

use mcp_gateway::NoAuth;
use serde_json::json;

use crate::fake_server::fake;
use crate::harness::{TOKEN, initialize, session_of, start};
use crate::real_servers::connector;

#[tokio::test]
async fn only_this_machine_with_the_token_gets_in() {
    let harness = start(vec![("fake", fake())]).await;
    let body = initialize();
    let post = |request: reqwest::RequestBuilder| {
        let request = request.json(&body);
        async move { request.send().await.unwrap() }
    };

    let none = post(harness.http.post(format!("{}/fake", harness.base))).await;
    assert_eq!(none.status(), 401);
    assert!(none.headers().contains_key("www-authenticate"));
    let wrong = post(
        harness
            .http
            .post(format!("{}/fake", harness.base))
            .bearer_auth("nope"),
    )
    .await;
    assert_eq!(wrong.status(), 401);
    let short = post(
        harness
            .http
            .post(format!("{}/fake", harness.base))
            .bearer_auth("coco_test"),
    )
    .await;
    assert_eq!(
        short.status(),
        401,
        "a prefix of the token is not the token"
    );

    let host = post(
        harness
            .request(reqwest::Method::POST, "fake")
            .header("host", "evil.test"),
    )
    .await;
    assert_eq!(host.status(), 403, "a name that rebinds to this machine");
    let origin = post(
        harness
            .request(reqwest::Method::POST, "fake")
            .header("origin", "http://evil.test"),
    )
    .await;
    assert_eq!(origin.status(), 403, "a web page");
    let port = harness.gateway.addr().port();
    let local = post(
        harness
            .request(reqwest::Method::POST, "fake")
            .header("origin", format!("http://localhost:{port}")),
    )
    .await;
    assert_eq!(local.status(), 200);

    // Nothing was opened for the turned-away.
    assert_eq!(
        harness
            .observer
            .log()
            .iter()
            .filter(|line| line.starts_with("opened"))
            .count(),
        1
    );
    harness.gateway.stop().await;
}

#[tokio::test]
async fn paths_sessions_and_messages_that_are_wrong_are_refused() {
    let harness = start(vec![("fake", fake())]).await;
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    assert_eq!(
        harness.post("nobody", None, &initialize()).await.status(),
        404
    );
    assert_eq!(
        harness
            .post("fake", Some("not-a-session"), &ping)
            .await
            .status(),
        404
    );
    let batch = json!([ping.clone(), ping.clone()]);
    assert_eq!(harness.post("fake", None, &batch).await.status(), 400);
    let garbage = harness
        .request(reqwest::Method::POST, "fake")
        .body("{not json")
        .send()
        .await
        .unwrap();
    assert_eq!(garbage.status(), 400);
    let put = harness
        .request(reqwest::Method::PUT, "fake")
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), 405);

    // A session belongs to the server it was opened for.
    let other = start(vec![("a", fake()), ("b", fake())]).await;
    let first = other.post("a", None, &initialize()).await;
    let session = session_of(&first);
    assert_eq!(other.post("b", Some(&session), &ping).await.status(), 404);
    assert_eq!(other.post("a", Some(&session), &ping).await.status(), 200);
    other.gateway.stop().await;
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_server_url_that_carries_a_credential_is_not_given_to_the_agent() {
    // Nothing listens on port 1.
    let leaky = connector(
        "http://127.0.0.1:1/mcp?api_key=SUPERSECRETKEY",
        Arc::new(NoAuth),
    );
    let harness = start(vec![("leaky", leaky)]).await;
    let response = harness.post("leaky", None, &initialize()).await;
    assert_eq!(response.status(), 502);
    let text = response.text().await.unwrap();
    assert!(!text.contains("SUPERSECRETKEY"), "{text}");
    assert!(!text.contains("api_key"), "{text}");
    harness.gateway.stop().await;
}

#[tokio::test]
async fn a_host_or_origin_that_is_not_exactly_this_machine_is_turned_away() {
    let harness = start(vec![("fake", fake())]).await;
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    for (name, value) in [
        ("host", "localhost".to_owned()),
        (
            "host",
            format!("127.0.0.1:{}", harness.gateway.addr().port() + 1),
        ),
        ("origin", "null".to_owned()),
    ] {
        let response = harness
            .request(reqwest::Method::POST, "fake")
            .header(name, &value)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 403, "{name}: {value}");
    }
    // No Host at all (HTTP/1.0), which a client has no reason to send.
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut raw = tokio::net::TcpStream::connect(harness.gateway.addr())
        .await
        .unwrap();
    raw.write_all(
        format!(
            "POST /fake HTTP/1.0\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: 2\r\n\r\n{{}}"
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut answer = String::new();
    raw.read_to_string(&mut answer).await.unwrap();
    assert!(
        answer.starts_with("HTTP/1.0 403") || answer.starts_with("HTTP/1.1 403"),
        "{answer}"
    );
    harness.gateway.stop().await;
}
