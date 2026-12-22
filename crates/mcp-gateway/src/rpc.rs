//! The JSON-RPC messages the gateway writes itself.

use serde_json::{Value, json};

use crate::upstream::Frame;

/// The message is not one JSON-RPC allows here.
pub(crate) const INVALID_REQUEST: i64 = -32600;
/// Nothing answers to that method.
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
/// The method's params are wrong.
pub(crate) const INVALID_PARAMS: i64 = -32602;
/// The gateway, or a server behind it, could not do it.
pub(crate) const INTERNAL_ERROR: i64 = -32603;
/// The message is not JSON.
pub(crate) const PARSE_ERROR: i64 = -32700;
/// MCP's own: no server serves that URI.
pub(crate) const RESOURCE_NOT_FOUND: i64 = -32002;

/// Why the gateway answers a request with an error of its own.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Refusal {
    pub(crate) code: i64,
    pub(crate) message: String,
    pub(crate) data: Option<Value>,
}

impl Refusal {
    /// Creates a refusal with nothing but its code and message.
    pub(crate) fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// Returns the response that answers the request `id` with `result`.
pub(crate) fn success(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Returns the response that answers the request `id` with an error.
pub(crate) fn failure(id: &Value, refusal: Refusal) -> Value {
    let mut error = json!({"code": refusal.code, "message": refusal.message});
    if let Some(data) = refusal.data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

/// Returns the request `id` for `method`, without `params` when they are null.
pub(crate) fn request(id: &Value, method: &str, params: &Value) -> Value {
    let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
    if !params.is_null() {
        message["params"] = params.clone();
    }
    message
}

/// Returns `value` with the bytes it is sent as.
pub(crate) fn frame_of(value: Value) -> Frame {
    let raw = bytes::Bytes::from(value.to_string());
    Frame { value, raw }
}
