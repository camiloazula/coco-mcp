//! The state a session is in, and who hears that it changed.

use tokio::sync::watch;

use crate::event::{ConnectionState, EventKind, EventSink};

/// The state of one connection, told to its watchers and its event log.
#[derive(Debug, Clone)]
pub(super) struct Status {
    state: watch::Sender<ConnectionState>,
    pub(super) sink: EventSink,
}

impl Status {
    /// Creates the state of a connection about to be opened.
    pub(super) fn new(sink: EventSink) -> Self {
        let (state, _) = watch::channel(ConnectionState::Connecting);
        Self { state, sink }
    }

    /// Returns the state now.
    pub(super) fn current(&self) -> ConnectionState {
        *self.state.borrow()
    }

    /// Returns a receiver that hears each change.
    pub(super) fn watch(&self) -> watch::Receiver<ConnectionState> {
        self.state.subscribe()
    }

    /// Moves to `state` and writes it to the event log with `detail`.
    pub(super) fn change(&self, state: ConnectionState, detail: Option<String>) {
        self.state.send_replace(state);
        self.sink.emit(EventKind::StateChange { state, detail });
    }
}
