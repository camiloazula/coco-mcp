//! A server that answers by a script, message by message.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mcp_gateway::{Connector, Frame, Opened, RequestContext, StderrSink, Upstream, UpstreamError};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// What the fake server does with a message it is sent.
type Script = Arc<dyn Fn(&Value, &mpsc::Sender<Value>) + Send + Sync>;

pub(crate) struct Fake {
    pub(crate) script: Script,
    pub(crate) fail: Option<fn() -> UpstreamError>,
    pub(crate) closes: Arc<Mutex<u32>>,
}

struct FakeUpstream {
    tx: mpsc::Sender<Value>,
    script: Script,
    fail: Option<fn() -> UpstreamError>,
    closes: Arc<Mutex<u32>>,
}

#[async_trait]
impl Connector for Fake {
    async fn open(&self, _: StderrSink) -> Result<Opened, UpstreamError> {
        let (tx, incoming) = mpsc::channel(64);
        Ok(Opened {
            upstream: Arc::new(FakeUpstream {
                tx,
                script: self.script.clone(),
                fail: self.fail,
                closes: self.closes.clone(),
            }),
            incoming,
        })
    }
}

#[async_trait]
impl Upstream for FakeUpstream {
    async fn send(&self, frame: &Frame, _: &RequestContext) -> Result<(), UpstreamError> {
        if let Some(fail) = self.fail {
            return Err(fail());
        }
        (self.script)(&frame.value, &self.tx);
        Ok(())
    }

    async fn close(&self) {
        *self.closes.lock().unwrap() += 1;
    }
}

pub(crate) fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Returns a server that answers every request with `{"ok": <method>}`.
///
/// It says something on its own around `tools/call` and `notify`.
pub(crate) fn script() -> Script {
    Arc::new(|message, tx| {
        let Some(method) = message["method"].as_str() else {
            return;
        };
        let Some(id) = message.get("id").cloned() else {
            return;
        };
        let tx = tx.clone();
        let method = method.to_owned();
        tokio::spawn(async move {
            match method.as_str() {
                "tools/call" => {
                    let note = json!({"jsonrpc": "2.0", "method": "notifications/progress",
                        "params": {"progress": 1}});
                    let _ = tx.send(note).await;
                    let _ = tx.send(reply(&id, json!({"ok": method}))).await;
                }
                "notify" => {
                    let _ = tx.send(reply(&id, json!({"ok": method}))).await;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    let note = json!({"jsonrpc": "2.0",
                        "method": "notifications/tools/list_changed"});
                    let _ = tx.send(note).await;
                }
                "hang_up" => {}
                _ => {
                    let _ = tx.send(reply(&id, json!({"ok": method}))).await;
                }
            }
        });
    })
}

pub(crate) fn fake() -> Arc<Fake> {
    Arc::new(Fake {
        script: script(),
        fail: None,
        closes: Arc::default(),
    })
}
