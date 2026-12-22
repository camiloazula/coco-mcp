//! Tool calls, resource reads and prompt gets.
//!
//! Responses are kept per selection, so switching items and back shows the last
//! result.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::Context;
use mcp_core::ServerSpec;
use mcp_core::{RequestControl, Session};
use mcp_store::{CallKind, CallRecord, CallStatus, NewCall};
use serde_json::{Map, Value};

use crate::failure::Failure;
use crate::state::{AppState, Mode};

/// Outcome of one request.
#[derive(Debug, Clone, PartialEq)]
pub enum ResponseStatus {
    /// In flight.
    Pending,
    /// Answered.
    Ok,
    /// Answered with `isError: true`.
    ToolError,
    /// Stopped by the user; the server was told.
    Cancelled,
    /// Transport or JSON-RPC failure.
    Failed(String),
}

/// The latest `notifications/progress` of a request.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// The token the request was sent with.
    pub token: Value,
    /// Progress so far.
    pub progress: f64,
    /// Total, if the server knows it.
    pub total: Option<f64>,
    /// What the server says it is doing.
    pub message: Option<String>,
}

impl Progress {
    /// Returns the fields in a few words, as the log drawer words them.
    pub fn label(&self) -> String {
        mcp_core::event::progress_label(self.progress, self.total, self.message.as_deref())
    }
}

/// A request still waiting for its answer.
#[derive(Debug, Clone)]
pub struct Waiting {
    /// The stamp its answer must carry.
    stamp: u64,
    /// Stops it, and names the progress notifications that belong to it.
    control: RequestControl,
    /// When it was sent, for the running clock.
    pub started: Instant,
    /// The latest progress the server reported for it.
    pub progress: Option<Progress>,
}

/// How often the clock of a pending request is redrawn.
const CLOCK_TICK: Duration = Duration::from_millis(100);

/// A response shown under the detail pane.
#[derive(Debug, Clone)]
pub struct Response {
    /// `tools/call`, `resources/read` or `prompts/get`.
    pub method: &'static str,
    /// Raw result JSON (empty object while pending or failed).
    pub raw: Value,
    /// Outcome.
    pub status: ResponseStatus,
    /// Round-trip time.
    pub elapsed: Duration,
    /// Where `structuredContent` breaks the output schema the tool declared.
    ///
    /// Checked on the runtime thread when the answer arrived.
    pub issues: Vec<String>,
    /// The stamp of the request this answers.
    ///
    /// A response run again is another answer, even when its text is the same
    /// length at the same address.
    pub answer: u64,
    /// Set when the server refused the credentials the request went with.
    ///
    /// It holds the challenge the server sent with the refusal, if any.
    pub refused: Option<Option<String>>,
}

/// Key of a response: server id, list mode, item name.
pub type ResponseKey = (String, Mode, String);

/// Per-selection responses.
///
/// One request per key at a time: a second press while the first is in flight
/// is refused. Each request also carries a stamp, and only the answer to the
/// stamp a key is waiting for is written. An answer that arrives late can
/// therefore never overwrite a newer one.
#[derive(Debug, Default)]
pub struct Responses {
    map: HashMap<ResponseKey, Response>,
    /// The request each pending key is waiting for.
    waiting: HashMap<ResponseKey, Waiting>,
    /// Last stamp handed out.
    stamp: u64,
}

impl Responses {
    /// Looks up the response for a key.
    pub fn get(&self, key: &ResponseKey) -> Option<&Response> {
        self.map.get(key)
    }

    /// Whether a request under `key` is still in flight.
    pub fn is_pending(&self, key: &ResponseKey) -> bool {
        self.waiting.contains_key(key)
    }

    /// Returns the request under `key` that is still in flight.
    pub fn waiting(&self, key: &ResponseKey) -> Option<&Waiting> {
        self.waiting.get(key)
    }

    /// Shows `key` as pending and hands out the stamp its answer must carry.
    ///
    /// The control that stops the request comes with it. `None` while an
    /// earlier request under `key` has not been answered.
    pub(crate) fn begin(
        &mut self,
        key: ResponseKey,
        method: &'static str,
    ) -> Option<(u64, RequestControl)> {
        if self.is_pending(&key) {
            return None;
        }
        self.stamp += 1;
        let control = RequestControl::new();
        self.waiting.insert(
            key.clone(),
            Waiting {
                stamp: self.stamp,
                control: control.clone(),
                started: Instant::now(),
                progress: None,
            },
        );
        let raw = Value::Object(Map::new());
        self.map.insert(
            key,
            Response {
                method,
                raw,
                status: ResponseStatus::Pending,
                elapsed: Duration::ZERO,
                issues: Vec::new(),
                answer: self.stamp,
                refused: None,
            },
        );
        Some((self.stamp, control))
    }

