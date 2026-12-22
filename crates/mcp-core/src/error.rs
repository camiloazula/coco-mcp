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
    /// header when present. Configure auth (bearer or OAuth) and reconnect.
    #[error("authorization required{}", challenge.as_deref().map(|c| format!(": {c}")).unwrap_or_default())]
    AuthRequired {
        /// The `WWW-Authenticate` challenge, if any.
        challenge: Option<String>,
    },
    /// The credentials to connect with could not be had: a token that is
    /// not stored, or an OAuth sign-in that did not complete (the browser
    /// flow timed out, was denied, or its metadata could not be read). The
    /// server was not asked.
    #[error("credentials unavailable: {0}")]
    Credentials(String),
    /// Arguments were not acceptable before sending.
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),
    /// Something asked of the client was turned down: an input request the
    /// policy refuses, or a subscription the server did not accept.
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
    /// Whether the server said the resource does not exist: `-32602` with
    /// the URI in its data from 2026-07-28 on, `-32002` from older servers.
    pub fn is_resource_not_found(&self) -> bool {
        match self {
            Self::Server { code: -32002, .. } => true,
            Self::Server {
                code: -32602, data, ..
            } => data.as_ref().and_then(|d| d.get("uri")).is_some(),
            _ => false,
        }
    }
}

