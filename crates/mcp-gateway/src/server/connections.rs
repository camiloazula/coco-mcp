//! The agents connected, and the places for more.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::Response;

use super::responses::rpc_error;
use crate::relay::Session;
use crate::rpc::{INTERNAL_ERROR, INVALID_REQUEST};

/// Every agent connection, by its session id.
pub(super) struct Connections {
    /// How many agents one server takes at once.
    limit: usize,
    sessions: Mutex<HashMap<String, Arc<dyn Session>>>,
    /// Connections being opened, by server.
    ///
    /// They count too, so the limit holds for agents that arrive together.
    opening: Mutex<HashMap<String, usize>>,
}

/// A place among one server's agents, held while a connection is opened.
pub(super) struct Reservation<'a> {
    connections: &'a Connections,
    namespace: String,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if let Ok(mut opening) = self.connections.opening.lock()
            && let Some(pending) = opening.get_mut(&self.namespace)
        {
            *pending = pending.saturating_sub(1);
        }
    }
}

impl Connections {
    /// Creates an empty set that lets `limit` agents into each server.
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            sessions: Mutex::new(HashMap::new()),
            opening: Mutex::new(HashMap::new()),
        }
    }

    /// Reserves a place at `namespace`, or returns the answer that refuses it.
    ///
    /// What is open and what is being opened is counted in one step.
    pub(super) fn reserve(&self, namespace: &str) -> Result<Reservation<'_>, Box<Response>> {
        let (Ok(sessions), Ok(mut opening)) = (self.sessions.lock(), self.opening.lock()) else {
            return Err(Box::new(rpc_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                INTERNAL_ERROR,
                "The gateway is in an unusable state",
            )));
        };
        let open = sessions
            .values()
            .filter(|session| session.namespace() == namespace && !session.is_closed())
            .count();
        let pending = opening.entry(namespace.to_owned()).or_insert(0);
        if open + *pending >= self.limit {
            return Err(Box::new(rpc_error(
                StatusCode::TOO_MANY_REQUESTS,
                INVALID_REQUEST,
                "Too many agents are connected to this server",
            )));
        }
        *pending += 1;
        Ok(Reservation {
            connections: self,
            namespace: namespace.to_owned(),
        })
    }

    /// Adds an open connection.
    pub(super) fn add(&self, session: Arc<dyn Session>) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(session.id().to_owned(), session);
        }
    }

    /// Returns the open connection `id`, if it is one to `namespace`.
    pub(super) fn get(&self, id: &str, namespace: &str) -> Option<Arc<dyn Session>> {
        let session = self.sessions.lock().ok()?.get(id).cloned()?;
        (session.namespace() == namespace && !session.is_closed()).then_some(session)
    }

    /// Returns the connections `is_wanted` picks.
    pub(super) fn matching(
        &self,
        is_wanted: impl Fn(&dyn Session) -> bool,
    ) -> Vec<Arc<dyn Session>> {
        self.sessions
            .lock()
            .map(|sessions| {
                sessions
                    .values()
                    .filter(|session| is_wanted(&***session))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns the connections that have not ended.
    pub(super) fn open(&self) -> Vec<Arc<dyn Session>> {
        self.matching(|session| !session.is_closed())
    }

    /// Closes what nobody used for `idle`, and forgets what ended before.
    pub(super) async fn sweep(&self, idle: Duration) {
        let ended = self.matching(|session| session.is_closed());
        for session in self.open() {
            if session.is_idle(idle) {
                session.close("the agent was idle for too long").await;
            }
        }
        if let Ok(mut sessions) = self.sessions.lock() {
            for session in ended {
                sessions.remove(session.id());
            }
        }
    }
}
