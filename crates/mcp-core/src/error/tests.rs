//! What an error says, and which failures are a refused token.

use super::*;
use rmcp::transport::DynamicTransportError;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, InsufficientScopeError, StreamableHttpError,
};

/// Returns a transport's failure as `rmcp` hands it over, with `error` as its
/// cause.
fn transport(error: impl std::error::Error + Send + Sync + 'static) -> DynamicTransportError {
    DynamicTransportError::from_parts("test", std::any::TypeId::of::<()>(), Box::new(error))
}

/// Returns the HTTP transport's refusal of a request, as it reports a `401`.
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
