//! The check that a silent server is still there.

use std::time::Duration;

use rmcp::model::{ClientRequest, RequestNoParam};
use rmcp::{Peer, RoleClient, ServiceError};
use tokio_util::sync::CancellationToken;

use super::status::Status;
use crate::event::ConnectionState;
use crate::transport::Heard;

/// Pings a server that has been silent, and fails the session it left.
///
/// A server that went away without closing its transport would otherwise
/// read as connected until the next request failed.
pub(super) struct Keepalive {
    pub(super) peer: Peer<RoleClient>,
    pub(super) heard: Heard,
    /// How long the server may be silent, and how long a ping may take.
    pub(super) interval: Duration,
    pub(super) status: Status,
    pub(super) cancel: CancellationToken,
}

impl Keepalive {
    /// Checks the server until it stops answering or the session ends.
    pub(super) async fn run(self) {
        loop {
            tokio::select! {
                () = self.silence() => {}
                () = self.cancel.cancelled() => return,
            }
            let ping = self
                .peer
                .send_request(ClientRequest::PingRequest(RequestNoParam::default()));
            let answered = tokio::select! {
                answered = tokio::time::timeout(self.interval, ping) => answered,
                () = self.cancel.cancelled() => return,
            };
            match answered {
                // Any answer, even an error, shows the server is there.
                Ok(Ok(_) | Err(ServiceError::McpError(_))) => {}
                // The session's wait task reports a closed transport.
                Ok(Err(_)) => return,
                Err(_) => {
                    self.give_up();
                    return;
                }
            }
        }
    }

    /// Completes once the server was silent for the interval.
    ///
    /// A server that still owes an answer is working, not silent.
    async fn silence(&self) {
        loop {
            let quiet = self.heard.since();
            if quiet >= self.interval && !self.heard.awaiting_server() {
                return;
            }
            let wait = self.interval.saturating_sub(quiet).max(self.interval / 4);
            tokio::time::sleep(wait).await;
        }
    }

    /// Fails the session, and says why before its transport closes.
    fn give_up(&self) {
        self.status.change(
            ConnectionState::Failed,
            Some(format!(
                "the server stopped answering: no reply to ping within {:?}",
                self.interval
            )),
        );
        self.cancel.cancel();
    }
}
