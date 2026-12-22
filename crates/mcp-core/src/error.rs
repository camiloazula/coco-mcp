//! Error type for `mcp-core`.

use std::time::Duration;

/// Errors produced by the core client.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server spec could not be turned into a transport.
    #[error("invalid server spec: {0}")]
    InvalidSpec(String),
    /// Transport-level failure (spawn, connect, I/O).
    #[error("transport error: {0}")]
    Transport(String),
    /// The session did not start: the handshake or `server/discover` failed.
    #[error("connect failed: {0}")]
    Initialize(String),
    /// The server returned a JSON-RPC error.
    #[error("server error {code}: {message}")]
    Server {
        /// JSON-RPC error code.
        code: i64,
        /// Human-readable message from the server.
        message: String,
        /// Optional structured data.
        data: Option<serde_json::Value>,
    },
    /// The request did not complete in time.
    #[error("request timed out after {0:?}")]
    Timeout(Duration),
    /// The connection is closed.
    #[error("connection closed")]
    Closed,
    /// The caller cancelled the request; the server was told with
    /// `notifications/cancelled`.
    #[error("cancelled")]
    Cancelled,
    /// The server answered `401`/`403`; `challenge` is its `WWW-Authenticate`
    /// header when present.
    ///
    /// Configure auth (bearer or OAuth) and reconnect.
    #[error("authorization required{}", challenge.as_deref().map(|challenge| format!(": {challenge}")).unwrap_or_default())]
    AuthRequired {
        /// The `WWW-Authenticate` challenge, if any.
        challenge: Option<String>,
    },
    /// The credentials to connect with could not be had.
    ///
    /// Either a token is not stored, or an OAuth sign-in did not complete: the
    /// browser flow timed out, was denied, or its metadata could not be read.
    /// The server was not asked.
    #[error("credentials unavailable: {0}")]
    Credentials(String),
    /// Arguments were not acceptable before sending.
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),
    /// Something asked of the client was turned down.
    ///
    /// An input request the policy refuses, or a subscription the server did
    /// not accept.
    #[error("refused: {0}")]
    Refused(String),
    /// The server kept answering `input_required` past the round limit.
    #[error("the server still asked for input after {0} rounds")]
    InputRounds(usize),
    /// JSON (de)serialization failure.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// Whether the server said the resource does not exist.
    ///
    /// From 2026-07-28 on it says so with `-32602` and the URI in its data;
    /// older servers use `-32002`.
    pub fn is_resource_not_found(&self) -> bool {
        match self {
            Self::Server { code: -32002, .. } => true,
            Self::Server {
                code: -32602, data, ..
            } => data.as_ref().and_then(|data| data.get("uri")).is_some(),
            _ => false,
        }
    }
}

impl From<rmcp::ServiceError> for Error {
    fn from(error: rmcp::ServiceError) -> Self {
        match error {
            rmcp::ServiceError::McpError(data) => Self::Server {
                code: i64::from(data.code.0),
                message: data.message.into_owned(),
                data: data.data,
            },
            rmcp::ServiceError::TransportClosed => Self::Closed,
            rmcp::ServiceError::Timeout { timeout } => Self::Timeout(timeout),
            // A `401`/`403` to a request of a running session: the token was
            // refused or has expired since the handshake.
            rmcp::ServiceError::TransportSend(error) => match auth_header(&error) {
                Some(header) => Self::AuthRequired {
                    challenge: challenge(header),
                },
                None => Self::Transport(transport_cause(&error)),
            },
            other => Self::Transport(other.to_string()),
        }
    }
}

/// Finds the `WWW-Authenticate` header of a refusal behind a transport error.
///
/// The server answered with `401`, or with `403` for a scope the token lacks.
/// The refusal may sit anywhere in the error's chain of causes. Any other
/// failure gives `None`.
fn auth_header<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a str> {
    use rmcp::transport::streamable_http_client::{AuthRequiredError, InsufficientScopeError};
    causes(error).find_map(|cause| {
        if let Some(auth) = cause.downcast_ref::<AuthRequiredError>() {
            return Some(auth.www_authenticate_header.as_str());
        }
        let scope = cause.downcast_ref::<InsufficientScopeError>()?;
        Some(scope.www_authenticate_header.as_str())
    })
}

/// Returns a `WWW-Authenticate` header as a challenge: an empty one is none.
pub(crate) fn challenge(header: &str) -> Option<String> {
    let header = header.trim();
    (!header.is_empty()).then(|| header.to_owned())
}

/// Returns what went wrong under a transport's failure, in its own words.
///
/// This is the innermost cause, such as `connection refused`. The layers above
/// it only say where it happened (`error sending request for url (…)`).
pub(crate) fn transport_cause(error: &(dyn std::error::Error + 'static)) -> String {
    plain(&causes(error).last().unwrap_or(error).to_string())
}

/// Whether a broken pipe is behind a transport's failure.
///
/// The other end of the transport was there and has closed it, as a child
/// process that exited closes its stdin. Windows' two errors for it are the
/// same kind.
pub(crate) fn broken_pipe(error: &(dyn std::error::Error + 'static)) -> bool {
    causes(error).any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

/// Returns `error` and its causes, outermost first.
///
/// The HTTP transport does not chain its client's error as a cause, so the walk
/// steps into it by hand.
fn causes<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> impl Iterator<Item = &'a (dyn std::error::Error + 'static)> {
    use rmcp::transport::streamable_http_client::StreamableHttpError;
    std::iter::successors(Some(error), |cause| {
        cause.source().or_else(|| {
            match cause.downcast_ref::<StreamableHttpError<reqwest::Error>>()? {
                StreamableHttpError::Client(client) => Some(client as _),
                _ => None,
            }
        })
    })
}

/// Returns an operating system's error text as a clause.
///
/// `Connection refused (os error 61)` reads as `connection refused`. An acronym
/// keeps its case. Only a trailing OS error is dropped: a parenthesis after it
/// is kept.
fn plain(text: &str) -> String {
    let text = text
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" (os error "))
        .filter(|(_, code)| !code.is_empty() && code.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(text, |(clause, _)| clause);
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => first
            .to_lowercase()
            .chain(text[first.len_utf8()..].chars())
            .collect(),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests;
