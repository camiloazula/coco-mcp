//! The streamable HTTP an agent speaks: what each of its requests gets.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use tokio::sync::mpsc;

use super::Shared;
use super::open::{open_root, open_server};
use super::responses::{rpc_error, stream_response, upstream_error};
use crate::frame::client_info;
use crate::relay::{Posted, Session};
use crate::rpc::{INTERNAL_ERROR, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR, success};
use crate::upstream::{Frame, RequestContext};

/// Largest message an agent may post, in bytes.
const MAX_BODY: usize = 32 * 1024 * 1024;

/// The header that names an agent's connection.
const SESSION: &str = "mcp-session-id";

/// The connection a message is for.
struct Reached {
    session: Arc<dyn Session>,
    /// Whether this message made the connection.
    is_new: bool,
    /// The root's own answer to the `initialize` that made it.
    handshake: Option<Value>,
}

/// Answers one HTTP request, whatever its path and method.
pub(super) async fn answer(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if let Some(refusal) = shared.access.refusal(&parts.headers) {
        return refusal;
    }
    if shared.is_stopping() {
        return rpc_error(
            StatusCode::SERVICE_UNAVAILABLE,
            INTERNAL_ERROR,
            "The gateway is stopping",
        );
    }
    // The root, `/`, is every server at once; a path is one.
    let namespace = parts.uri.path().trim_matches('/');
    let is_known = if namespace.is_empty() {
        !shared.servers().is_empty()
    } else {
        shared.server(namespace).is_some()
    };
    if !is_known {
        return no_server();
    }
    match parts.method {
        Method::POST => post(&shared, namespace, &parts.headers, body)
            .await
            .unwrap_or_else(|refusal| *refusal),
        Method::GET => listen(&shared, namespace, &parts.headers),
        Method::DELETE => end(&shared, namespace, &parts.headers).await,
        _ => {
            let mut response = rpc_error(
                StatusCode::METHOD_NOT_ALLOWED,
                INVALID_REQUEST,
                "Method not allowed",
            );
            response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET, POST, DELETE"));
            response
        }
    }
}

/// Passes on the message an agent posted, and answers with what it brings.
async fn post(
    shared: &Shared,
    namespace: &str,
    headers: &HeaderMap,
    body: Body,
) -> Result<Response, Box<Response>> {
    let frame = read_message(body).await?;
    let Reached {
        session,
        is_new,
        handshake,
    } = reach(shared, namespace, headers, &frame.value).await?;
    if is_new
        && !namespace.is_empty()
        && let Some(agent) = client_info(&frame.value)
    {
        shared.observer.client(namespace, session.id(), agent);
    }
    let posted = match handshake {
        Some(result) => {
            let (sender, messages) = mpsc::channel(1);
            let _ = sender.send(success(&frame.value["id"], &result)).await;
            Ok(Posted::Stream(messages))
        }
        None => session.post(frame, &context_of(headers)).await,
    };
    let mut response = match posted {
        Ok(Posted::Accepted) => StatusCode::ACCEPTED.into_response(),
        Ok(Posted::Stream(messages)) => stream_response(messages),
        Err(error) => {
            if is_new {
                session.close("the first message could not be sent").await;
            }
            upstream_error(error)
        }
    };
    if let Ok(id) = HeaderValue::from_str(session.id()) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(SESSION), id);
    }
    Ok(response)
}

/// Returns the one message in `body`, or the answer that refuses it.
async fn read_message(body: Body) -> Result<Frame, Box<Response>> {
    let refuse = |status, code, message: &str| Err(Box::new(rpc_error(status, code, message)));
    let Ok(raw) = to_bytes(body, MAX_BODY).await else {
        return refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            INVALID_REQUEST,
            "The message is too large",
        );
    };
    let Ok(value) = serde_json::from_slice::<Value>(&raw) else {
        return refuse(StatusCode::BAD_REQUEST, PARSE_ERROR, "Parse error");
    };
    if value.is_array() {
        return refuse(
            StatusCode::BAD_REQUEST,
            INVALID_REQUEST,
            "Batches are not supported: post one message at a time",
        );
    }
    Ok(Frame { value, raw })
}

