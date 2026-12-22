//! A session with the mock server over an in-process stream.

use std::collections::BTreeMap;
use std::time::Duration;

use mcp_core::{EventKind, ServerSpec, Session, SessionOptions};
use mcp_mockserver::{MockServer, Schema};

pub(crate) fn spec() -> ServerSpec {
    ServerSpec::Stdio {
        command: "in-process".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    }
}

pub(crate) async fn connect(schema: Schema, options: SessionOptions) -> Session {
    let client_side = MockServer::serve_duplex(schema);
    Session::connect_with_transport(spec(), client_side, options)
        .await
        .expect("connect")
}

/// Events from `rx` until `done` says stop or `limit` passes.
pub(crate) async fn collect_until(
    rx: &mut tokio::sync::broadcast::Receiver<mcp_core::Event>,
    limit: Duration,
    mut done: impl FnMut(&EventKind) -> bool,
) -> Vec<EventKind> {
    let mut seen = Vec::new();
    let _ = tokio::time::timeout(limit, async {
        while let Ok(event) = rx.recv().await {
            let stop = done(&event.kind);
            seen.push(event.kind);
            if stop {
                break;
            }
        }
    })
    .await;
    seen
}
