//! The handle that follows and stops one request.

use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// Follows and stops one request while it runs.
///
/// [`Self::cancel`] tells the server with `notifications/cancelled` and ends
/// the call with [`Error::Cancelled`](crate::Error::Cancelled).
/// [`Self::progress_token`] names the `notifications/progress` that belong
/// to it.
#[derive(Debug, Clone, Default)]
pub struct RequestControl {
    cancel: CancellationToken,
    progress_token: Arc<Mutex<Option<Value>>>,
}

impl RequestControl {
    /// Creates a control for one new request.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the request; does nothing once it has finished.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// Whether [`Self::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Returns the progress token the request went out with, once it is sent.
    ///
    /// It is as it appears in
    /// [`EventKind::Progress`](crate::EventKind::Progress). A request that
    /// went through rounds of input carries a new token each round, and this
    /// is the latest.
    pub fn progress_token(&self) -> Option<Value> {
        self.progress_token
            .lock()
            .ok()
            .and_then(|token| token.clone())
    }

    /// Completes once [`Self::cancel`] is called.
    pub(super) async fn cancelled(&self) {
        self.cancel.cancelled().await;
    }

    /// Returns the token that [`Self::cancel`] cancels.
    pub(super) fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }

    /// Keeps the token the latest round went out with.
    pub(super) fn set_progress_token(&self, token: Value) {
        if let Ok(mut slot) = self.progress_token.lock() {
            *slot = Some(token);
        }
    }
}
