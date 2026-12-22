//! A live connection to one MCP server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use rmcp::RoleClient;
use rmcp::model::{
    ArgumentInfo, CallToolRequest, CallToolRequestParams, ClientRequest, CompleteRequest,
    CompleteRequestParams, GetPromptRequest, GetPromptRequestParams, ReadResourceRequest,
    ReadResourceRequestParams, Reference, ServerResult, SubscribeRequestParams,
    UnsubscribeRequestParams,
};
// Logging is deprecated by SEP-2577 but still what servers implement.
#[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
use rmcp::model::{LoggingLevel, SetLevelRequestParams};
use rmcp::transport::IntoTransport;
use serde_json::{Map, Value};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::event::{ConnectionState, Event, ListKind};
use crate::lifecycle::Era;
use crate::listen::Listener;
use crate::snapshot::Snapshot;
use crate::spec::ServerSpec;
use crate::{Error, Result, transport};

mod connect;
mod control;
mod keepalive;
mod lists;
mod options;
mod outcomes;
mod requests;
mod status;

use connect::Opened;
use requests::{Requests, unexpected_response};
use status::Status;

pub use control::RequestControl;
pub use lists::MAX_LIST_PAGES;
pub use options::SessionOptions;
pub use outcomes::{CallOutcome, Completion, CompletionTarget, PromptOutcome, ResourceOutcome};
pub use requests::MAX_INPUT_ROUNDS;

/// The levels `logging/setLevel` accepts, least severe first.
pub const LOG_LEVELS: [&str; 8] = [
    "debug",
    "info",
    "notice",
    "warning",
    "error",
    "critical",
    "alert",
    "emergency",
];

/// What the handles of one session share.
#[derive(Debug)]
struct Connection {
    spec: ServerSpec,
    status: Status,
    cancel: CancellationToken,
    requests: Requests,
    /// The `subscriptions/listen` stream of a modern session.
    listener: Option<Listener>,
    // Kept so the tasks are aborted when the last handle drops.
    stderr_task: Option<JoinHandle<()>>,
    _wait_task: JoinHandle<()>,
    keepalive_task: Option<JoinHandle<()>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(task) = &self.stderr_task {
            task.abort();
        }
        if let Some(task) = &self.keepalive_task {
            task.abort();
        }
    }
}

/// A handle to a connected server; dropping the last clone closes it.
#[derive(Debug, Clone)]
pub struct Session {
    connection: Arc<Connection>,
}

