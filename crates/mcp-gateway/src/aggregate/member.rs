//! One real server behind the root: opening it, and asking it things.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};

use crate::frame::{Kind, id_key, kind};
use crate::observe::{Asked, ClientInfo, ConnectionLog};
use crate::rpc::{frame_of, request};
use crate::upstream::{Connector, Opened, RequestContext, Upstream, UpstreamError};

/// How long a server may take to start, and then to answer `initialize`.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// The id of the handshake with each server.
const HANDSHAKE_ID: &str = "coco:init";

/// The protocol version assumed of an agent or a server that names none.
pub(super) const DEFAULT_VERSION: &str = "2025-11-25";

/// Why a server did not give the gateway what it asked for.
#[derive(Debug, Error)]
pub(super) enum AskError {
    /// The message did not reach the server, or the server did not open.
    #[error(transparent)]
    Upstream(#[from] UpstreamError),
    /// Opening it took too long.
    #[error("it did not start in time")]
    NotStarted,
    /// Its answer took too long.
    #[error("it did not answer in time")]
    NoAnswer,
    /// It ended during the handshake.
    #[error("it ended before answering")]
    Ended,
    /// It went away while the question was open.
    #[error("it went away")]
    WentAway,
    /// Nobody needs the answer any more.
    #[error("the agent left")]
    AgentLeft,
    /// It answered with an error, in these words.
    #[error("{0}")]
    Refused(String),
}

/// Who waits for a server's response.
pub(super) enum Waiter {
    /// The gateway, for the answer to a question of its own.
    Gateway(oneshot::Sender<Value>),
    /// The agent, whose request was forwarded under its own id.
    Agent,
}

/// A request a server has not answered yet.
pub(super) struct Waiting {
    pub(super) waiter: Waiter,
    pub(super) asked: Asked,
}

/// One real server behind the root.
pub(super) struct Member {
    pub(super) log: ConnectionLog,
    upstream: Arc<dyn Upstream>,
    pub(super) capabilities: Value,
    /// The protocol version it settled on, sent with what goes to it after.
    pub(super) version: String,
    waiting: Mutex<HashMap<String, Waiting>>,
    down: AtomicBool,
}

impl Member {
    /// Opens one server and shakes hands with it.
    ///
    /// A server that cannot be opened still shows in its log: that an agent
    /// reached for it, why it could not be opened, and that it is gone.
    pub(super) async fn open(
        connector: &dyn Connector,
        params: &Value,
        agent: Option<ClientInfo>,
        log: ConnectionLog,
    ) -> Option<(Self, mpsc::Receiver<Value>)> {
        log.opened();
        if let Some(agent) = agent {
            log.client(agent);
        }
        match Self::start(connector, params, &log).await {
            Ok(started) => Some(started),
            Err(why) => {
                log.line(&format!(
                    "the gateway could not open this server for the root: {why}"
                ));
                log.closed("could not be opened");
                None
            }
        }
    }

    /// Starts one server; a server that fails the handshake is closed.
    async fn start(
        connector: &dyn Connector,
        params: &Value,
        log: &ConnectionLog,
    ) -> Result<(Self, mpsc::Receiver<Value>), AskError> {
        let opening = connector.open(log.stderr_sink());
        let Opened {
            upstream,
            mut incoming,
        } = tokio::time::timeout(OPEN_TIMEOUT, opening)
            .await
            .map_err(|_| AskError::NotStarted)??;
        let said = match shake_hands(&*upstream, &mut incoming, params, log).await {
            Ok(said) => said,
            Err(error) => {
                upstream.close().await;
                return Err(error);
            }
        };
        let version = said
            .get("protocolVersion")
            .and_then(Value::as_str)
            .or_else(|| params.get("protocolVersion").and_then(Value::as_str))
            .unwrap_or(DEFAULT_VERSION)
            .to_owned();
        let member = Self {
            log: log.clone(),
            upstream,
            capabilities: said.get("capabilities").cloned().unwrap_or(Value::Null),
            version,
            waiting: Mutex::new(HashMap::new()),
            down: AtomicBool::new(false),
        };
        Ok((member, incoming))
    }

