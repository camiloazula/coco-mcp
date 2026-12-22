//! Sending the requests of one session, and waiting for their answers.

use std::sync::Mutex;
use std::time::Duration;

use futures::future::try_join_all;
use rmcp::model::{
    CancelledNotificationParam, ClientRequest, InputRequest, InputRequiredResult, InputResponses,
    RequestMetaObject, ServerResult,
};
// Logging is deprecated by SEP-2577 but still what servers implement.
#[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
use rmcp::model::LoggingLevel;
use rmcp::service::PeerRequestOptions;
use rmcp::{Peer, RoleClient, ServiceError};
use serde_json::Value;

use super::RequestControl;
use crate::handler::{CocoClient, input_request_kind};
use crate::lifecycle::Era;
use crate::transport::Heard;
use crate::{Error, Result};

/// Rounds of `input_required` one request goes through before it is given up.
pub const MAX_INPUT_ROUNDS: usize = 10;

/// What one round of input gives the next: the answers, and the server's state.
type Round = (Option<InputResponses>, Option<String>);

/// What sends the requests of one session.
#[derive(Debug)]
pub(super) struct Requests {
    pub(super) peer: Peer<RoleClient>,
    pub(super) era: Era,
    /// Answers the input requests of a round trip.
    ///
    /// It answers them as it answers a legacy server's own requests.
    pub(super) handler: CocoClient,
    /// The log level a modern session sends with every request.
    pub(super) log_level: Mutex<Option<String>>,
    /// The longest one request may take; `None` waits forever.
    pub(super) timeout: Option<Duration>,
    /// The transport's record of what the server still owes an answer to.
    ///
    /// A request given up on is struck from it (see [`Self::send`]).
    pub(super) heard: Heard,
}

impl Requests {
    /// Returns what the server said about itself, as JSON.
    pub(super) fn server_info(&self) -> Option<Value> {
        self.peer
            .peer_info()
            .and_then(|info| serde_json::to_value(&*info).ok())
    }

    /// Whether the server declared the capability called `name`.
    pub(super) fn has_capability(&self, name: &str) -> bool {
        self.server_info()
            .and_then(|info| info.get("capabilities")?.get(name).cloned())
            .is_some_and(|capability| !capability.is_null())
    }

    /// Waits for `answer`, no longer than one request may take.
    pub(super) async fn timed<F, T>(&self, answer: F) -> Result<T>
    where
        F: Future<Output = std::result::Result<T, ServiceError>>,
    {
        match self.timeout {
            Some(limit) => match tokio::time::timeout(limit, answer).await {
                Ok(answer) => answer.map_err(Error::from),
                Err(_) => Err(Error::Timeout(limit)),
            },
            None => answer.await.map_err(Error::from),
        }
    }

    /// Returns what every request of this session carries besides its params.
    ///
    /// On a modern session it is the log level last chosen: 2026-07-28 sends
    /// it in each request's `_meta` rather than with `logging/setLevel`.
    #[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
    fn options(&self) -> PeerRequestOptions {
        let level = self
            .log_level
            .lock()
            .ok()
            .and_then(|level| level.clone())
            .filter(|_| self.era == Era::Modern)
            .and_then(|level| serde_json::from_value::<LoggingLevel>(Value::String(level)).ok());
        match level {
            Some(level) => {
                let mut meta = RequestMetaObject::new();
                meta.set_log_level(level);
                PeerRequestOptions::no_options().with_meta(meta)
            }
            None => PeerRequestOptions::no_options(),
        }
    }