    /// Whether `stamp` is the request `key` is waiting for.
    pub(crate) fn is_current(&self, key: &ResponseKey, stamp: u64) -> bool {
        self.waiting
            .get(key)
            .is_some_and(|waiting| waiting.stamp == stamp)
    }

    /// Stops the request under `key`.
    ///
    /// Its answer arrives as [`ResponseStatus::Cancelled`]. Returns whether one
    /// was in flight.
    pub fn cancel(&mut self, key: &ResponseKey) -> bool {
        match self.waiting.get(key) {
            Some(waiting) => {
                waiting.control.cancel();
                true
            }
            None => false,
        }
    }

    /// Files `update` under the request sent with its token.
    ///
    /// Returns whether one was waiting for it.
    pub fn progress(&mut self, update: Progress) -> bool {
        let found = self
            .waiting
            .values_mut()
            .find(|waiting| waiting.control.progress_token().as_ref() == Some(&update.token));
        match found {
            Some(waiting) => {
                waiting.progress = Some(update);
                true
            }
            None => false,
        }
    }

    /// Writes the answer to `stamp`.
    ///
    /// Returns false, and drops the answer, when `key` is not waiting for that
    /// request.
    fn finish(&mut self, key: &ResponseKey, stamp: u64, mut response: Response) -> bool {
        if !self.is_current(key, stamp) {
            return false;
        }
        self.waiting.remove(key);
        response.answer = stamp;
        self.map.insert(key.clone(), response);
        true
    }

    /// Drops server `id`'s responses in `mode`, and stops the requests they
    /// wait for.
    ///
    /// The mode's items are gone: History, once cleared.
    pub(crate) fn forget_mode(&mut self, id: &str, mode: Mode) {
        self.map
            .retain(|(server, other, _), _| !(server == id && *other == mode));
        self.waiting.retain(|(server, other, _), waiting| {
            let kept = !(server == id && *other == mode);
            if !kept {
                waiting.control.cancel();
            }
            kept
        });
    }

    /// Drops what is kept for one recorded call of server `id`.
    pub(crate) fn forget_call(&mut self, id: &str, call: &str) {
        let of_call = |(server, mode, name): &ResponseKey| {
            server == id && *mode == Mode::History && name == call
        };
        self.map.retain(|key, _| !of_call(key));
        self.waiting.retain(|key, waiting| {
            let kept = !of_call(key);
            if !kept {
                waiting.control.cancel();
            }
            kept
        });
    }

    /// Drops every response of server `id`, which was deleted.
    ///
    /// The requests it was waiting for are stopped, so an answer still on its
    /// way is refused.
    pub(crate) fn forget_server(&mut self, id: &str) {
        self.map.retain(|(server, _, _), _| server != id);
        self.waiting.retain(|(server, _, _), waiting| {
            let kept = server != id;
            if !kept {
                waiting.control.cancel();
            }
            kept
        });
    }
}

/// What a request yields: the raw result, the round trip and `isError`.
type Answer = Result<(Value, Duration, bool), mcp_core::Error>;

/// Result of a bridge-executed request.
type CallResult = Option<Result<(Value, Duration, bool), mcp_core::Error>>;

/// Returns `future`, a `method` request, settled where it runs: on the runtime.
///
/// It gives the response it shows, checked against `output_schema` when the
/// tool declared one. When `record`, and there is anything to record, it also
/// gives the copy of its result the history row keeps. A large result is never
/// cloned or validated on the UI thread.
async fn settled(
    method: &'static str,
    record: bool,
    output_schema: Option<Value>,
    spec: Option<ServerSpec>,
    future: impl Future<Output = Answer>,
) -> (Response, Option<Value>) {
    let mut response = outcome(method, Some(future.await), spec.as_ref());
    if let Some(schema) = &output_schema
        && response.status == ResponseStatus::Ok
    {
        response.issues = output_issues(schema, &response.raw);
    }
    // Recorded whenever there is anything to record, so a failure's error
    // data survives into History too.
    let result = (record && !matches!(&response.raw, Value::Object(object) if object.is_empty()))
        .then(|| response.raw.clone());
    (response, result)
}