    /// Returns the name of the server at the root.
    pub(super) fn namespace(&self) -> &str {
        &self.log.namespace
    }

    /// Whether the server can still be asked.
    pub(super) fn is_up(&self) -> bool {
        !self.down.load(Ordering::SeqCst)
    }

    /// Notes that the server is gone; `false` when that was known.
    pub(super) fn mark_down(&self) -> bool {
        !self.down.swap(true, Ordering::SeqCst)
    }

    /// Whether the server declared the capability called `name`.
    pub(super) fn has_capability(&self, name: &str) -> bool {
        self.capabilities.get(name).is_some()
    }

    /// Sends `message` to the server, and records it.
    pub(super) async fn send(&self, message: Value) -> Result<(), UpstreamError> {
        self.log.outbound(&message);
        let context = RequestContext {
            headers: vec![("mcp-protocol-version".into(), self.version.clone())],
        };
        self.upstream.send(&frame_of(message), &context).await
    }

    /// Sends a request, and notes who waits for its response.
    pub(super) async fn ask(
        &self,
        id: &Value,
        method: &str,
        params: &Value,
        waiter: Waiter,
    ) -> Result<(), UpstreamError> {
        if let Ok(mut waiting) = self.waiting.lock() {
            let asked = Asked::now(method);
            waiting.insert(id_key(id), Waiting { waiter, asked });
        }
        let sent = self.send(request(id, method, params)).await;
        if sent.is_err() {
            self.take_waiting(id);
        }
        sent
    }

    /// Forgets the request `id`, and returns who waited for it.
    pub(super) fn take_waiting(&self, id: &Value) -> Option<Waiting> {
        self.waiting.lock().ok()?.remove(&id_key(id))
    }

    /// Forgets every request, and returns the keys of those of the agent's.
    pub(super) fn abandon_waiting(&self) -> Vec<String> {
        self.waiting
            .lock()
            .map(|mut waiting| {
                waiting
                    .drain()
                    .filter(|(_, waiting)| matches!(waiting.waiter, Waiter::Agent))
                    .map(|(key, _)| key)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Ends the server's session, for `reason`.
    pub(super) async fn close(&self, reason: &str) {
        self.upstream.close().await;
        if self.mark_down() {
            self.log.closed(reason);
        }
    }
}

/// Returns what a server says to `initialize`, once it was told the rest.
async fn shake_hands(
    upstream: &dyn Upstream,
    incoming: &mut mpsc::Receiver<Value>,
    params: &Value,
    log: &ConnectionLog,
) -> Result<Value, AskError> {
    let answer = initialize(upstream, incoming, params, log);
    let said = tokio::time::timeout(OPEN_TIMEOUT, answer)
        .await
        .map_err(|_| AskError::NoAnswer)??;
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    log.outbound(&initialized);
    upstream
        .send(&frame_of(initialized), &RequestContext::default())
        .await?;
    Ok(said)
}

/// Sends `initialize`, and returns the result the server answers with.
async fn initialize(
    upstream: &dyn Upstream,
    incoming: &mut mpsc::Receiver<Value>,
    params: &Value,
    log: &ConnectionLog,
) -> Result<Value, AskError> {
    let id = json!(HANDSHAKE_ID);
    let message = request(&id, "initialize", params);
    log.outbound(&message);
    let asked = Asked::now("initialize");
    upstream
        .send(&frame_of(message), &RequestContext::default())
        .await?;
    while let Some(message) = incoming.recv().await {
        if kind(&message) == Kind::Response(id.clone()) {
            log.inbound(&message, Some(&asked));
            return result_of(&message, "it refused the handshake");
        }
    }
    Err(AskError::Ended)
}

/// Returns the result of `response`, or its error's message, or `otherwise`.
pub(super) fn result_of(response: &Value, otherwise: &str) -> Result<Value, AskError> {
    match response.get("error") {
        Some(error) => Err(AskError::Refused(
            error["message"].as_str().unwrap_or(otherwise).to_owned(),
        )),
        None => Ok(response.get("result").cloned().unwrap_or(Value::Null)),
    }
}
