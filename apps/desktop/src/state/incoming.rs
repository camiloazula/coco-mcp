//! What each event of a session brings to the model.

use mcp_core::{ConnectionState, Direction, Event, EventKind, ListKind};
use serde_json::Value;

use super::log_row::{Dir, LogRow};
use crate::calls::Progress;

/// Returns everything a server-initiated request carries, as one JSON value.
///
/// Shown both in the log drawer and, foldable, under the request dialog.
pub fn server_request_payload(kind: &mcp_core::ServerRequestKind) -> Value {
    match kind {
        mcp_core::ServerRequestKind::Sampling(params) => params.clone(),
        mcp_core::ServerRequestKind::Elicitation { message, mode } => match mode {
            mcp_core::ElicitationMode::Form { schema } => {
                serde_json::json!({ "message": message, "requestedSchema": schema })
            }
            mcp_core::ElicitationMode::Url {
                url,
                elicitation_id,
            } => {
                let mut payload = serde_json::json!({ "message": message, "url": url });
                if let Some(id) = elicitation_id {
                    payload["elicitationId"] = Value::String(id.clone());
                }
                payload
            }
        },
        mcp_core::ServerRequestKind::ListRoots => Value::Object(serde_json::Map::new()),
    }
}

/// What one session event brings to the model.
///
/// It is worked out on the runtime, so the GPUI thread only files it.
#[derive(Debug, Default)]
pub struct Incoming {
    /// The row the log drawer shows for it.
    pub row: Option<LogRow>,
    /// The connection state it reports, with its detail.
    pub change: Option<(ConnectionState, Option<String>)>,
    /// A request the server waits on an answer to.
    pub request: Option<mcp_core::ServerRequest>,
    /// A list the server says changed.
    pub list_changed: Option<ListKind>,
    /// A resource the server says changed.
    pub resource_updated: Option<String>,
    /// Progress of a request of ours.
    pub progress: Option<Progress>,
    /// The id of a request of the server's that it withdrew.
    pub withdrawn: Option<Value>,
}

/// Splits `event` into what the model files.
///
/// It gives the log row, the state change the event reports and the request it
/// carries. The event is consumed, so nothing is copied:
///
/// - A frame's payload is moved into its row, which keeps only the head of one
///   over [`LOG_PAYLOAD_LIMIT`](crate::state::LOG_PAYLOAD_LIMIT).
/// - A request's answer slot is moved into the queue.
pub fn incoming(event: Event) -> Incoming {
    let at = event.at;
    match event.kind {
        EventKind::StateChange { state, detail } => Incoming {
            row: Some(state_row(at, state, detail.as_deref())),
            change: Some((state, detail)),
            ..Incoming::default()
        },
        EventKind::ServerRequest(request) => Incoming {
            row: Some(request_row(at, &request)),
            request: Some(request),
            ..Incoming::default()
        },
        // Semantic events whose wire notification is logged on its own.
        EventKind::ListChanged(kind) => Incoming {
            list_changed: Some(kind),
            ..Incoming::default()
        },
        EventKind::ResourceUpdated { uri } => Incoming {
            resource_updated: Some(uri),
            ..Incoming::default()
        },
        EventKind::Progress {
            token,
            progress,
            total,
            message,
        } => Incoming {
            progress: Some(Progress {
                token,
                progress,
                total,
                message,
            }),
            ..Incoming::default()
        },
        EventKind::RequestCancelled { id, .. } => Incoming {
            withdrawn: Some(id),
            ..Incoming::default()
        },
        kind => Incoming {
            row: frame_row(at, kind),
            ..Incoming::default()
        },
    }
}

/// Turns an event into a log row; `None` for events the drawer does not show.
///
/// Copies the payload; [`incoming`], which the app uses, moves it.
#[cfg(test)]
pub(crate) fn log_row(event: &Event) -> Option<LogRow> {
    incoming(event.clone()).row
}