/// Returns where a tool result breaks the output schema the tool declared.
///
/// It has no `structuredContent` at all, or content the schema rejects.
fn output_issues(schema: &Value, raw: &Value) -> Vec<String> {
    match raw.get("structuredContent") {
        None => vec!["no structuredContent, though the tool declares an outputSchema".to_owned()],
        Some(content) => mcp_schema_form::validate(schema, content)
            .iter()
            .map(ToString::to_string)
            .collect(),
    }
}

/// Returns the response a finished request shows.
///
/// `spec` is the server asked, for the wording of a failure.
fn outcome(method: &'static str, result: CallResult, spec: Option<&ServerSpec>) -> Response {
    let refused = match &result {
        Some(Err(mcp_core::Error::AuthRequired { challenge })) => Some(challenge.clone()),
        _ => None,
    };
    let (raw, status, elapsed) = match result {
        Some(Ok((raw, elapsed, is_error))) => (
            raw,
            if is_error {
                ResponseStatus::ToolError
            } else {
                ResponseStatus::Ok
            },
            elapsed,
        ),
        Some(Err(mcp_core::Error::Cancelled)) => (
            Value::Object(Map::new()),
            ResponseStatus::Cancelled,
            Duration::ZERO,
        ),
        // Keep a server error's structured `data`: the response view shows
        // it as a tree under the message.
        Some(Err(error)) => {
            // Only when the server sent structured `data`: the code and
            // message are already on the red line above.
            let raw = match &error {
                mcp_core::Error::Server {
                    code,
                    message,
                    data: Some(data),
                } => serde_json::json!({
                    "code": code,
                    "message": message,
                    "data": data,
                }),
                _ => Value::Object(Map::new()),
            };
            (
                raw,
                ResponseStatus::Failed(crate::explain::explain(&error, spec)),
                Duration::ZERO,
            )
        }
        None => (
            Value::Object(Map::new()),
            ResponseStatus::Failed("call task failed".into()),
            Duration::ZERO,
        ),
    };
    Response {
        method,
        raw,
        status,
        elapsed,
        issues: Vec::new(),
        answer: 0,
        refused,
    }
}

/// What is being sent, for the response header and the history row.
struct Request {
    method: &'static str,
    kind: CallKind,
    name: String,
    args: Value,
    /// Whether the call is written to history.
    ///
    /// A read the app made by itself, such as refreshing a subscribed resource,
    /// is not.
    record: bool,
    /// The tool's declared output schema, which its result is checked against.
    output_schema: Option<Value>,
}

/// Returns the request that reads `uri`, listed as `name`.
fn resource_read(name: String, uri: String) -> Request {
    Request {
        method: "resources/read",
        kind: CallKind::Resource,
        name,
        args: Value::String(uri),
        record: true,
        output_schema: None,
    }
}

impl AppState {
    /// Returns the key of the current selection.
    pub fn response_key(&self) -> Option<ResponseKey> {
        let server = self.server()?;
        Some((
            server.record.id.clone(),
            self.listing.mode,
            self.selected_name()?,
        ))
    }

    /// Returns the response for the current selection.
    pub fn response(&self) -> Option<&Response> {
        let key = self.response_key()?;
        self.responses.get(&key)
    }

    /// Whether the current selection's request is still in flight.
    ///
    /// The call controls are disabled until it is answered.
    pub fn response_pending(&self) -> bool {
        self.response_key()
            .is_some_and(|key| self.responses.is_pending(&key))
    }

    /// Returns the current selection's request while it is in flight.
    pub fn response_waiting(&self) -> Option<&Waiting> {
        self.responses.waiting(&self.response_key()?)
    }

    /// Stops the current selection's request, and tells the server.
    ///
    /// The response reads as cancelled once the session gives the call up.
    pub fn cancel_response(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.response_key()
            && self.responses.cancel(&key)
        {
            self.changed(cx);
        }
    }

    fn session(&self) -> Option<Session> {
        self.server().and_then(|server| server.session.clone())
    }

