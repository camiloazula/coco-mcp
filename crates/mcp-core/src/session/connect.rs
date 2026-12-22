//! Opening a session: the transport, the start of the protocol, the tasks.

use std::sync::Mutex;
use std::time::Duration;

use rmcp::RoleClient;
use rmcp::model::Implementation;
use rmcp::service::{
    ClientInitializeError, ClientLifecycleMode, QuitReason, RunningService,
    serve_client_with_lifecycle_and_ct,
};
use rmcp::transport::Transport;
use serde_json::Value;
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;

use super::keepalive::Keepalive;
use super::requests::Requests;
use super::status::Status;
use super::{Connection, SessionOptions};
use crate::event::ConnectionState;
use crate::handler::CocoClient;
use crate::lifecycle::{self, Era};
use crate::listen::{self, Listener};
use crate::spec::{ProtocolMode, ServerSpec};
use crate::transport::{Heard, TracedTransport};
use crate::{Error, Result};

/// How long a server that did not start may still write to stderr.
const LAST_WORDS: Duration = Duration::from_millis(200);

/// A transport to start a session on, and its server's stderr.
pub(super) struct Opened<T> {
    pub(super) transport: T,
    /// The task that forwards the server's stderr to the event log.
    pub(super) stderr: Option<JoinHandle<()>>,
}

impl<T> Opened<T> {
    /// Wraps a transport whose server has no stderr of ours to read.
    pub(super) fn without_stderr(transport: T) -> Self {
        Self {
            transport,
            stderr: None,
        }
    }
}

/// A session `rmcp` started, before it is wrapped in a [`Connection`].
struct Started {
    service: RunningService<RoleClient, CocoClient>,
    heard: Heard,
    stderr: Option<JoinHandle<()>>,
}

/// Why a start failed, and the stderr task that may still say more.
struct NotStarted {
    error: ClientInitializeError,
    stderr: Option<JoinHandle<()>>,
}

/// What each step of opening one connection needs.
struct Opening {
    mode: ProtocolMode,
    handler: CocoClient,
    status: Status,
    cancel: CancellationToken,
}

/// Opens a connection over the transports `open` builds.
///
/// It asks for a second one when an Auto connect falls back to the
/// handshake. `open` returns `None` when it has no more.
pub(super) async fn connect<F, T>(
    spec: ServerSpec,
    mut open: F,
    mut options: SessionOptions,
) -> Result<Connection>
where
    F: FnMut() -> Option<Result<Opened<T>>>,
    T: Transport<RoleClient> + 'static,
{
    let opened =
        open().ok_or_else(|| Error::Transport("no transport to connect over".into()))??;
    let sink = options.event_sink();
    let opening = Opening {
        mode: options.protocol,
        handler: CocoClient::new(
            sink.clone(),
            options.policy,
            Implementation::new(options.client_name, options.client_version),
        ),
        status: Status::new(sink),
        cancel: CancellationToken::new(),
    };
    opening
        .status
        .change(ConnectionState::Connecting, Some(spec.label()));
    let mut started = opening
        .start(opened, lifecycle::lifecycle(opening.mode))
        .await;
    if opening.mode == ProtocolMode::Auto
        && let Err(failed) = &started
        && lifecycle::falls_back(&failed.error)
        && let Some(reopened) = open()
    {
        started = opening.start_again(reopened, &failed.error).await?;
    }
    match started {
        Ok(started) => {
            Ok(opening.finish(spec, started, options.request_timeout, options.keepalive))
        }
        Err(failed) => Err(opening.refuse(*failed).await),
    }
}

impl Opening {
    /// Starts a session over `opened` the way `lifecycle` says.
    async fn start<T>(
        &self,
        opened: Opened<T>,
        lifecycle: ClientLifecycleMode,
    ) -> std::result::Result<Started, Box<NotStarted>>
    where
        T: Transport<RoleClient> + 'static,
    {
        let traced = TracedTransport::new(opened.transport, self.status.sink.clone());
        let heard = traced.heard();
        let (handler, cancel) = (self.handler.clone(), self.cancel.clone());
        match serve_client_with_lifecycle_and_ct(handler, traced, lifecycle, cancel).await {
            Ok(service) => Ok(Started {
                service,
                heard,
                stderr: opened.stderr,
            }),
            Err(error) => Err(Box::new(NotStarted {
                error,
                stderr: opened.stderr,
            })),
        }
    }