/// Returns the connection `message` is for, opened when it starts one.
async fn reach(
    shared: &Shared,
    namespace: &str,
    headers: &HeaderMap,
    message: &Value,
) -> Result<Reached, Box<Response>> {
    if session_id(headers).is_some() {
        let session = session_of(shared, namespace, headers)?;
        return Ok(Reached {
            session,
            is_new: false,
            handshake: None,
        });
    }
    check_start(namespace, message)?;
    if namespace.is_empty() {
        let (session, result) = open_root(shared, message).await?;
        return Ok(Reached {
            session,
            is_new: true,
            handshake: Some(result),
        });
    }
    let server = shared
        .server(namespace)
        .ok_or_else(|| Box::new(no_server()))?;
    Ok(Reached {
        session: open_server(shared, &server).await?,
        is_new: true,
        handshake: None,
    })
}

/// Refuses a message with no session id that does not start a connection.
///
/// A connection starts a process or a session of its own, so no other
/// message makes one. The root only speaks the `initialize` handshake.
fn check_start(namespace: &str, message: &Value) -> Result<(), Box<Response>> {
    let is_root = namespace.is_empty();
    let (code, text) = match message.get("method").and_then(Value::as_str) {
        Some("initialize") => return Ok(()),
        Some("server/discover") if !is_root => return Ok(()),
        Some("server/discover") => (
            METHOD_NOT_FOUND,
            "Method not found: the root speaks initialize",
        ),
        _ => (
            INVALID_REQUEST,
            "Start with initialize, and send the Mcp-Session-Id it answers with",
        ),
    };
    Err(Box::new(rpc_error(StatusCode::BAD_REQUEST, code, text)))
}

/// Opens the stream for what a server says on its own.
fn listen(shared: &Shared, namespace: &str, headers: &HeaderMap) -> Response {
    let session = match session_of(shared, namespace, headers) {
        Ok(session) => session,
        Err(refusal) => return *refusal,
    };
    match session.listen() {
        Some(messages) => stream_response(messages),
        None => rpc_error(
            StatusCode::CONFLICT,
            INVALID_REQUEST,
            "This session already has a stream open",
        ),
    }
}

/// Ends the connection the agent is done with.
async fn end(shared: &Shared, namespace: &str, headers: &HeaderMap) -> Response {
    match session_of(shared, namespace, headers) {
        Ok(session) => {
            session.close("the agent ended the session").await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(refusal) => *refusal,
    }
}

/// Returns the session id the agent sent.
fn session_id(headers: &HeaderMap) -> Option<&str> {
    headers.get(SESSION)?.to_str().ok()
}

/// Returns the connection the agent names, or the answer that it is unknown.
fn session_of(
    shared: &Shared,
    namespace: &str,
    headers: &HeaderMap,
) -> Result<Arc<dyn Session>, Box<Response>> {
    session_id(headers)
        .and_then(|id| shared.connections.get(id, namespace))
        .ok_or_else(|| {
            Box::new(rpc_error(
                StatusCode::NOT_FOUND,
                INVALID_REQUEST,
                "Unknown or ended session",
            ))
        })
}

/// Returns the answer for a path no server is on.
fn no_server() -> Response {
    rpc_error(
        StatusCode::NOT_FOUND,
        INVALID_REQUEST,
        "No server answers on this path",
    )
}

/// Returns what of the agent's headers goes on to an HTTP server.
fn context_of(headers: &HeaderMap) -> RequestContext {
    RequestContext {
        headers: headers
            .iter()
            .filter(|(name, _)| name.as_str().starts_with("mcp-") && name.as_str() != SESSION)
            .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
            .collect(),
    }
}