impl From<rmcp::ServiceError> for Error {
    fn from(e: rmcp::ServiceError) -> Self {
        match e {
            rmcp::ServiceError::McpError(data) => Self::Server {
                code: i64::from(data.code.0),
                message: data.message.into_owned(),
                data: data.data,
            },
            rmcp::ServiceError::TransportClosed => Self::Closed,
            rmcp::ServiceError::Timeout { timeout } => Self::Timeout(timeout),
            // A `401`/`403` to a request of a running session: the token was
            // refused or has expired since the handshake.
            rmcp::ServiceError::TransportSend(e) => match auth_header(&e) {
                Some(header) => Self::AuthRequired {
                    challenge: challenge(header),
                },
                None => Self::Transport(transport_cause(&e)),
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
    causes(error).find_map(|e| {
        if let Some(auth) = e.downcast_ref::<AuthRequiredError>() {
            return Some(auth.www_authenticate_header.as_str());
        }
        let scope = e.downcast_ref::<InsufficientScopeError>()?;
        Some(scope.www_authenticate_header.as_str())
    })
}

/// A `WWW-Authenticate` header as a challenge: an empty one is none.
pub(crate) fn challenge(header: &str) -> Option<String> {
    let header = header.trim();
    (!header.is_empty()).then(|| header.to_owned())
}

/// What went wrong under a transport's failure, in its own words: the
/// innermost cause, such as `connection refused`, where the layers above it
/// only say where it happened (`error sending request for url (…)`).
pub(crate) fn transport_cause(error: &(dyn std::error::Error + 'static)) -> String {
    plain(&causes(error).last().unwrap_or(error).to_string())
}

/// Whether a broken pipe is behind a transport's failure: the other end of
/// the transport was there and has closed it, as a child process that exited
/// closes its stdin. Windows' two errors for it are the same kind.
pub(crate) fn broken_pipe(error: &(dyn std::error::Error + 'static)) -> bool {
    causes(error).any(|e| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

/// `error` and its causes, outermost first. The HTTP transport does not
/// chain its client's error as a cause, so the walk steps into it by hand.
fn causes<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> impl Iterator<Item = &'a (dyn std::error::Error + 'static)> {
    use rmcp::transport::streamable_http_client::StreamableHttpError;
    std::iter::successors(Some(error), |e| {
        e.source().or_else(
            || match e.downcast_ref::<StreamableHttpError<reqwest::Error>>()? {
                StreamableHttpError::Client(client) => Some(client as _),
                _ => None,
            },
        )
    })
}

/// An operating system's error text as a clause: `Connection refused (os
/// error 61)` reads as `connection refused`. An acronym keeps its case.
/// Only a trailing OS error is dropped: a parenthesis after it is kept.
fn plain(text: &str) -> String {
    let text = text
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" (os error "))
        .filter(|(_, code)| !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()))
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
mod tests {
    use super::*;
    use rmcp::transport::DynamicTransportError;
    use rmcp::transport::streamable_http_client::{
        AuthRequiredError, InsufficientScopeError, StreamableHttpError,
    };

    /// A transport's failure as `rmcp` hands it over, with `error` as its
    /// cause.
    fn transport(error: impl std::error::Error + Send + Sync + 'static) -> DynamicTransportError {
        DynamicTransportError::from_parts("test", std::any::TypeId::of::<()>(), Box::new(error))
    }

    /// The HTTP transport's refusal of a request, as it reports a `401`.
    fn unauthorized(header: &str) -> DynamicTransportError {
        transport(StreamableHttpError::<reqwest::Error>::AuthRequired(
            AuthRequiredError::new(header.into()),
        ))
    }

    #[test]
    fn a_refusal_is_found_down_the_chain() {
        assert_eq!(
            auth_header(&unauthorized("Bearer")).map(challenge),
            Some(Some("Bearer".to_owned()))
        );
        assert_eq!(
            auth_header(&unauthorized("  ")).map(challenge),
            Some(None),
            "an empty header is no challenge"
        );
        let other = transport(std::io::Error::other("connection refused"));
        assert_eq!(auth_header(&other), None);
    }

    #[test]
    fn a_scope_refusal_mid_session_is_a_refusal() {
        let header = r#"Bearer error="insufficient_scope", scope="mcp:write""#;
        let refused = transport(InsufficientScopeError::new(
            header.into(),
            Some("mcp:write".into()),
        ));
        match Error::from(rmcp::ServiceError::TransportSend(refused)) {
            Error::AuthRequired { challenge } => assert_eq!(challenge.as_deref(), Some(header)),
            other => panic!("not a refusal: {other}"),
        }
    }

    #[test]
    fn a_transport_failure_is_told_by_its_innermost_cause() {
        let refused = transport(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        assert_eq!(transport_cause(&refused), "connection refused");
        assert!(matches!(
            Error::from(rmcp::ServiceError::TransportSend(refused)),
            Error::Transport(cause) if cause == "connection refused"
        ));
        assert_eq!(
            plain("Connection refused (os error 61)"),
            "connection refused"
        );
        assert_eq!(
            plain("Permission denied (os error 13) (path /etc/ssl)"),
            "permission denied (os error 13) (path /etc/ssl)",
            "an OS error in the middle stays, and so does what follows it"
        );
        assert_eq!(
            plain("Is a directory (os error 21) (not a file)"),
            "is a directory (os error 21) (not a file)"
        );
        assert_eq!(
            plain("Broken (os error x)"),
            "broken (os error x)",
            "only a number is an OS error"
        );
        assert_eq!(plain("HTTP 404"), "HTTP 404", "an acronym keeps its case");
        assert_eq!(
            plain("unexpected end of stream"),
            "unexpected end of stream"
        );
    }

    #[test]
    fn a_broken_pipe_is_found_down_the_chain() {
        use std::io::{Error, ErrorKind};
        assert!(broken_pipe(&transport(Error::from(ErrorKind::BrokenPipe))));
        let wrapped = Error::other(transport(Error::from(ErrorKind::BrokenPipe)));
        assert!(broken_pipe(&transport(wrapped)));
        assert!(!broken_pipe(&transport(Error::from(
            ErrorKind::ConnectionRefused
        ))));
        assert!(!broken_pipe(&transport(Error::other("broken pipe"))));
    }

    #[tokio::test]
    async fn an_http_client_error_is_stepped_into() {
        use std::time::Duration;
        // A port bound and released, so nothing listens on it: the connect
        // is refused. No proxy stands in between, and a timeout ends the
        // test should anything answer after all.
        let port = {
            let bound = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            bound.local_addr().unwrap().port()
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let Err(client) = client
            .post(format!("http://127.0.0.1:{port}/mcp"))
            .send()
            .await
        else {
            panic!("nothing listens on port {port}");
        };
        let top = client.to_string();
        let error = transport(StreamableHttpError::Client(client));
        let cause = transport_cause(&error);
        assert!(
            !cause.contains("error sending request"),
            "{cause} from {top}"
        );
        assert!(cause.contains("refused"), "{cause}");
    }

    #[test]
    fn the_other_service_errors_keep_their_kinds() {
        assert!(matches!(
            Error::from(rmcp::ServiceError::TransportClosed),
            Error::Closed
        ));
        assert!(matches!(
            Error::from(rmcp::ServiceError::Timeout {
                timeout: Duration::from_secs(1)
            }),
            Error::Timeout(_)
        ));
    }
}