    /// Returns the key under which a request for `name` is shown, in the
    /// current mode.
    fn key_for(&self, name: &str) -> Option<ResponseKey> {
        let server = self.server()?;
        Some((server.record.id.clone(), self.listing.mode, name.to_owned()))
    }

    /// Sends `tools/call` for `name`.
    pub fn call_tool(&mut self, name: String, args: Value, cx: &mut Context<Self>) {
        if let Some(key) = self.key_for(&name) {
            self.call_tool_as(key, name, args, cx);
        }
    }

    fn call_tool_as(
        &mut self,
        key: ResponseKey,
        name: String,
        args: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let tool = name.clone();
        let sent = args.clone();
        let output_schema = self
            .snapshot()
            .and_then(|snapshot| snapshot.tool(&name))
            .and_then(|tool| tool.output_schema.clone());
        self.start(
            Request {
                method: "tools/call",
                kind: CallKind::Tool,
                name,
                args: sent,
                record: true,
                output_schema,
            },
            key,
            move |control| async move {
                session
                    .call_tool_with(&tool, args, &control)
                    .await
                    .map(|outcome| (outcome.raw, outcome.elapsed, outcome.is_error))
            },
            cx,
        );
    }

    /// Sends `resources/read` for `uri`.
    ///
    /// `name` is the list entry: a URI, or a template that `uri` came from.
    pub fn read_resource(&mut self, name: String, uri: String, cx: &mut Context<Self>) {
        if let Some(key) = self.key_for(&name) {
            self.read_resource_as(key, name, uri, cx);
        }
    }

    fn read_resource_as(
        &mut self,
        key: ResponseKey,
        name: String,
        uri: String,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let read = resource_read(name, uri);
        self.start_read(session, key, read, cx);
    }

    /// Reads server `server_id`'s resource `uri` again.
    ///
    /// The server said the subscribed resource changed. It is read only when a
    /// response for it is on record and not waiting. Nobody asked for the read,
    /// so it is not recorded in history.
    pub(crate) fn reread_resource(&mut self, server_id: &str, uri: &str, cx: &mut Context<Self>) {
        let key: ResponseKey = (server_id.to_owned(), Mode::Resources, uri.to_owned());
        if self.responses.get(&key).is_none() || self.responses.is_pending(&key) {
            return;
        }
        let Some(session) = self
            .server_by_id(server_id)
            .and_then(|server| server.session.clone())
        else {
            return;
        };
        let read = Request {
            record: false,
            ..resource_read(uri.to_owned(), uri.to_owned())
        };
        self.start_read(session, key, read, cx);
    }

    fn start_read(
        &mut self,
        session: Session,
        key: ResponseKey,
        read: Request,
        cx: &mut Context<Self>,
    ) {
        let target = read.args.as_str().unwrap_or_default().to_owned();
        self.start(
            read,
            key,
            move |control| async move {
                session
                    .read_resource_with(&target, &control)
                    .await
                    .map(|outcome| (outcome.raw, outcome.elapsed, false))
            },
            cx,
        );
    }

    /// Sends `prompts/get` for `name`.
    pub fn get_prompt(&mut self, name: String, args: Map<String, Value>, cx: &mut Context<Self>) {
        if let Some(key) = self.key_for(&name) {
            self.get_prompt_as(key, name, args, cx);
        }
    }

    fn get_prompt_as(
        &mut self,
        key: ResponseKey,
        name: String,
        args: Map<String, Value>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let prompt = name.clone();
        let sent = Value::Object(args.clone());
        self.start(
            Request {
                method: "prompts/get",
                kind: CallKind::Prompt,
                name,
                args: sent,
                record: true,
                output_schema: None,
            },
            key,
            move |control| async move {
                session
                    .get_prompt_with(&prompt, args, &control)
                    .await
                    .map(|outcome| (outcome.raw, outcome.elapsed, false))
            },
            cx,
        );
    }

    /// Sends a recorded call again.
    ///
    /// The new response is shown under the history row and the call is recorded
    /// like any other.
    pub fn replay(&mut self, record: &CallRecord, cx: &mut Context<Self>) {
        let Some(server) = self.server() else {
            return;
        };
        if server.record.id != record.server_id {
            return;
        }
        let key: ResponseKey = (record.server_id.clone(), Mode::History, record.id.clone());
        match record.kind {
            CallKind::Tool => self.call_tool_as(key, record.name.clone(), record.args.clone(), cx),
            CallKind::Resource => {
                let uri = record
                    .args
                    .as_str()
                    .map_or_else(|| record.name.clone(), str::to_owned);
                self.read_resource_as(key, record.name.clone(), uri, cx);
            }
            CallKind::Prompt => {
                let args = record.args.as_object().cloned().unwrap_or_default();
                self.get_prompt_as(key, record.name.clone(), args, cx);
            }
        }
    }

