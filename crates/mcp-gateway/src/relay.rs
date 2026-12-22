//! One agent's connection to one server.
//!
//! What the agent posts goes to the server, and what the server says comes back
//! to the right place.
//!
//! A response goes to the request it answers. What the server says on its own
//! (a notification, a request for sampling) is not an answer to anything. It
//! goes to the stream the agent opened for it, else to the latest request still
//! waiting, else it is kept until a stream opens.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::frame::{Kind, id_key, kind};
use crate::observe::{Asked, ConnectionLog};
use crate::streams::Streams;
use crate::upstream::{Frame, Opened, RequestContext, Upstream, UpstreamError};

/// What the server side holds for one agent's connection.
///
/// The connection is to one server or to all of them.
#[async_trait]
pub(crate) trait Session: Send + Sync {
    /// Returns the name of the connection.
    fn id(&self) -> &str;
    /// Returns the server it reaches; empty for the root.
    fn namespace(&self) -> &str;
    /// Whether the connection is over.
    fn is_closed(&self) -> bool;
    /// Whether nobody has used it for `limit`.
    fn is_idle(&self, limit: Duration) -> bool;
    /// Takes what the agent posted.
    async fn post(&self, frame: Frame, context: &RequestContext) -> Result<Posted, UpstreamError>;
    /// Opens the agent's stream. `None` when one is open already.
    fn listen(&self) -> Option<mpsc::Receiver<Value>>;
    /// Ends the connection, for `reason`.
    async fn close(&self, reason: &str);
}

/// What posting a message came to.
#[derive(Debug)]
pub(crate) enum Posted {
    /// Nothing is owed back: a notification, or an answer to the server.
    Accepted,
    /// A request: the messages for it, ending with its response.
    Stream(mpsc::Receiver<Value>),
}

/// An agent's connection to one server.
pub(crate) struct Relay {
    id: String,
    log: ConnectionLog,
    upstream: Arc<dyn Upstream>,
    streams: Streams,
    /// The requests sent and not yet answered, by id.
    asked: Mutex<HashMap<String, Asked>>,
    ended: CancellationToken,
}

impl Relay {
    /// Starts relaying over `opened`.
    pub(crate) fn start(id: String, opened: Opened, log: ConnectionLog) -> Arc<Self> {
        let Opened { upstream, incoming } = opened;
        let relay = Arc::new(Self {
            id,
            log,
            upstream,
            streams: Streams::new(),
            asked: Mutex::new(HashMap::new()),
            ended: CancellationToken::new(),
        });
        tokio::spawn(relay.clone().pump(incoming));
        relay
    }

    /// Notes a request that goes out, and returns the messages for it.
    fn register(&self, key: &str, message: &Value) -> mpsc::Receiver<Value> {
        let method = message["method"].as_str().unwrap_or_default();
        if let Ok(mut asked) = self.asked.lock() {
            asked.insert(key.to_owned(), Asked::now(method));
        }
        self.streams.register(key)
    }

    /// Forgets the request `key`, and returns what was asked.
    fn take_asked(&self, key: &str) -> Option<Asked> {
        self.asked.lock().ok()?.remove(key)
    }

    /// Reads what the server says until it stops, and gives each its place.
    async fn pump(self: Arc<Self>, mut incoming: mpsc::Receiver<Value>) {
        loop {
            let message = tokio::select! {
                () = self.ended.cancelled() => return,
                message = incoming.recv() => message,
            };
            let Some(message) = message else {
                break;
            };
            self.place(message).await;
        }
        self.close("the server ended the session").await;
    }

    /// Gives one message of the server's to the stream it belongs on.
    async fn place(&self, message: Value) {
        let key = match kind(&message) {
            Kind::Response(id) => Some(id_key(&id)),
            _ => None,
        };
        let asked = key.as_deref().and_then(|key| self.take_asked(key));
        self.log.inbound(&message, asked.as_ref());
        // What answers nothing that waits is a notification, a request to the
        // agent, or a response nobody is waiting for.
        let unplaced = match key {
            Some(key) => self.streams.answer(&key, message).await,
            None => Some(message),
        };
        if let Some(message) = unplaced {
            self.streams.unsolicited(message).await;
        }
    }
}

#[async_trait]
impl Session for Relay {
    fn id(&self) -> &str {
        &self.id
    }

    fn namespace(&self) -> &str {
        &self.log.namespace
    }

    fn is_closed(&self) -> bool {
        self.ended.is_cancelled()
    }

    fn is_idle(&self, limit: Duration) -> bool {
        self.streams.is_idle(limit)
    }

    async fn post(&self, frame: Frame, context: &RequestContext) -> Result<Posted, UpstreamError> {
        if self.is_closed() {
            return Err(UpstreamError::Closed);
        }
        self.streams.touch();
        let waiting = match kind(&frame.value) {
            Kind::Request(id) => {
                let key = id_key(&id);
                let messages = self.register(&key, &frame.value);
                Some((key, messages))
            }
            _ => None,
        };
        self.log.outbound(&frame.value);
        if let Err(error) = self.upstream.send(&frame, context).await {
            if let Some((key, _)) = &waiting {
                self.take_asked(key);
                self.streams.forget(key);
            }
            return Err(error);
        }
        Ok(match waiting {
            Some((_, messages)) => Posted::Stream(messages),
            None => Posted::Accepted,
        })
    }

    fn listen(&self) -> Option<mpsc::Receiver<Value>> {
        self.streams.listen()
    }

    async fn close(&self, reason: &str) {
        if self.is_closed() {
            return;
        }
        self.ended.cancel();
        self.upstream.close().await;
        self.streams.clear();
        self.log.closed(reason);
    }
}
