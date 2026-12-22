//! Where a log row shows the text filter's match.

use super::*;
use crate::state::{Dir, LogRow};
use serde_json::json;

fn row(method: &str, payload: serde_json::Value) -> LogRow {
    let mut row = LogRow::new(
        time::OffsetDateTime::UNIX_EPOCH,
        Dir::In,
        method.into(),
        payload,
        false,
    );
    row.row_id = 7;
    row
}

#[test]
fn a_match_near_the_start_of_the_preview_is_marked_there() {
    let row = row("tools/list", json!({ "tools": [{ "name": "Add" }] }));
    let (shown, hit) = body(&row, "add").unwrap();
    assert_eq!(shown.as_ref(), row.body);
    assert_eq!(&shown[hit], "Add");
}

#[test]
fn a_match_deep_in_the_payload_is_shown_around_it() {
    let filler = "x".repeat(500);
    let row = row(
        "resources/list",
        json!({ "filler": filler, "uri": "mock://text/Hello" }),
    );
    assert!(!row.body.contains("Hello"), "past the preview");
    let (shown, hit) = body(&row, "hello").unwrap();
    assert_eq!(&shown[hit], "Hello");
    assert!(shown.starts_with('…') && shown.contains("mock://text/Hello"));

    // A string payload is read as its own text, not as JSON.
    let line = format!("{} said \"Hello\" twice", "y".repeat(300));
    let stderr = self::row("stderr", json!(line));
    let (shown, hit) = body(&stderr, "said \"hello\"").unwrap();
    assert_eq!(&shown[hit], "said \"Hello\"");
}

#[test]
fn a_match_in_the_method_alone_leaves_the_body_as_it_is() {
    let row = row("tools/list", json!({ "cursor": null }));
    assert!(row.matches("tools/"));
    assert_eq!(body(&row, "tools/"), None);
}

#[test]
fn the_cells_are_made_once_and_go_with_their_rows() {
    let server = SharedString::from("a");
    let row = row("ping", json!({ "note": "Hello" }));
    let mut hits = Hits::default();
    assert_eq!(hits.body(&server, "", &row), None, "no filter, no cell");
    assert!(hits.bodies.is_empty());
    assert!(hits.body(&server, "hello", &row).is_some());
    assert_eq!(hits.bodies.len(), 1);

    // Rows of another server's log share ids and nothing else.
    hits.forget(&Gone::LogRows {
        server_id: "b".into(),
        before: 100,
    });
    assert_eq!(hits.bodies.len(), 1);
    hits.forget(&Gone::LogRows {
        server_id: "a".into(),
        before: 8,
    });
    assert!(hits.bodies.is_empty());

    // Another filter, or another server, starts over.
    hits.body(&server, "hello", &row);
    hits.body(&server, "hell", &row);
    assert_eq!((hits.needle.as_str(), hits.bodies.len()), ("hell", 1));
    hits.forget(&Gone::Server {
        id: "a".into(),
        calls: vec![],
    });
    assert!(hits.server.is_none() && hits.bodies.is_empty());
}

#[test]
fn the_empty_drawer_names_every_filter_in_force() {
    let all = LogFilter::All;
    assert_eq!(empty_text(all, None, ""), "No messages yet");
    assert_eq!(
        empty_text(LogFilter::Errors, None, ""),
        "No errors messages"
    );
    assert_eq!(
        empty_text(all, Some("warning"), ""),
        "No messages at warning or above"
    );
    assert_eq!(empty_text(all, None, "Foo"), "No messages matching \"Foo\"");
    assert_eq!(
        empty_text(LogFilter::Stderr, Some("error"), "x y"),
        "No stderr messages at error or above matching \"x y\""
    );
}
