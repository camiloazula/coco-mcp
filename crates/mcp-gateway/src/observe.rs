//! What the gateway reports about the traffic it relays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use mcp_core::EventKind;
use serde_json::Value;

use crate::Direction;
use crate::frame::{Kind, kind};
use crate::upstream::StderrSink;

/// Who the agent says it is, from its `initialize` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    /// `clientInfo.name`.
    pub name: String,
    /// `clientInfo.version`, when it gave one.
    pub version: Option<String>,
}

/// One message that went by.
#[derive(Debug, Clone, Copy)]
pub struct Traffic<'a> {
    /// [`Direction::Outbound`] from the agent to the server,
    /// [`Direction::Inbound`] the other way.
    pub direction: Direction,
    /// The message, as it was.
    pub frame: &'a Value,
    /// For a response, the method of the request it answers.
    pub method: Option<&'a str>,
    /// For a response, the time since its request went by.
    pub elapsed: Option<Duration>,
}

impl Traffic<'_> {
    /// Returns the event the log shows for it.
    ///
    /// `None` for something that is no JSON-RPC message.
    pub fn event(&self) -> Option<EventKind> {
        let direction = self.direction;
        let object = self.frame.as_object()?;
        let params = || object.get("params").cloned();
        let method = || object.get("method")?.as_str().map(str::to_owned);
        match kind(self.frame) {
            Kind::Request(id) => Some(EventKind::Request {
                direction,
                id,
                method: method()?,
                params: params(),
            }),
            Kind::Notification => Some(EventKind::Notification {
                direction,
                method: method()?,
                params: params(),
            }),
            Kind::Response(id) => {
                let answers = self.method.map(str::to_owned);
                match object.get("error") {
                    Some(error) => Some(EventKind::Error {
                        direction,
                        id: Some(id),
                        method: answers,
                        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                        message: error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        data: error.get("data").cloned(),
                        elapsed: self.elapsed,
                    }),
                    None => Some(EventKind::Response {
                        direction,
                        id,
                        method: answers,
                        result: object.get("result").cloned().unwrap_or(Value::Null),
                        elapsed: self.elapsed,
                    }),
                }
            }
            Kind::Other => None,
        }
    }
}

/// Told about every agent connection and every message that goes through it.
///
/// Called from the gateway's tasks, so an implementation does its work quickly
/// and hands anything slow to a channel.
pub trait Observer: Send + Sync + 'static {
    /// Hears that an agent connected to `namespace`; `session` names the
    /// connection.
    fn opened(&self, _namespace: &str, _session: &str) {}

    /// Hears that the agent said who it is.
    fn client(&self, _namespace: &str, _session: &str, _info: ClientInfo) {}

    /// Hears that a message went by, unchanged.
    fn frame(&self, _namespace: &str, _session: &str, _traffic: Traffic<'_>) {}

    /// Hears a line the server process wrote to its stderr.
    fn stderr(&self, _namespace: &str, _session: &str, _line: &str) {}

    /// Hears that the connection ended, and why.
    fn closed(&self, _namespace: &str, _session: &str, _reason: &str) {}
}

/// An observer that ignores everything.
#[derive(Debug, Default, Clone, Copy)]
pub struct Silent;

impl Observer for Silent {}

/// The log of one connection to one server, written through the observer.
#[derive(Clone)]
pub(crate) struct ConnectionLog {
    observer: Arc<dyn Observer>,
    pub(crate) namespace: String,
    session: String,
}

impl ConnectionLog {
    /// Creates the log of `session`'s connection to `namespace`.
    pub(crate) fn new(observer: Arc<dyn Observer>, namespace: &str, session: &str) -> Self {
        Self {
            observer,
            namespace: namespace.to_owned(),
            session: session.to_owned(),
        }
    }

    /// Says that the agent connected.
    pub(crate) fn opened(&self) {
        self.observer.opened(&self.namespace, &self.session);
    }

    /// Says who the agent is.
    pub(crate) fn client(&self, info: ClientInfo) {
        self.observer.client(&self.namespace, &self.session, info);
    }

    /// Records a message on its way to the server.
    pub(crate) fn outbound(&self, frame: &Value) {
        let traffic = Traffic {
            direction: Direction::Outbound,
            frame,
            method: None,
            elapsed: None,
        };
        self.observer.frame(&self.namespace, &self.session, traffic);
    }

    /// Records a message on its way to the agent, and what it `answers`.
    pub(crate) fn inbound(&self, frame: &Value, answers: Option<&Asked>) {
        let traffic = Traffic {
            direction: Direction::Inbound,
            frame,
            method: answers.map(|asked| asked.method.as_str()),
            elapsed: answers.map(|asked| asked.at.elapsed()),
        };
        self.observer.frame(&self.namespace, &self.session, traffic);
    }

    /// Writes a line beside what the server writes to its stderr.
    pub(crate) fn line(&self, line: &str) {
        self.observer.stderr(&self.namespace, &self.session, line);
    }

    /// Returns where to send what the server writes to its stderr.
    pub(crate) fn stderr_sink(&self) -> StderrSink {
        let log = self.clone();
        Arc::new(move |line| log.line(&line))
    }

    /// Says that the connection ended, and why.
    pub(crate) fn closed(&self, reason: &str) {
        self.observer.closed(&self.namespace, &self.session, reason);
    }
}

/// A request that went to a server, until its response comes.
#[derive(Debug)]
pub(crate) struct Asked {
    method: String,
    at: Instant,
}

impl Asked {
    /// Notes a request for `method` that goes out now.
    pub(crate) fn now(method: &str) -> Self {
        Self {
            method: method.to_owned(),
            at: Instant::now(),
        }
    }

    /// Whether the request was for `method`.
    pub(crate) fn is_for(&self, method: &str) -> bool {
        self.method == method
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(direction: Direction, frame: Value, answers: Option<&str>) -> Option<EventKind> {
        Traffic {
            direction,
            frame: &frame,
            method: answers,
            elapsed: Some(Duration::from_millis(7)),
        }
        .event()
    }

    #[test]
    fn traffic_becomes_the_events_the_log_shows() {
        let request =
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"a": 1}});
        assert!(matches!(
            event(Direction::Outbound, request, None),
            Some(EventKind::Request { direction: Direction::Outbound, method, params: Some(_), .. })
                if method == "tools/call"
        ));
        let note = json!({"jsonrpc": "2.0", "method": "notifications/progress"});
        assert!(matches!(
            event(Direction::Inbound, note, None),
            Some(EventKind::Notification { params: None, .. })
        ));
        let result = json!({"jsonrpc": "2.0", "id": 4, "result": {"ok": true}});
        assert!(matches!(
            event(Direction::Inbound, result, Some("tools/call")),
            Some(EventKind::Response { method: Some(method), elapsed: Some(_), .. }) if method == "tools/call"
        ));
        let error = json!({"jsonrpc": "2.0", "id": 4,
            "error": {"code": -32602, "message": "bad", "data": {"x": 1}}});
        assert!(matches!(
            event(Direction::Inbound, error, Some("tools/call")),
            Some(EventKind::Error {
                code: -32602,
                data: Some(_),
                ..
            })
        ));
        assert!(event(Direction::Inbound, json!([1]), None).is_none());
    }
}
