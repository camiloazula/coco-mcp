//! What a session is opened with.

use std::time::Duration;

use crate::event::EventSink;
use crate::handler::ServerRequestPolicy;
use crate::spec::ProtocolMode;
use crate::transport::TransportOptions;

/// Tunables for [`Session::connect`](super::Session::connect).
#[derive(Debug, Clone)]
pub struct SessionOptions {
    /// How server-initiated requests are answered.
    pub policy: ServerRequestPolicy,
    /// Unread events kept per subscriber before it starts lagging.
    pub event_capacity: usize,
    /// Name reported to the server.
    pub client_name: String,
    /// Version reported to the server.
    pub client_version: String,
    /// Which protocol era to connect in.
    pub protocol: ProtocolMode,
    /// Upper bound for a single request; `None` waits forever.
    pub request_timeout: Option<Duration>,
    /// How long the server may stay silent before a `ping` checks it.
    ///
    /// Only a server with nothing of ours in hand is checked. A ping
    /// unanswered for as long again fails the session. `None` never pings.
    /// A modern session never pings either: 2026-07-28 has no `ping`.
    pub keepalive: Option<Duration>,
    /// Transport-level options (auth header for HTTP).
    pub transport: TransportOptions,
    /// The sink a caller subscribed to before connecting.
    ///
    /// It hears the `Connecting` state and how the session started. `None`
    /// creates one with `event_capacity`.
    pub sink: Option<EventSink>,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            policy: ServerRequestPolicy::default(),
            event_capacity: 4096,
            client_name: "coco-mcp".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            protocol: ProtocolMode::default(),
            request_timeout: Some(Duration::from_secs(60)),
            keepalive: Some(Duration::from_secs(30)),
            transport: TransportOptions::default(),
            sink: None,
        }
    }
}

impl SessionOptions {
    /// Returns the session's sink, created when the caller gave none.
    pub(super) fn event_sink(&mut self) -> EventSink {
        let capacity = self.event_capacity;
        self.sink
            .get_or_insert_with(|| EventSink::new(capacity))
            .clone()
    }
}