impl Session {
    /// Connects according to `spec`, in the era `options.protocol` asks for.
    pub async fn connect(spec: ServerSpec, mut options: SessionOptions) -> Result<Self> {
        transport::check_spec(&spec)?;
        let connection = match spec.clone() {
            ServerSpec::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                let sink = options.event_sink();
                let open = move || {
                    let spawned = transport::spawn_stdio(&command, &args, &env, cwd.as_deref());
                    Some(spawned.map(|(transport, stderr)| Opened {
                        transport,
                        stderr:
                            stderr.map(|stderr| transport::forward_stderr(stderr, sink.clone())),
                    }))
                };
                connect::connect(spec, open, options).await?
            }
            ServerSpec::Http { url, headers, .. } => {
                let transport_options = options.transport.clone();
                let open = move || {
                    let built = transport::build_http(&url, &headers, &transport_options);
                    Some(built.map(Opened::without_stderr))
                };
                connect::connect(spec, open, options).await?
            }
        };
        Ok(Self::over(connection))
    }

    /// Connects over an already-built transport, such as an in-process duplex.
    ///
    /// An Auto connect that needs a second transport for the handshake fails
    /// here; see [`Self::connect_with_transports`].
    pub async fn connect_with_transport<T, E, A>(
        spec: ServerSpec,
        transport: T,
        options: SessionOptions,
    ) -> Result<Self>
    where
        T: IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let mut transport = Some(transport);
        Self::connect_with_transports(spec, move || transport.take(), options).await
    }

    /// Connects over the transports `open` builds.
    ///
    /// It asks for a second one when an Auto connect falls back to the
    /// handshake, after `server/discover` found no shared version. `open`
    /// returns `None` when it has no more.
    pub async fn connect_with_transports<F, T, E, A>(
        spec: ServerSpec,
        mut open: F,
        options: SessionOptions,
    ) -> Result<Self>
    where
        F: FnMut() -> Option<T>,
        T: IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let open =
            move || open().map(|transport| Ok(Opened::without_stderr(transport.into_transport())));
        connect::connect(spec, open, options).await.map(Self::over)
    }

    /// Wraps an open connection in its first handle.
    fn over(connection: Connection) -> Self {
        Self {
            connection: Arc::new(connection),
        }
    }

    /// Returns the spec this session was opened with.
    pub fn spec(&self) -> &ServerSpec {
        &self.connection.spec
    }

    /// Returns the era of the protocol version the session agreed on.
    pub fn era(&self) -> Era {
        self.connection.requests.era
    }

    /// Subscribes to the event log.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.connection.status.sink.subscribe()
    }

    /// Returns the connection state now.
    pub fn state(&self) -> ConnectionState {
        self.connection.status.current()
    }

    /// Returns a receiver that hears each change of the connection state.
    pub fn state_watch(&self) -> watch::Receiver<ConnectionState> {
        self.connection.status.watch()
    }

    /// Returns what the server said about itself, as JSON.
    ///
    /// It has `protocolVersion`, `capabilities`, `serverInfo` and
    /// `instructions`, from the `initialize` result or from
    /// `server/discover`, in the same shape.
    pub fn server_info(&self) -> Option<Value> {
        self.connection.requests.server_info()
    }

    /// Lists everything the server advertises.
    ///
    /// Lists whose capability the server did not declare are left empty
    /// rather than queried. A list that fails is left empty too, and named
    /// in [`Snapshot::list_failures`]. Once a list times out, the lists
    /// after it are named there without being requested, so a server that
    /// stopped answering costs one timeout rather than one per list.
    ///
    /// The snapshot itself fails only when the server never said what it is,
    /// or the connection closed.
    pub async fn snapshot(&self) -> Result<Snapshot> {
        lists::snapshot(&self.connection.requests).await
    }

    /// Returns `snapshot` with its lists of `kind` read again.
    ///
    /// It is for a server that announced that they changed. The other lists,
    /// the `initialize` result and the failures of other lists are kept. A
    /// list that fails now is left empty and named, as in
    /// [`Self::snapshot`].
    pub async fn relist(&self, snapshot: &Snapshot, kind: ListKind) -> Result<Snapshot> {
        lists::relist(&self.connection.requests, snapshot, kind).await
    }

    /// Runs a tool on the server.
    ///
    /// `args` must be a JSON object, or `null` for no arguments.
    pub async fn call_tool(&self, name: &str, args: Value) -> Result<CallOutcome> {
        self.call_tool_with(name, args, &RequestControl::new())
            .await
    }

    /// Runs a tool as [`Self::call_tool`], followed and stopped through `control`.
    pub async fn call_tool_with(
        &self,
        name: &str,
        args: Value,
        control: &RequestControl,
    ) -> Result<CallOutcome> {
        let arguments = match args {
            Value::Null => None,
            Value::Object(map) => Some(map),
            other => {
                return Err(Error::InvalidArguments(format!(
                    "expected a JSON object, got {}",
                    type_name(&other)
                )));
            }
        };
        let mut params = CallToolRequestParams::new(name.to_owned());
        params.arguments = arguments;
        let started = Instant::now();
        let make = |responses, state| {
            let mut params = params.clone();
            params.input_responses = responses;
            params.request_state = state;
            ClientRequest::CallToolRequest(CallToolRequest::new(params))
        };
        let result = self
            .connection
            .requests
            .send_with_input(make, control, |answer| match answer {
                ServerResult::CallToolResult(result) => Some(result),
                _ => None,
            })
            .await?;
        let elapsed = started.elapsed();
        let raw = serde_json::to_value(&result)?;
        Ok(CallOutcome {
            content: raw
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            is_error: raw.get("isError").and_then(Value::as_bool).unwrap_or(false),
            elapsed,
            raw,
        })
    }

    /// Reads a resource by URI.
    ///
    /// It always asks the server, so a subscribed resource that changed reads
    /// as it is now.
    pub async fn read_resource(&self, uri: &str) -> Result<ResourceOutcome> {
        self.read_resource_with(uri, &RequestControl::new()).await
    }

    /// Reads as [`Self::read_resource`], followed and stopped through `control`.
    pub async fn read_resource_with(
        &self,
        uri: &str,
        control: &RequestControl,
    ) -> Result<ResourceOutcome> {
        let started = Instant::now();
        let make = |responses, state| {
            let mut params = ReadResourceRequestParams::new(uri.to_owned());
            params.input_responses = responses;
            params.request_state = state;
            ClientRequest::ReadResourceRequest(ReadResourceRequest::new(params))
        };
        let result = self
            .connection
            .requests
            .send_with_input(make, control, |answer| match answer {
                ServerResult::ReadResourceResult(result) => Some(result),
                _ => None,
            })
            .await?;
        let elapsed = started.elapsed();
        let raw = serde_json::to_value(&result)?;
        Ok(ResourceOutcome {
            contents: raw
                .get("contents")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            elapsed,
            raw,
        })
    }

    /// Gets a prompt with string arguments.
    pub async fn get_prompt(&self, name: &str, args: Map<String, Value>) -> Result<PromptOutcome> {
        self.get_prompt_with(name, args, &RequestControl::new())
            .await
    }

    /// Gets a prompt as [`Self::get_prompt`], followed and stopped through `control`.
    pub async fn get_prompt_with(
        &self,
        name: &str,
        args: Map<String, Value>,
        control: &RequestControl,
    ) -> Result<PromptOutcome> {
        let mut params = GetPromptRequestParams::new(name.to_owned());
        if !args.is_empty() {
            params.arguments = Some(args);
        }
        let started = Instant::now();
        let make = |responses, state| {
            let mut params = params.clone();
            params.input_responses = responses;
            params.request_state = state;
            ClientRequest::GetPromptRequest(GetPromptRequest::new(params))
        };
        let result = self
            .connection
            .requests
            .send_with_input(make, control, |answer| match answer {
                ServerResult::GetPromptResult(result) => Some(result),
                _ => None,
            })
            .await?;
        let elapsed = started.elapsed();
        let raw = serde_json::to_value(&result)?;
        Ok(PromptOutcome { raw, elapsed })
    }

    /// Subscribes to changes of the resource at `uri`.
    ///
    /// A legacy session sends `resources/subscribe`. A modern one opens its
    /// `subscriptions/listen` stream again with `uri` in it, which fails
    /// when the server leaves it out. Changes arrive as
    /// [`EventKind::ResourceUpdated`](crate::EventKind::ResourceUpdated)
    /// either way.
    #[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
    pub async fn subscribe_resource(&self, uri: &str) -> Result<()> {
        if let Some(listener) = &self.connection.listener {
            return listener.subscribe(uri).await;
        }
        let requests = &self.connection.requests;
        requests
            .timed(
                requests
                    .peer
                    .subscribe(SubscribeRequestParams::new(uri.to_owned())),
            )
            .await
    }

    /// Cancels a resource subscription (see [`Self::subscribe_resource`]).
    #[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
    pub async fn unsubscribe_resource(&self, uri: &str) -> Result<()> {
        if let Some(listener) = &self.connection.listener {
            return listener.unsubscribe(uri).await;
        }
        let requests = &self.connection.requests;
        requests
            .timed(
                requests
                    .peer
                    .unsubscribe(UnsubscribeRequestParams::new(uri.to_owned())),
            )
            .await
    }

    /// Asks the server to send log messages at `level` and above.
    ///
    /// `level` is one of [`LOG_LEVELS`]. A legacy session sends
    /// `logging/setLevel`. A modern one sends nothing now: it keeps the
    /// level and puts it in the `_meta` of every request after. Its server
    /// sends log messages only while one of them runs.
    #[expect(deprecated, reason = "servers still use what SEP-2577 deprecated")]
    pub async fn set_log_level(&self, level: &str) -> Result<()> {
        let parsed: LoggingLevel = serde_json::from_value(Value::String(level.to_owned()))
            .map_err(|_| Error::InvalidArguments(format!("unknown log level `{level}`")))?;
        let requests = &self.connection.requests;
        if requests.era == Era::Modern {
            if let Ok(mut kept) = requests.log_level.lock() {
                *kept = Some(level.to_owned());
            }
            return Ok(());
        }
        requests
            .timed(requests.peer.set_level(SetLevelRequestParams::new(parsed)))
            .await
    }

    /// Returns the server's suggestions for `argument` of `target`.
    ///
    /// It sends `completion/complete` with what is `typed` so far and the
    /// arguments already `filled` in.
    pub async fn complete(
        &self,
        target: &CompletionTarget,
        argument: &str,
        typed: &str,
        filled: &BTreeMap<String, String>,
    ) -> Result<Completion> {
        let reference = match target {
            CompletionTarget::Prompt(name) => Reference::for_prompt(name.clone()),
            CompletionTarget::ResourceTemplate(uri) => Reference::for_resource(uri.clone()),
        };
        let mut params = CompleteRequestParams::new(reference, ArgumentInfo::new(argument, typed));
        if !filled.is_empty() {
            params = params.with_context(serde_json::from_value(
                serde_json::json!({ "arguments": filled }),
            )?);
        }
        let request = ClientRequest::CompleteRequest(CompleteRequest::new(params));
        let ServerResult::CompleteResult(result) = self
            .connection
            .requests
            .send(request, &RequestControl::new())
            .await?
        else {
            return Err(unexpected_response());
        };
        Ok(Completion {
            values: result.completion.values,
            total: result.completion.total,
            has_more: result.completion.has_more.unwrap_or(false),
        })
    }

    /// Tells the server that the client's roots changed.
    ///
    /// It sends `notifications/roots/list_changed`, so the server asks for
    /// them again. A modern session sends nothing: 2026-07-28 has no such
    /// notification, and its server receives the roots when it asks during a
    /// request.
    pub async fn notify_roots_changed(&self) -> Result<()> {
        if self.connection.requests.era == Era::Modern {
            return Ok(());
        }
        self.connection
            .requests
            .peer
            .notify_roots_list_changed()
            .await
            .map_err(Error::from)
    }

    /// Closes the connection; it is safe to call more than once.
    pub fn close(&self) {
        self.connection.cancel.cancel();
    }
}

/// Returns what JSON calls the type of `value`.
fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
