//! The mock server behind the gateway: over stdio, over HTTP and as a process.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use mcp_gateway::{
    Authorizer, Bearer, Connector, HttpConnector, NoAuth, Opened, StderrSink, UpstreamError,
    stdio_over_streams,
};
use mcp_mockserver::http::{HttpAuth, serve_http_with};
use mcp_mockserver::{Faults, MockServer, Schema};
use serde_json::json;

use crate::fake_server::reply;
use crate::harness::{initialize, messages, session_of, start, wait_for};

/// The mock server, spoken to over a pair of streams as a process is.
pub(crate) struct MockOverStreams(pub(crate) Schema);

#[async_trait]
impl Connector for MockOverStreams {
    async fn open(&self, _: StderrSink) -> Result<Opened, UpstreamError> {
        let (reader, writer) = tokio::io::split(MockServer::serve_duplex(self.0));
        Ok(stdio_over_streams(reader, writer, None))
    }
}

#[tokio::test]
async fn a_stdio_server_is_relayed_unchanged() {
    let harness = start(vec![("mock", Arc::new(MockOverStreams(Schema::V1)))]).await;
    let response = harness.post("mock", None, &initialize()).await;
    let session = session_of(&response);
    let init = messages(response).await;
    assert_eq!(init.len(), 1);
    assert_eq!(init[0]["id"], 1);
    assert_eq!(init[0]["result"]["serverInfo"]["name"], "mcp-mockserver");

    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(
        harness.post("mock", Some(&session), &note).await.status(),
        202
    );

    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let tools = messages(harness.post("mock", Some(&session), &list).await).await;
    let names: Vec<&str> = tools[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"echo") && names.contains(&"add"),
        "{names:?}"
    );

    let call = json!({"jsonrpc": "2.0", "id": "x", "method": "tools/call",
        "params": {"name": "echo", "arguments": {"text": "through the gateway"}}});
    let answer = messages(harness.post("mock", Some(&session), &call).await).await;
    assert_eq!(answer[0]["id"], "x", "a string id stays a string");
    assert_eq!(
        answer[0]["result"]["content"][0]["text"],
        "through the gateway"
    );

    // A server error is a response like any other.
    let missing = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "no_such_tool", "arguments": {}}});
    let answer = messages(harness.post("mock", Some(&session), &missing).await).await;
    assert!(answer[0].get("error").is_some() || answer[0]["result"]["isError"] == true);
    harness.gateway.stop().await;
}

pub(crate) async fn http_mock(auth: HttpAuth) -> mcp_mockserver::http::HttpServer {
    serve_http_with(Schema::V1, Faults::default(), auth, "127.0.0.1:0")
        .await
        .unwrap()
}

pub(crate) fn connector(url: &str, authorizer: Arc<dyn Authorizer>) -> Arc<HttpConnector> {
    Arc::new(HttpConnector {
        url: url.to_owned(),
        headers: vec![],
        authorizer,
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
    })
}

#[tokio::test]
async fn an_http_server_is_relayed_unchanged() {
    let server = http_mock(HttpAuth::None).await;
    let harness = start(vec![("web", connector(&server.url, Arc::new(NoAuth)))]).await;
    let response = harness.post("web", None, &initialize()).await;
    let session = session_of(&response);
    let init = messages(response).await;
    assert_eq!(init[0]["result"]["serverInfo"]["name"], "mcp-mockserver");

    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(
        harness.post("web", Some(&session), &note).await.status(),
        202
    );
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "add", "arguments": {"a": 2, "b": 3}}});
    let answer = messages(harness.post("web", Some(&session), &call).await).await;
    assert_eq!(answer[0]["id"], 2);
    assert_eq!(answer[0]["result"]["structuredContent"]["value"], 5.0);

    let ended = harness
        .request(reqwest::Method::DELETE, "web")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    assert_eq!(ended.status(), 204);
    harness.gateway.stop().await;
    server.shutdown();
}

#[tokio::test]
async fn the_servers_credentials_are_added_and_its_refusal_passed_on() {
    let server = http_mock(HttpAuth::Bearer("upstream-secret".into())).await;
    let good = connector(&server.url, Arc::new(Bearer("upstream-secret".into())));
    let bad = connector(&server.url, Arc::new(Bearer("wrong".into())));
    let harness = start(vec![("good", good), ("bad", bad)]).await;

    // The agent never sends the server's token: the gateway does.
    let response = harness.post("good", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let init = messages(response).await;
    assert_eq!(init[0]["result"]["serverInfo"]["name"], "mcp-mockserver");

    let refused = harness.post("bad", None, &initialize()).await;
    assert_eq!(
        refused.status(),
        502,
        "the gateway's credentials, not the agent's"
    );
    assert!(refused.text().await.unwrap().contains("HTTP 401"));
    harness.gateway.stop().await;
    server.shutdown();
}

#[cfg(unix)]
#[tokio::test]
async fn a_process_is_started_per_agent_and_stopped_with_its_session() {
    use mcp_gateway::StdioConnector;
    // Says something on stderr, then answers every line with a result.
    let script = r#"echo started >&2; while read line; do echo '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}'; done"#;
    let connector = Arc::new(StdioConnector {
        command: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        env: BTreeMap::default(),
        cwd: None,
    });
    let harness = start(vec![("proc", connector)]).await;
    let response = harness.post("proc", None, &initialize()).await;
    let session = session_of(&response);
    assert_eq!(
        messages(response).await,
        [reply(&json!(1), json!({"ok": true}))]
    );
    wait_for("its stderr", || {
        harness
            .observer
            .log()
            .contains(&"stderr started".to_owned())
    })
    .await;
    let ended = harness
        .request(reqwest::Method::DELETE, "proc")
        .header("mcp-session-id", &session)
        .send()
        .await
        .unwrap();
    assert_eq!(ended.status(), 204);
    assert_eq!(harness.gateway.connections(), 0);

    // A program that does not exist is a gateway error, not a hang.
    let missing = start(vec![(
        "nope",
        Arc::new(StdioConnector {
            command: "/no/such/program".into(),
            args: vec![],
            env: BTreeMap::default(),
            cwd: None,
        }),
    )])
    .await;
    let failed = missing.post("nope", None, &initialize()).await;
    assert_eq!(failed.status(), 502);
    assert!(failed.text().await.unwrap().contains("failed to start"));
    missing.gateway.stop().await;
    harness.gateway.stop().await;
}
