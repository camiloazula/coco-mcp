//! The calls agents make through the gateway, as History records them.

use gpui_kit::Context;
use mcp_core::{Direction, EventKind};
use mcp_store::{CallKind, CallStatus, NewCall};
use serde_json::Value;

use crate::failure::Failure;
use crate::state::AppState;

/// A call an agent has made that no server has answered yet.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct UnansweredCall {
    pub(super) kind: CallKind,
    pub(super) name: String,
    pub(super) args: Value,
    /// When it was asked, to drop the oldest first.
    pub(super) seq: u64,
}

/// Calls remembered at most.
///
/// An agent that never has its requests answered
/// cannot grow the table without end. The oldest go first.
pub(super) const MAX_UNANSWERED: usize = 4096;
/// Calls kept in History for each server's agents.
///
/// Older ones are deleted: the History list shows no more than this many
/// anyway.
const MAX_AGENT_CALLS: usize = 500;

/// Returns what an agent's request is, when History keeps such a call.
///
/// It keeps a tool call, a resource read or a prompt. The shapes are those Coco
/// records for its own calls, so a replay of one is the same request.
pub(super) fn call_of(method: &str, params: Option<&Value>) -> Option<UnansweredCall> {
    let params = params?;
    let name = |field: &str| params.get(field)?.as_str().map(str::to_owned);
    let arguments = || params.get("arguments").cloned().unwrap_or(Value::Null);
    match method {
        "tools/call" => Some(UnansweredCall {
            kind: CallKind::Tool,
            name: name("name")?,
            args: arguments(),
            seq: 0,
        }),
        "prompts/get" => Some(UnansweredCall {
            kind: CallKind::Prompt,
            name: name("name")?,
            args: arguments(),
            seq: 0,
        }),
        "resources/read" => {
            let uri = name("uri")?;
            Some(UnansweredCall {
                kind: CallKind::Resource,
                args: Value::String(uri.clone()),
                name: uri,
                seq: 0,
            })
        }
        _ => None,
    }
}

/// How a server answered a call, in the shapes Coco records for its own.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Answer {
    pub(super) result: Option<Value>,
    pub(super) status: CallStatus,
    pub(super) error: Option<String>,
    pub(super) elapsed: Option<std::time::Duration>,
}

/// Returns the id a message answers and how, when it is a server's answer.
///
/// An answer is a result or a JSON-RPC error. A tool's own error is a result,
/// recorded as such.
///
/// A JSON-RPC error is written as Coco writes its own. Its code and message are
/// the error, and the structured `data` is the result only when the server sent
/// some.
pub(super) fn answer_of(kind: &EventKind) -> Option<(&Value, Answer)> {
    match kind {
        EventKind::Response {
            direction: Direction::Inbound,
            id,
            result,
            elapsed,
            ..
        } => {
            let failed = result.get("isError").and_then(Value::as_bool) == Some(true);
            Some((
                id,
                Answer {
                    result: Some(result.clone()),
                    status: if failed {
                        CallStatus::ToolError
                    } else {
                        CallStatus::Ok
                    },
                    error: None,
                    elapsed: *elapsed,
                },
            ))
        }
        EventKind::Error {
            direction: Direction::Inbound,
            id: Some(id),
            code,
            message,
            data,
            elapsed,
            ..
        } => Some((
            id,
            Answer {
                result: data.as_ref().map(
                    |data| serde_json::json!({"code": code, "message": message, "data": data}),
                ),
                status: CallStatus::Failed,
                error: Some(format!("server error {code}: {message}")),
                elapsed: *elapsed,
            },
        )),
        _ => None,
    }
}

/// Returns how a request is told from another of the same agent's.
///
/// The key is its connection and its id.
pub(super) fn pending_key(agent: &str, id: &Value) -> String {
    format!("{agent}#{id}")
}

impl AppState {
    /// Keeps a call an agent made in History.
    ///
    /// Its request is remembered, and when its answer comes the pair is
    /// recorded under the agent's name.
    pub(super) fn relay_call(&mut self, key: &str, kind: &EventKind, cx: &mut Context<Self>) {
        match kind {
            EventKind::Request {
                direction: Direction::Outbound,
                id,
                method,
                params,
            } => {
                if let Some(call) = call_of(method, params.as_ref()) {
                    self.gateway.traffic.ask(key, id, call);
                }
            }
            // An agent giving up on a request: it is not answered, so it is
            // not a call.
            EventKind::Notification {
                direction: Direction::Outbound,
                method,
                params: Some(params),
            } if method == "notifications/cancelled" => {
                if let Some(id) = params.get("requestId") {
                    self.gateway.traffic.forget(key, id);
                }
            }
            answer => {
                let Some((id, answer)) = answer_of(answer) else {
                    return;
                };
                let Some(asked) = self.gateway.traffic.forget(key, id) else {
                    return;
                };
                self.record_agent_call(key, asked, answer, cx);
            }
        }
    }

    /// Records a call an agent made, once its answer is in.
    fn record_agent_call(
        &mut self,
        key: &str,
        asked: UnansweredCall,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = self.gateway.traffic.agents.get(key) else {
            return;
        };
        // A server deleted while the call was out has no row to record
        // against, as for a call made in Coco.
        if self.server_by_id(&agent.server_id).is_none() {
            return;
        }
        let call = NewCall {
            server_id: agent.server_id.clone(),
            kind: asked.kind,
            name: asked.name,
            args: asked.args,
            result: answer.result,
            status: answer.status,
            error: answer.error,
            elapsed_ms: answer.elapsed.map_or(0, |duration| {
                u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
            }),
            agent: Some(agent.name.clone()),
        };
        let Ok(Some(store)) = self.writable_store() else {
            return;
        };
        self.in_background(
            move || {
                let record = store.record_call(call)?;
                // Whatever an agent does, the database keeps the newest few.
                let _ = store.prune_agent_calls(&record.server_id, MAX_AGENT_CALLS);
                Ok::<_, Failure>(record)
            },
            |state, recorded, cx| {
                let recorded = recorded.unwrap_or_else(|| Err(Failure::Task("call recording")));
                if let Some(record) = state.note_write("an agent's call was not recorded", recorded)
                {
                    state.push_history(record);
                    state.changed(cx);
                }
            },
            cx,
        );
    }
}
