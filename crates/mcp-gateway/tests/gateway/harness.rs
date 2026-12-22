//! A running gateway, and an agent that talks to it.

use std::sync::Arc;
use std::time::Duration;

use mcp_gateway::{Connector, Gateway, Limits, RelayServer};
use serde_json::{Value, json};

use crate::observer::Recorder;

pub(crate) const TOKEN: &str = "coco_test_token";

pub(crate) struct Harness {
    pub(crate) gateway: Gateway,
    pub(crate) base: String,
    pub(crate) http: reqwest::Client,
    pub(crate) observer: Arc<Recorder>,
}

pub(crate) async fn start(servers: Vec<(&str, Arc<dyn Connector>)>) -> Harness {
    start_with(servers, Limits::default()).await
}

pub(crate) async fn start_with(
    servers: Vec<(&str, Arc<dyn Connector>)>,
    limits: Limits,
) -> Harness {
    let observer = Arc::new(Recorder::default());
    let servers = servers
        .into_iter()
        .map(|(namespace, connector)| RelayServer {
            namespace: namespace.into(),
            connector,
        })
        .collect();
    let gateway = Gateway::start_with(0, TOKEN.into(), servers, observer.clone(), limits)
        .await
        .unwrap();
    let base = format!("http://127.0.0.1:{}", gateway.addr().port());
    Harness {
        gateway,
        base,
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        observer,
    }
}

impl Harness {
    pub(crate) fn request(
        &self,
        method: reqwest::Method,
        namespace: &str,
    ) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}/{namespace}", self.base))
            .bearer_auth(TOKEN)
    }

    pub(crate) async fn post(
        &self,
        namespace: &str,
        session: Option<&str>,
        body: &Value,
    ) -> reqwest::Response {
        let mut request = self
            .request(reqwest::Method::POST, namespace)
            .header("accept", "application/json, text/event-stream")
            .json(body);
        if let Some(session) = session {
            request = request.header("mcp-session-id", session);
        }
        request.send().await.unwrap()
    }
}

/// Returns the messages of an event stream that has ended.
pub(crate) async fn messages(response: reqwest::Response) -> Vec<Value> {
    assert_eq!(response.status(), 200);
    let text = response.text().await.unwrap();
    text.split("\n\n")
        .flat_map(|event| {
            event
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|data| data.trim().to_owned())
                .filter(|data| !data.is_empty())
        })
        .map(|data| serde_json::from_str(&data).unwrap())
        .collect()
}

pub(crate) fn session_of(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("mcp-session-id")
        .expect("a session id")
        .to_str()
        .unwrap()
        .to_owned()
}

pub(crate) fn initialize() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "test-agent", "version": "9.1"}
    }})
}

pub(crate) async fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}
