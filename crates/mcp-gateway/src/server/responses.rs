//! What the gateway answers over HTTP.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::rpc::{INTERNAL_ERROR, Refusal, failure};
use crate::upstream::UpstreamError;

/// Returns `messages` as server-sent events, ending when the sender does.
pub(super) fn stream_response(messages: mpsc::Receiver<Value>) -> Response {
    let events = futures::stream::unfold(messages, |mut messages| async move {
        let message = messages.recv().await?;
        Some((
            Ok::<Event, Infallible>(Event::default().data(message.to_string())),
            messages,
        ))
    });
    Sse::new(events)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

/// Returns what an error from the server is to the agent.
///
/// It is the same HTTP answer when it was one, else a gateway error.
pub(super) fn upstream_error(error: UpstreamError) -> Response {
    match error {
        // The server turned the gateway away, not the agent: the agent is not
        // sent to authorize against the gateway over it.
        UpstreamError::Http {
            status: status @ (401 | 403),
            body,
            ..
        } => {
            let detail = String::from_utf8_lossy(&body);
            let detail: String = detail.chars().take(300).collect();
            rpc_error(
                StatusCode::BAD_GATEWAY,
                INTERNAL_ERROR,
                &format!("The server refused the gateway's credentials (HTTP {status}): {detail}"),
            )
        }
        UpstreamError::Http {
            status,
            headers,
            body,
        } => {
            let mut response = Response::new(Body::from(Bytes::from(body)));
            *response.status_mut() =
                StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
            for (name, value) in headers {
                if let (Ok(name), Ok(value)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(&value),
                ) {
                    response.headers_mut().insert(name, value);
                }
            }
            response
        }
        UpstreamError::Closed => rpc_error(
            StatusCode::BAD_GATEWAY,
            INTERNAL_ERROR,
            "The server's session ended",
        ),
        UpstreamError::Failed(message) => {
            rpc_error(StatusCode::BAD_GATEWAY, INTERNAL_ERROR, &message)
        }
    }
}

/// Returns a JSON-RPC error that answers no request, as an HTTP answer.
pub(super) fn rpc_error(status: StatusCode, code: i64, message: &str) -> Response {
    let body = failure(&Value::Null, Refusal::new(code, message));
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}