    /// Redraws the clock of a pending request, and stops once it is answered.
    fn tick_while_pending(key: ResponseKey, stamp: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK_TICK).await;
                let pending = this.update(cx, |state, cx| {
                    let pending = state.responses.is_current(&key, stamp);
                    if pending {
                        cx.notify();
                    }
                    pending
                });
                if !matches!(pending, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Sends the request `send` builds, and files its answer.
    ///
    /// `send` is given the control that stops the request. Until the answer
    /// comes, the request shows as pending under `key` with a running clock.
    fn start<F>(
        &mut self,
        request: Request,
        key: ResponseKey,
        send: impl FnOnce(RequestControl) -> F,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Answer> + Send + 'static,
    {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let Request {
            method,
            kind,
            name,
            args,
            record,
            output_schema,
        } = request;
        let Some((stamp, control)) = self.responses.begin(key.clone(), method) else {
            return;
        };
        // What was asked for is about to arrive: a collapsed panel opens.
        self.response_open = true;
        let server_id = key.0.clone();
        let not_recorded = format!("call to `{name}` was not recorded");
        let record = record && self.store.is_some();
        self.changed(cx);

        Self::tick_while_pending(key.clone(), stamp, cx);
        let spec = self
            .server_by_id(&server_id)
            .map(|server| server.record.spec.clone());
        let unanswered = spec.clone();
        let run = bridge.run(settled(method, record, output_schema, spec, send(control)));
        cx.spawn(async move |this, cx| {
            let (response, result) = run
                .await
                .unwrap_or_else(|| (outcome(method, None, unanswered.as_ref()), None));
            let answered = this.update(cx, |state, _| {
                if !state.responses.is_current(&key, stamp) {
                    return None;
                }
                let elapsed_ms = u64::try_from(response.elapsed.as_millis()).unwrap_or(u64::MAX);
                // A server deleted while the request was out has no row to
                // record against.
                let call = state
                    .store
                    .clone()
                    .filter(|_| record)
                    .filter(|_| state.server_by_id(&server_id).is_some())
                    .map(|store| {
                        let call = NewCall {
                            server_id: server_id.clone(),
                            kind,
                            name,
                            args,
                            result,
                            status: match &response.status {
                                ResponseStatus::Ok => CallStatus::Ok,
                                ResponseStatus::ToolError => CallStatus::ToolError,
                                _ => CallStatus::Failed,
                            },
                            error: match &response.status {
                                ResponseStatus::Failed(error) => Some(error.clone()),
                                _ => None,
                            },
                            elapsed_ms,
                            agent: None,
                        };
                        (store, call)
                    });
                Some((response, elapsed_ms, call))
            });
            let Ok(Some((response, elapsed_ms, call))) = answered else {
                return;
            };
            // The database write runs on the blocking pool; the response and
            // its history row still appear together, in the update below.
            let recorded = match call {
                Some((store, call)) => Some(
                    bridge
                        .run_blocking(move || Ok(store.record_call(call)?))
                        .await
                        .unwrap_or_else(|| Err(Failure::Task("call recording"))),
                ),
                None => None,
            };
            let _ = this.update(cx, |state, cx| {
                let answered = matches!(
                    response.status,
                    ResponseStatus::Ok | ResponseStatus::ToolError
                );
                let refused = response.refused.clone();
                if !state.responses.finish(&key, stamp, response) {
                    return;
                }
                if let Some(challenge) = refused
                    && let Some(entry) = state.server_by_id_mut(&server_id)
                {
                    entry.session_refused(challenge);
                }
                let known = state.server_by_id(&server_id).is_some();
                match recorded {
                    Some(Ok(record)) => state.push_history(record),
                    Some(Err(error)) if known => state.note_failure(&not_recorded, error),
                    _ => {}
                }
                if let Some(entry) = state.server_by_id_mut(&server_id)
                    && answered
                {
                    entry.last_call_ms = Some(elapsed_ms);
                }
                state.changed(cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
