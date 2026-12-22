//! A server with tools, prompts and paged resources, for the root's tests.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use mcp_gateway::{Connector, Frame, Opened, RequestContext, StderrSink, Upstream, UpstreamError};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::fake_server::reply;
use crate::harness::{Harness, initialize, messages, session_of, start};

/// A server with something to say about each part of the protocol.
///
/// It is named `namespace`, and has:
///
/// - tools, resources and a template;
/// - a prompt, when asked for;
/// - a page break in its tool list, when asked for;
/// - a `sampling` request in the middle of the `ask` tool;
/// - tools that hang, die or cancel their own request.
pub(crate) struct Rich {
    pub(crate) namespace: &'static str,
    pub(crate) prompts: bool,
    pub(crate) pages: bool,
    pub(crate) version: &'static str,
    pub(crate) fail_lists: bool,
}

struct RichUp {
    namespace: &'static str,
    prompts: bool,
    pages: bool,
    version: &'static str,
    fail_lists: bool,
    /// What the server says goes out through this; dropped when it dies.
    tx: Mutex<Option<mpsc::Sender<Value>>>,
    asked: Arc<Mutex<Option<Value>>>,
}

#[async_trait]
impl Connector for Rich {
    async fn open(&self, _: StderrSink) -> Result<Opened, UpstreamError> {
        let (tx, incoming) = mpsc::channel(64);
        Ok(Opened {
            upstream: Arc::new(RichUp {
                namespace: self.namespace,
                prompts: self.prompts,
                pages: self.pages,
                version: self.version,
                fail_lists: self.fail_lists,
                tx: Mutex::new(Some(tx)),
                asked: Arc::default(),
            }),
            incoming,
        })
    }
}

#[async_trait]
impl Upstream for RichUp {
    async fn send(&self, frame: &Frame, _: &RequestContext) -> Result<(), UpstreamError> {
        let message = &frame.value;
        let ns = self.namespace;
        let Some(tx) = self.tx.lock().unwrap().clone() else {
            return Err(UpstreamError::Closed);
        };
        let id = message.get("id").cloned();
        let params = message["params"].clone();
        let Some(method) = message["method"].as_str() else {
            // The agent answered the sampling request.
            if message["id"] == json!(0)
                && let Some(call) = self.asked.lock().unwrap().take()
            {
                let text = format!("answer:{}", message["result"]["text"]);
                tokio::spawn(async move {
                    let result = json!({"content": [{"type": "text", "text": text}]});
                    let _ = tx.send(reply(&call, result)).await;
                });
            }
            return Ok(());
        };
        let Some(id) = id else {
            return Ok(());
        };
        let tool = params["name"].as_str().unwrap_or_default().to_owned();
        let result = match method {
            "initialize" => {
                let mut capabilities =
                    json!({"tools": {"listChanged": true}, "resources": {}, "logging": {}});
                if self.prompts {
                    capabilities["prompts"] = json!({});
                }
                json!({"protocolVersion": self.version, "capabilities": capabilities,
                    "serverInfo": {"name": ns}})
            }
            "tools/list" if self.fail_lists => {
                let error = json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": -32603, "message": "list is broken"}});
                tokio::spawn(async move {
                    let _ = tx.send(error).await;
                });
                return Ok(());
            }
            "tools/list" if self.pages && params["cursor"].is_null() => {
                json!({"tools": [{"name": "echo"}], "nextCursor": "p2"})
            }
            "tools/list" if self.pages => json!({"tools": [{"name": format!("only_{ns}")}]}),
            "tools/list" => json!({"tools": [{"name": "echo"}, {"name": format!("only_{ns}")}]}),
            // Never answered, as a server does with a request it was told to
            // give up on.
            "tools/call" if tool == "hang" => return Ok(()),
            // Gone, as a process that exited.
            "tools/call" if tool == "die" => {
                *self.tx.lock().unwrap() = None;
                return Ok(());
            }
            "tools/call" if tool == "ask" || tool == "ask_then_cancel" => {
                *self.asked.lock().unwrap() = Some(id);
                let ask = json!({"jsonrpc": "2.0", "id": 0, "method": "sampling/createMessage",
                    "params": {"from": ns}});
                let cancel = tool == "ask_then_cancel";
                tokio::spawn(async move {
                    let _ = tx.send(ask).await;
                    if cancel {
                        let _ = tx
                            .send(
                                json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                                "params": {"requestId": 0}}),
                            )
                            .await;
                    }
                });
                return Ok(());
            }
            "tools/call" => json!({"content": [
                {"type": "text", "text": format!("{ns}:{}:{}", params["name"], params["arguments"])},
                {"type": "resource_link", "uri": format!("linked://{ns}/x"), "name": "x"},
            ]}),
            "prompts/list" => json!({"prompts": [{"name": "brief"}]}),
            "prompts/get" => json!({"messages": [{"role": "user",
                "content": {"type": "text", "text": format!("{ns} prompt {}", params["name"])}}]}),
            "resources/list" => json!({"resources": [
                {"uri": "shared://both", "name": "shared"},
                {"uri": format!("own://{ns}/doc"), "name": "own"}]}),
            "resources/templates/list" => json!({"resourceTemplates": [
                {"uriTemplate": format!("tpl://{ns}/{{id}}"), "name": "tpl"}]}),
            "resources/read" => json!({"contents": [
                {"uri": params["uri"], "text": format!("{ns} read")}]}),
            "resources/subscribe" | "resources/unsubscribe" | "logging/setLevel" => json!({}),
            "completion/complete" => json!({"completion": {"values": [ns]}}),
            _ => {
                let error = json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": -32601, "message": "Method not found"}});
                tokio::spawn(async move {
                    let _ = tx.send(error).await;
                });
                return Ok(());
            }
        };
        tokio::spawn(async move {
            let _ = tx.send(reply(&id, result)).await;
        });
        Ok(())
    }

    async fn close(&self) {}
}

/// A server that cannot be opened.
pub(crate) struct Broken;

#[async_trait]
impl Connector for Broken {
    async fn open(&self, _: StderrSink) -> Result<Opened, UpstreamError> {
        Err(UpstreamError::Failed("it will not start".into()))
    }
}

/// Returns a server with neither a prompt nor a page break in its tool list.
fn plain(namespace: &'static str) -> Rich {
    Rich {
        namespace,
        prompts: false,
        pages: false,
        version: "2025-11-25",
        fail_lists: false,
    }
}

pub(crate) fn rich(namespace: &'static str) -> Arc<Rich> {
    Arc::new(plain(namespace))
}

pub(crate) fn rich_with_prompts(namespace: &'static str) -> Arc<Rich> {
    Arc::new(Rich {
        prompts: true,
        ..plain(namespace)
    })
}

pub(crate) fn rich_with_pages(namespace: &'static str) -> Arc<Rich> {
    Arc::new(Rich {
        pages: true,
        ..plain(namespace)
    })
}

/// Returns the root of a gateway over `a` (with prompts) and `b` (with pages).
pub(crate) async fn root_of_two() -> (Harness, String) {
    let harness = start(vec![
        ("a", rich_with_prompts("a")),
        ("b", rich_with_pages("b")),
    ])
    .await;
    let response = harness.post("", None, &initialize()).await;
    assert_eq!(response.status(), 200);
    let session = session_of(&response);
    messages(response).await;
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(harness.post("", Some(&session), &note).await.status(), 202);
    (harness, session)
}

pub(crate) async fn ask(
    harness: &Harness,
    session: &str,
    id: i64,
    method: &str,
    params: Value,
) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let got = messages(harness.post("", Some(session), &message).await).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["id"], id);
    got[0].clone()
}
