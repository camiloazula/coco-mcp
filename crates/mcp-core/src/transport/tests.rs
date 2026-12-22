//! What the transport records of the messages and errors that cross it.

use super::*;
use crate::event::EventCategory;
use serde_json::json;

#[test]
fn a_server_on_this_machine_is_known_by_its_address() {
    for url in [
        "http://127.0.0.1:9/mcp",
        "http://localhost:3000/mcp",
        "http://LOCALHOST/mcp",
        "http://[::1]:8080/mcp",
    ] {
        assert!(is_loopback(url), "{url}");
    }
    for url in [
        "https://example.com/mcp",
        "http://10.0.0.2/mcp",
        "not a url",
    ] {
        assert!(!is_loopback(url), "{url}");
    }
}

#[test]
fn request_then_response_yields_elapsed_and_method() {
    let sink = EventSink::new(16);
    let mut rx = sink.subscribe();
    let inflight = Mutex::new(HashMap::new());
    record(
        &json!({"jsonrpc":"2.0","id":7,"method":"tools/list","params":{}}),
        Direction::Outbound,
        &sink,
        &inflight,
    );
    record(
        &json!({"jsonrpc":"2.0","id":7,"result":{"tools":[]}}),
        Direction::Inbound,
        &sink,
        &inflight,
    );
    let request = rx.try_recv().unwrap();
    assert_eq!(request.kind.category(), EventCategory::Request);
    let response = rx.try_recv().unwrap();
    match response.kind {
        EventKind::Response {
            method, elapsed, ..
        } => {
            assert_eq!(method.as_deref(), Some("tools/list"));
            assert!(elapsed.is_some());
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(inflight.lock().unwrap().is_empty());
}

#[test]
fn a_request_given_up_on_no_longer_holds_the_keepalive() {
    let sink = EventSink::new(16);
    let traced = TracedTransport::new((), sink.clone());
    let heard = traced.heard();
    for id in [json!(7), json!("abc")] {
        record(
            &json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{}}),
            Direction::Outbound,
            &sink,
            &traced.inflight,
        );
        assert!(heard.awaiting_server(), "{id} is in the server's hands");
        heard.forget(&id.to_string());
        assert!(!heard.awaiting_server(), "{id} was given up on");
    }
}

#[test]
fn a_stderr_line_is_cut_at_the_limit_and_says_so() {
    assert_eq!(stderr_line(b"plain\r", 0), "plain");
    assert_eq!(stderr_line(b"head", 3), "head … [3 more bytes]");
    assert_eq!(stderr_line(&[0xff, b'x'], 0), "\u{FFFD}x");
}

#[test]
fn notification_and_error_are_classified() {
    let sink = EventSink::new(16);
    let mut rx = sink.subscribe();
    let inflight = Mutex::new(HashMap::new());
    record(
        &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        Direction::Outbound,
        &sink,
        &inflight,
    );
    record(
        &json!({"jsonrpc":"2.0","id":"a","error":{"code":-32601,"message":"nope"}}),
        Direction::Inbound,
        &sink,
        &inflight,
    );
    assert_eq!(
        rx.try_recv().unwrap().kind.category(),
        EventCategory::Notification
    );
    match rx.try_recv().unwrap().kind {
        EventKind::Error { code, message, .. } => {
            assert_eq!(code, -32601);
            assert_eq!(message, "nope");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn check_spec_rejects_bad_urls() {
    assert!(
        check_spec(&ServerSpec::Http {
            url: "ftp://x".into(),
            headers: BTreeMap::default(),
            auth: crate::AuthRef::None,
        })
        .is_err()
    );
    assert!(
        check_spec(&ServerSpec::Http {
            url: "https://example.com/mcp".into(),
            headers: BTreeMap::default(),
            auth: crate::AuthRef::None,
        })
        .is_ok()
    );
}
