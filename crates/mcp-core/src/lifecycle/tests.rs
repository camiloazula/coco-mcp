//! Which era a server's first answer means, and how each one starts.

use super::*;
use serde_json::json;

#[test]
fn versions_belong_to_their_era() {
    assert_eq!(Era::of("2024-11-05"), Era::Legacy);
    assert_eq!(Era::of(LEGACY_VERSION), Era::Legacy);
    assert_eq!(Era::of(MODERN_VERSION), Era::Modern);
    assert_eq!(Era::of("2027-01-01"), Era::Modern);
    assert_eq!(ProtocolVersion::V_2026_07_28.as_str(), MODERN_VERSION);
    assert_eq!(ProtocolVersion::V_2025_11_25.as_str(), LEGACY_VERSION);
}

#[test]
fn each_mode_starts_its_own_way() {
    assert_eq!(
        lifecycle(ProtocolMode::Legacy),
        ClientLifecycleMode::Initialize
    );
    assert!(matches!(
        lifecycle(ProtocolMode::Modern),
        ClientLifecycleMode::Discover { preferred_versions } if preferred_versions == [ProtocolVersion::V_2026_07_28]
    ));
    assert!(matches!(
        lifecycle(ProtocolMode::Auto),
        ClientLifecycleMode::Auto { preferred_versions, legacy_version: Some(legacy) }
            if preferred_versions == [ProtocolVersion::V_2026_07_28] && legacy == ProtocolVersion::V_2025_11_25
    ));
}

fn rpc(code: ErrorCode, data: Option<Value>) -> ClientInitializeError {
    ClientInitializeError::JsonRpcError(ErrorData::new(code, "refused", data))
}

#[test]
fn protocol_errors_are_put_into_words() {
    let unsupported = describe(
        &rpc(
            ErrorCode::UNSUPPORTED_PROTOCOL_VERSION,
            Some(json!({"supported": ["2026-07-28"]})),
        ),
        ProtocolMode::Legacy,
    );
    assert!(
        unsupported.contains("it supports 2026-07-28"),
        "{unsupported}"
    );

    let header = describe(&rpc(ErrorCode::HEADER_MISMATCH, None), ProtocolMode::Modern);
    assert!(header.contains("headers and body disagree"), "{header}");

    let capability = describe(
        &rpc(
            ErrorCode::MISSING_REQUIRED_CLIENT_CAPABILITY,
            Some(json!({"sampling": {}})),
        ),
        ProtocolMode::Modern,
    );
    assert!(capability.contains("does not declare"), "{capability}");
    assert!(capability.contains("sampling"), "{capability}");

    let legacy_server = describe(
        &rpc(ErrorCode::METHOD_NOT_FOUND, None),
        ProtocolMode::Modern,
    );
    assert!(legacy_server.contains("Legacy or Auto"), "{legacy_server}");
    let plain = describe(
        &rpc(ErrorCode::METHOD_NOT_FOUND, None),
        ProtocolMode::Legacy,
    );
    assert_eq!(plain, "error -32601: refused");
}

#[test]
fn a_version_mismatch_names_both_sides() {
    let error = ClientInitializeError::NoCompatibleProtocolVersion {
        client_supported: vec![ProtocolVersion::V_2026_07_28],
        server_supported: vec![ProtocolVersion::V_2025_06_18, ProtocolVersion::V_2025_11_25],
    };
    assert!(falls_back(&error));
    assert_eq!(
        describe(&error, ProtocolMode::Modern),
        "the server supports protocol 2025-06-18, 2025-11-25, not 2026-07-28 (choose Legacy or Auto)"
    );
    assert_eq!(
        describe(&error, ProtocolMode::Auto),
        "the server supports protocol 2025-06-18, 2025-11-25, not 2026-07-28"
    );
    assert!(!falls_back(&rpc(ErrorCode::METHOD_NOT_FOUND, None)));
}

fn transport(kind: std::io::ErrorKind, context: &'static str) -> ClientInitializeError {
    ClientInitializeError::TransportError {
        error: rmcp::transport::DynamicTransportError::from_parts(
            "test",
            std::any::TypeId::of::<()>(),
            Box::new(std::io::Error::from(kind)),
        ),
        context: context.into(),
    }
}

#[test]
fn a_server_never_reached_is_told_by_the_cause() {
    for context in ["send initialize request", "send discover request"] {
        let error = transport(std::io::ErrorKind::ConnectionRefused, context);
        assert!(!reached(&error), "{context}");
        assert_eq!(
            describe(&error, ProtocolMode::Auto),
            "connection refused",
            "{context}"
        );
    }
}

#[test]
fn a_server_that_went_away_is_told_alike_before_and_after_the_first_write() {
    for (send, awaited, words) in [
        (
            "send initialize request",
            "initialize response",
            "the server closed the connection before answering the initialize request",
        ),
        (
            "send discover request",
            "discover response",
            "the server closed the connection before answering server/discover",
        ),
    ] {
        // The server went away before the request was written, or after.
        let before = transport(std::io::ErrorKind::BrokenPipe, send);
        let after = ClientInitializeError::ConnectionClosed(awaited.into());
        for error in [&before, &after] {
            assert!(reached(error), "{error}");
            assert_eq!(describe(error, ProtocolMode::Auto), words, "{error}");
        }
    }
    let later = ClientInitializeError::ConnectionClosed("something else".into());
    assert_eq!(
        describe(&later, ProtocolMode::Legacy),
        "connection closed: something else"
    );
}

#[test]
fn a_server_that_answered_keeps_the_step_that_failed() {
    let error = transport(
        std::io::ErrorKind::BrokenPipe,
        "send initialized notification",
    );
    assert!(reached(&error));
    assert_eq!(
        describe(&error, ProtocolMode::Legacy),
        "the server answered the initialize request, then sending the initialized notification failed: broken pipe"
    );
    let later = transport(std::io::ErrorKind::BrokenPipe, "send something else");
    assert!(reached(&later));
    assert_eq!(
        describe(&later, ProtocolMode::Legacy),
        "the server answered, then sending the something else failed: broken pipe"
    );
    assert!(reached(&rpc(ErrorCode::METHOD_NOT_FOUND, None)));
}

#[test]
fn a_failed_fallback_says_what_both_attempts_met() {
    let error = ClientInitializeError::LegacyFallbackFailed {
        discover: Box::new(rpc(ErrorCode::METHOD_NOT_FOUND, None)),
        fallback: Box::new(rpc(
            ErrorCode::UNSUPPORTED_PROTOCOL_VERSION,
            Some(json!({"supported": ["2026-07-28"]})),
        )),
    };
    let text = describe(&error, ProtocolMode::Auto);
    assert!(text.contains("did not answer server/discover"), "{text}");
    assert!(text.contains("it supports 2026-07-28"), "{text}");
}