/// Returns the row a connection state change leaves.
fn state_row(at: time::OffsetDateTime, state: ConnectionState, detail: Option<&str>) -> LogRow {
    LogRow::new(
        at,
        Dir::Note,
        format!("{state:?}").to_lowercase(),
        Value::String(detail.unwrap_or_default().into()),
        matches!(state, ConnectionState::Failed),
    )
}

/// Returns the row a server-initiated request leaves.
///
/// The log carries what the server actually asked for, so the expanded row is a
/// real payload rather than a placeholder sentence.
fn request_row(at: time::OffsetDateTime, request: &mcp_core::ServerRequest) -> LogRow {
    let mut row = LogRow::new(
        at,
        Dir::In,
        request.kind.method().into(),
        server_request_payload(&request.kind),
        false,
    );
    row.frame = Some(mcp_exchange::Frame::Request);
    row
}

/// Returns the row of any other event, built from its owned payload.
///
/// `None` for events the drawer does not show.
fn frame_row(at: time::OffsetDateTime, kind: EventKind) -> Option<LogRow> {
    // A row that was a JSON-RPC frame remembers which one and its id, so the
    // log can hand back the whole message rather than the one field it shows.
    let frame = |dir, method, payload, is_error, is_final, id| {
        let mut row = LogRow::new(at, dir, method, payload, is_error);
        row.frame = Some(is_final);
        row.id = id;
        row
    };
    let dir_of = |direction: Direction| match direction {
        Direction::Outbound => Dir::Out,
        Direction::Inbound => Dir::In,
    };
    Some(match kind {
        EventKind::Request {
            direction,
            id,
            method,
            params,
        } => frame(
            dir_of(direction),
            method,
            params.unwrap_or(Value::Null),
            false,
            mcp_exchange::Frame::Request,
            Some(id),
        ),
        EventKind::Response {
            direction,
            id,
            method,
            result,
            ..
        } => frame(
            dir_of(direction),
            method.unwrap_or_else(|| "response".into()),
            result,
            false,
            mcp_exchange::Frame::Response,
            Some(id),
        ),
        EventKind::Error {
            direction,
            id,
            method,
            code,
            message,
            data,
            ..
        } => frame(
            dir_of(direction),
            method.unwrap_or_else(|| "error".into()),
            serde_json::json!({"code": code, "message": message, "data": data}),
            true,
            mcp_exchange::Frame::Error,
            id,
        ),
        EventKind::Notification { method, params, .. } => {
            let payload = params.unwrap_or(Value::Null);
            // A server's own log message carries its severity: an error
            // passes the errors filter and is drawn as one.
            let level = (method == "notifications/message")
                .then(|| {
                    payload
                        .get("level")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .flatten();
            let is_error = level
                .as_deref()
                .is_some_and(|level| matches!(level, "error" | "critical" | "alert" | "emergency"));
            let mut row = frame(
                Dir::Note,
                method,
                payload,
                is_error,
                mcp_exchange::Frame::Notification,
                None,
            );
            if let Some(level) = level {
                row.body = format!("{level} · {}", row.body);
                row.bytes += level.len() + 3;
                row.level = Some(level);
            }
            row
        }
        EventKind::Stderr { line } => {
            LogRow::new(at, Dir::Note, "stderr".into(), Value::String(line), false)
        }
        EventKind::StateChange { state, detail } => state_row(at, state, detail.as_deref()),
        EventKind::ServerRequest(request) => request_row(at, &request),
        EventKind::Note {
            topic,
            text,
            is_error,
        } => LogRow::new(at, Dir::Note, topic, Value::String(text), is_error),
        // Semantic duplicates of wire notifications already logged above.
        EventKind::ListChanged(_)
        | EventKind::ResourceUpdated { .. }
        | EventKind::Log { .. }
        | EventKind::Progress { .. }
        | EventKind::RequestCancelled { .. } => return None,
    })
}
