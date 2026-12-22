//! Reproducing a request outside Coco MCP.
//!
//! It is written as a JSON-RPC message, or as a `curl` command for a streamable
//! HTTP server.

use std::collections::BTreeMap;

use mcp_core::AuthRef;
use serde_json::{Value, json};

/// Environment variable a redacted `curl` command reads its token from.
pub const CURL_TOKEN_VAR: &str = "MCP_TOKEN";

/// Which JSON-RPC frame a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// A call that expects an answer.
    Request,
    /// A call that does not.
    Notification,
    /// A successful answer.
    Response,
    /// A failed answer.
    Error,
}

/// Returns the JSON-RPC 2.0 message Coco MCP would send.
///
/// The id is always `1`: the copy is a standalone request, not a message from a
/// live session.
pub fn json_rpc(method: &str, params: &Value) -> Value {
    wire_message(Frame::Request, Some(&json!(1)), method, params)
}

/// Rebuilds a message from the parts the log keeps.
///
/// The log drawer shows one field of each frame, because that is what a person
/// reads. Copying a row should still give the frame that went over the wire,
/// which is what a bug report or a replay needs.
pub fn wire_message(frame: Frame, id: Option<&Value>, method: &str, payload: &Value) -> Value {
    let id = id.cloned().unwrap_or(Value::Null);
    match frame {
        Frame::Request | Frame::Notification => {
            let mut message = json!({ "jsonrpc": "2.0" });
            if let Some(object) = message.as_object_mut() {
                if frame == Frame::Request {
                    object.insert("id".into(), id);
                }
                object.insert("method".into(), Value::String(method.to_owned()));
                // An omitted `params` and a null one are not the same thing.
                if !payload.is_null() {
                    object.insert("params".into(), payload.clone());
                }
            }
            message
        }
        Frame::Response => json!({ "jsonrpc": "2.0", "id": id, "result": payload }),
        Frame::Error => json!({ "jsonrpc": "2.0", "id": id, "error": payload }),
    }
}

/// A request to render as `curl`.
#[derive(Debug)]
pub struct Curl<'a> {
    /// Endpoint of the streamable HTTP server.
    pub url: &'a str,
    /// Static headers from the server's settings.
    pub headers: &'a BTreeMap<String, String>,
    /// How the server authenticates.
    pub auth: &'a AuthRef,
    /// The JSON-RPC message to post.
    pub body: &'a Value,
}

/// Returns a `curl` command that posts `body` to the server.
///
/// The two MCP headers are always present: a streamable HTTP endpoint answers
/// either JSON or an event stream, and rejects a request that does not accept
/// both. The token is always `$MCP_TOKEN`, which the shell expands, so the
/// command runs once that variable is exported.
pub fn curl(request: Curl<'_>) -> String {
    let mut headers: Vec<(String, String)> = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Accept".to_owned(),
            "application/json, text/event-stream".to_owned(),
        ),
    ];
    for (name, value) in request.headers {
        headers.push((name.clone(), value.clone()));
    }
    let mut lines = vec![format!("curl -sS -X POST {}", quote(request.url))];
    for (name, value) in headers {
        lines.push(format!("  -H {}", quote(&format!("{name}: {value}"))));
    }
    if let Some(authorization) = authorization(&request) {
        lines.push(format!("  -H {authorization}"));
    }
    lines.push(format!(
        "  -d {}",
        quote(&serde_json::to_string(request.body).unwrap_or_else(|_| "{}".to_owned()))
    ));
    format!("{}\n", lines.join(" \\\n"))
}

/// Returns the `Authorization` header, or `None` for an unauthenticated server.
///
/// The token is the placeholder, double-quoted so the shell expands it.
fn authorization(request: &Curl<'_>) -> Option<String> {
    match request.auth {
        AuthRef::None => None,
        _ => Some(format!("\"Authorization: Bearer ${CURL_TOKEN_VAR}\"")),
    }
}

/// Quotes `text` for a POSIX shell: `it's` becomes `'it'\''s'`.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests;