    /// Sends one request and waits for its answer.
    ///
    /// Cancelling `control`, or running past the request timeout, tells the
    /// server with `notifications/cancelled`. It is not left working on a
    /// request nobody waits for.
    pub(super) async fn send(
        &self,
        request: ClientRequest,
        control: &RequestControl,
    ) -> Result<ServerResult> {
        if control.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let handle = self
            .peer
            .send_cancellable_request(request, self.options())
            .await?;
        control.set_progress_token(
            serde_json::to_value(&handle.progress_token).unwrap_or(Value::Null),
        );
        let id = handle.id.clone();
        let expired = async {
            match self.timeout {
                Some(limit) => tokio::time::sleep(limit).await,
                None => std::future::pending().await,
            }
        };
        let (error, reason) = tokio::select! {
            answer = handle.await_response() => return answer.map_err(Error::from),
            () = control.cancelled() => (Error::Cancelled, "cancelled by the client"),
            () = expired => {
                (Error::Timeout(self.timeout.unwrap_or_default()), "request timed out")
            }
        };
        // The server may still answer, but nobody waits: without this the
        // keepalive would take the open entry as work in hand and never ping.
        if let Ok(id) = serde_json::to_value(&id) {
            self.heard.forget(&id.to_string());
        }
        let _ = self
            .peer
            .notify_cancelled(CancelledNotificationParam::new(
                Some(id),
                Some(reason.to_owned()),
            ))
            .await;
        Err(error)
    }

    /// Sends the request `make` builds, and returns what `pick` takes of the answer.
    ///
    /// A 2026-07-28 server may answer `input_required` instead. Each input
    /// request it names is answered through the handler, as a legacy
    /// server's own request is. The request is then sent again with a new
    /// id, the answers, and the server's state as it sent it. After
    /// [`MAX_INPUT_ROUNDS`] rounds the request is given up. The request
    /// timeout applies to each round, not to the time a person takes to
    /// answer.
    pub(super) async fn send_with_input<T>(
        &self,
        make: impl Fn(Option<InputResponses>, Option<String>) -> ClientRequest,
        control: &RequestControl,
        pick: fn(ServerResult) -> Option<T>,
    ) -> Result<T> {
        let (mut responses, mut state) = (None, None);
        for round in 0..MAX_INPUT_ROUNDS {
            let request = make(responses.take(), state.take());
            match self.send(request, control).await? {
                ServerResult::InputRequiredResult(asked) => {
                    (responses, state) = self.answer_input(asked, round, control).await?;
                }
                answer => return pick(answer).ok_or_else(unexpected_response),
            }
        }
        Err(Error::InputRounds(MAX_INPUT_ROUNDS))
    }

    /// Returns the answers to one `input_required` result, and the state to echo.
    async fn answer_input(
        &self,
        asked: InputRequiredResult,
        round: usize,
        control: &RequestControl,
    ) -> Result<Round> {
        let requests = asked.input_requests.unwrap_or_default();
        if requests.is_empty() {
            if asked.request_state.is_none() {
                return Err(Error::Transport(
                    "the server asked for input without saying what".into(),
                ));
            }
            // Only state to carry: the server is not done yet. Wait a little,
            // longer each round, before asking again.
            let wait = Duration::from_millis((50u64 << round.min(3)).min(250));
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = control.cancelled() => return Err(Error::Cancelled),
            }
            return Ok((None, asked.request_state));
        }
        let answers = requests
            .into_iter()
            .map(|(key, request)| self.answer_one(key, request, control));
        let answers = try_join_all(answers).await?;
        if control.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok((Some(answers.into_iter().collect()), asked.request_state))
    }

    /// Returns the handler's answer to one input request, under its key.
    async fn answer_one(
        &self,
        key: String,
        request: InputRequest,
        control: &RequestControl,
    ) -> Result<(String, Value)> {
        let kind = input_request_kind(&serde_json::to_value(&request)?).map_err(Error::Refused)?;
        let answer = self
            .handler
            .answer(Value::String(key.clone()), kind, control.cancellation())
            .await
            .map_err(|error| Error::Refused(error.message.into_owned()))?;
        Ok((key, answer))
    }
}

/// Returns the error of an answer that is of another request's type.
pub(super) fn unexpected_response() -> Error {
    Error::Transport("unexpected response".into())
}
