//! Which protocol era a session speaks, and how it starts in each.
//!
//! `rmcp` starts a client with the `initialize` handshake or with
//! `server/discover` ([`ClientLifecycleMode`]). This module picks the start a
//! [`ProtocolMode`] asks for and puts a failed start into words.

use rmcp::model::{ErrorCode, ErrorData, ProtocolVersion};
use rmcp::service::{ClientInitializeError, ClientLifecycleMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::spec::ProtocolMode;

/// The first protocol version without a handshake.
pub const MODERN_VERSION: &str = "2026-07-28";

/// The version the handshake offers; the server may answer with an older one.
pub const LEGACY_VERSION: &str = "2025-11-25";

/// The protocol era of an agreed version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Era {
    /// Agreed through `initialize`: 2024-11-05 to 2025-11-25.
    Legacy,
    /// 2026-07-28 and later: no handshake, every request self-contained.
    Modern,
}

impl Era {
    /// Returns the era `version` belongs to.
    ///
    /// Versions are dates, so they compare as text.
    pub fn of(version: &str) -> Self {
        if version >= MODERN_VERSION {
            Self::Modern
        } else {
            Self::Legacy
        }
    }

    /// Returns its label in the app.
    pub fn label(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy",
            Self::Modern => "Modern",
        }
    }
}

/// Returns how `rmcp` starts a session in `mode`.
pub(crate) fn lifecycle(mode: ProtocolMode) -> ClientLifecycleMode {
    match mode {
        ProtocolMode::Legacy => ClientLifecycleMode::Initialize,
        ProtocolMode::Modern => ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        },
        // Discovery asks for the modern version alone: a discover lifecycle
        // at a legacy version belongs to neither era. A server without it
        // gets the handshake instead.
        ProtocolMode::Auto => ClientLifecycleMode::Auto {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            legacy_version: Some(ProtocolVersion::V_2025_11_25),
        },
    }
}

/// Whether an Auto start that failed with `error` should try the handshake.
///
/// It would run on a fresh transport. `rmcp` falls back by itself when the
/// server does not answer `server/discover`. It does not when the server
/// answers without a version this client prefers.
pub(crate) fn falls_back(error: &ClientInitializeError) -> bool {
    matches!(
        error,
        ClientInitializeError::NoCompatibleProtocolVersion { .. }
    )
}

/// Returns a failed start in words, for a session started in `mode`.
pub(crate) fn describe(error: &ClientInitializeError, mode: ProtocolMode) -> String {
    match error {
        ClientInitializeError::NoCompatibleProtocolVersion {
            client_supported,
            server_supported,
        } => {
            let hint = if mode == ProtocolMode::Modern {
                " (choose Legacy or Auto)"
            } else {
                ""
            };
            format!(
                "the server supports protocol {}, not {}{hint}",
                versions(server_supported),
                versions(client_supported)
            )
        }
        ClientInitializeError::JsonRpcError(data) => describe_rpc(data, mode),
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => format!(
            "the server did not answer server/discover ({}), and the initialize handshake failed: {}",
            describe(discover, ProtocolMode::Auto),
            describe(fallback, ProtocolMode::Legacy)
        ),
        ClientInitializeError::ConnectionClosed(awaited) => match awaited_answer(awaited) {
            Some(request) => went_away(request),
            None => error.to_string(),
        },
        ClientInitializeError::TransportError {
            error: failure,
            context,
        } => {
            let cause = crate::error::transport_cause(failure);
            if let Some(request) = first_send(context) {
                // A pipe that broke under the first request is a server that
                // went away before it read it. One that goes away just after
                // reading it is told the same way. Which of the two a process
                // that exits while starting meets is a matter of timing.
                return if crate::error::broken_pipe(failure) {
                    went_away(request)
                } else {
                    cause
                };
            }
            // The step names what failed after the server answered, which
            // the cause alone (`broken pipe`) does not.
            let step = match context.strip_prefix("send ") {
                Some(what) => format!("sending the {what}"),
                None => context.to_string(),
            };
            let answered = match context.as_ref() {
                "send initialized notification" => " the initialize request",
                _ => "",
            };
            format!("the server answered{answered}, then {step} failed: {cause}")
        }
        other => other.to_string(),
    }
}

/// Whether a start that failed with `error` met a server.
///
/// A transport that failed to carry the first request met a server that could
/// not be reached. A broken pipe is the exception: it had a server at its other
/// end, which went away. One that failed later met a server that answered.
pub(crate) fn reached(error: &ClientInitializeError) -> bool {
    match error {
        ClientInitializeError::TransportError { error, context } => {
            first_send(context).is_none() || crate::error::broken_pipe(error)
        }
        _ => true,
    }
}

/// Returns the start's first request, when `context` is the sending of it.
///
/// `context` is where `rmcp` says a transport failed during a start. The
/// sending comes before any answer.
fn first_send(context: &str) -> Option<&'static str> {
    match context {
        "send initialize request" => Some(INITIALIZE),
        "send discover request" => Some(DISCOVER),
        _ => None,
    }
}

/// Returns the start's first request, when `awaited` is the answer to it.
///
/// `awaited` is the answer `rmcp` says a start was waiting for as the
/// connection closed.
fn awaited_answer(awaited: &str) -> Option<&'static str> {
    match awaited {
        "initialize response" => Some(INITIALIZE),
        "discover response" => Some(DISCOVER),
        _ => None,
    }
}

/// The handshake's first request, as a failed start names it.
const INITIALIZE: &str = "the initialize request";

/// The modern start's first request, as a failed start names it.
const DISCOVER: &str = "server/discover";

/// Returns the words for a server that went away before it answered `request`.
///
/// `request` is the first of the start. Over stdio, the server is a process
/// that exited while starting.
fn went_away(request: &str) -> String {
    format!("the server closed the connection before answering {request}")
}

fn describe_rpc(data: &ErrorData, mode: ProtocolMode) -> String {
    let code = data.code;
    let message = &data.message;
    if code == ErrorCode::UNSUPPORTED_PROTOCOL_VERSION {
        let supported = data
            .data
            .as_ref()
            .and_then(|data| data.get("supported"))
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|list| !list.is_empty());
        match supported {
            Some(list) => format!(
                "the server does not support the requested protocol version; it supports {list} ({message})"
            ),
            None => {
                format!("the server does not support the requested protocol version ({message})")
            }
        }
    } else if code == ErrorCode::HEADER_MISMATCH {
        format!("the server found the request's headers and body disagree: {message}")
    } else if code == ErrorCode::MISSING_REQUIRED_CLIENT_CAPABILITY {
        let wanted = data
            .data
            .as_ref()
            .map(|data| format!(" {data}"))
            .unwrap_or_default();
        format!(
            "the server requires a client capability this client does not declare: {message}{wanted}"
        )
    } else if mode == ProtocolMode::Modern {
        format!(
            "the server did not answer server/discover, so it may only speak the initialize handshake (choose Legacy or Auto): error {}: {message}",
            code.0
        )
    } else {
        format!("error {}: {message}", code.0)
    }
}

fn versions(list: &[ProtocolVersion]) -> String {
    if list.is_empty() {
        return "no version".into();
    }
    list.iter()
        .map(ProtocolVersion::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