    /// Starts over with the `initialize` handshake after `error`.
    ///
    /// It fails outright when the second transport cannot be opened.
    async fn start_again<T>(
        &self,
        reopened: Result<Opened<T>>,
        error: &ClientInitializeError,
    ) -> Result<std::result::Result<Started, Box<NotStarted>>>
    where
        T: Transport<RoleClient> + 'static,
    {
        let why = lifecycle::describe(error, self.mode);
        match reopened {
            Ok(opened) => {
                self.status.change(
                    ConnectionState::Connecting,
                    Some(format!("{why}; connecting with the initialize handshake")),
                );
                Ok(self.start(opened, ClientLifecycleMode::Initialize).await)
            }
            Err(error) => {
                let detail = format!("{why}; the handshake could not start: {error}");
                self.status
                    .change(ConnectionState::Failed, Some(detail.clone()));
                Err(Error::Initialize(detail))
            }
        }
    }

    /// Fails the connection, and returns the error the caller gets.
    async fn refuse(&self, failed: NotStarted) -> Error {
        let NotStarted { error, stderr } = failed;
        let detail = lifecycle::describe(&error, self.mode);
        // A `401`, a `403` for a scope the token lacks, or a login the client
        // does not have yet.
        let auth = match error.auth_challenge() {
            Some(header) => Some(crate::error::challenge(header)),
            None => error.is_authorization_required().then_some(None),
        };
        self.status
            .change(ConnectionState::Failed, Some(detail.clone()));
        if let Some(task) = stderr {
            // The reason for the failure may be in what the child flushes last.
            let _ = tokio::time::timeout(LAST_WORDS, task).await;
        }
        // Only a server that could not be reached is a transport error. One
        // that answered the start badly, or went away during it, was there
        // and did not start.
        match auth {
            Some(challenge) => Error::AuthRequired { challenge },
            None if lifecycle::reached(&error) => Error::Initialize(detail),
            None => Error::Transport(detail),
        }
    }

    /// Wraps a started session, and spawns the tasks that watch it.
    fn finish(
        self,
        spec: ServerSpec,
        started: Started,
        request_timeout: Option<Duration>,
        keepalive: Option<Duration>,
    ) -> Connection {
        let Started {
            service,
            heard,
            stderr,
        } = started;
        let peer = service.peer().clone();
        let info = peer.peer_info();
        let era = info
            .as_ref()
            .map_or(Era::Legacy, |info| Era::of(info.protocol_version.as_str()));
        // A modern server announces changes only on a stream the client opens.
        let listener = (era == Era::Modern).then(|| {
            let capabilities = info
                .and_then(|info| serde_json::to_value(&info.capabilities).ok())
                .unwrap_or(Value::Null);
            Listener::spawn(
                peer.clone(),
                listen::list_filter(&capabilities),
                self.status.sink.clone(),
                self.cancel.clone(),
            )
        });
        self.status.change(ConnectionState::Connected, None);
        // 2026-07-28 has no `ping`; a stdio server that exits still ends the
        // session through the wait task.
        let keepalive_task = keepalive
            .filter(|_| era == Era::Legacy)
            .map(|interval| Keepalive {
                peer: peer.clone(),
                heard: heard.clone(),
                interval,
                status: self.status.clone(),
                cancel: self.cancel.clone(),
            })
            .map(|keepalive| tokio::spawn(keepalive.run()));
        Connection {
            spec,
            _wait_task: tokio::spawn(watch_end(service, self.status.clone())),
            status: self.status,
            cancel: self.cancel,
            requests: Requests {
                peer,
                era,
                handler: self.handler,
                log_level: Mutex::new(None),
                timeout: request_timeout,
                heard,
            },
            listener,
            stderr_task: stderr,
            keepalive_task,
        }
    }
}

/// Waits for the session to end, and says how it did.
async fn watch_end(service: RunningService<RoleClient, CocoClient>, status: Status) {
    let (state, detail) = how_it_ended(service.waiting().await);
    // A keepalive that gave up has already said why the session ended;
    // closing the transport afterwards is not news.
    if status.current() != ConnectionState::Failed {
        status.change(state, Some(detail));
    }
}

/// Returns the state an ended session is left in, and why it ended.
///
/// Only a session we cancelled ends quietly. One the server or its transport
/// ended is a failure, and says so.
fn how_it_ended(reason: std::result::Result<QuitReason, JoinError>) -> (ConnectionState, String) {
    match reason {
        Ok(QuitReason::Cancelled) => (
            ConnectionState::Disconnected,
            "closed by the client".to_owned(),
        ),
        Ok(QuitReason::Closed) => (
            ConnectionState::Failed,
            "the server ended the session".to_owned(),
        ),
        Ok(QuitReason::JoinError(error)) => (
            ConnectionState::Failed,
            format!("the session stopped: {error}"),
        ),
        Ok(other) => (
            ConnectionState::Failed,
            format!("the session ended: {other:?}"),
        ),
        Err(error) => (ConnectionState::Failed, error.to_string()),
    }
}
