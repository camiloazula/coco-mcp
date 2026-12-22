//! What the menu of a log row offers to copy.

use std::collections::BTreeMap;

use super::*;
use crate::state::{LOG_PAYLOAD_LIMIT, log_row, size_label};
use mcp_core::{Direction, EventKind, EventSink};
use serde_json::{Value, json};

fn http() -> ServerSpec {
    ServerSpec::Http {
        url: "https://api.example.com/mcp".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::Bearer {
            keyring_id: "remote-token".into(),
        },
    }
}

fn stdio() -> ServerSpec {
    ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    }
}

fn request(params: Value) -> LogRow {
    let sink = EventSink::new(8);
    log_row(&sink.emit(EventKind::Request {
        direction: Direction::Outbound,
        id: json!(1),
        method: "tools/call".into(),
        params: Some(params),
    }))
    .unwrap()
}

fn labels(entries: &[MenuEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.label.as_ref()).collect()
}

fn text<'a>(entries: &'a [MenuEntry], label: &str) -> &'a str {
    &entries
        .iter()
        .find(|entry| entry.label == label)
        .unwrap()
        .text
}

#[test]
fn a_request_to_an_http_server_copies_four_ways() {
    let row = request(json!({"name": "get_weather", "arguments": {"city": "Paris"}}));
    let entries = row_entries(&row, &http());
    assert_eq!(
        labels(&entries),
        [
            "Copy message",
            "Copy as JSON-RPC",
            "Copy as curl",
            "Copy line"
        ]
    );
    let message: Value = serde_json::from_str(text(&entries, "Copy message")).unwrap();
    assert_eq!(message["arguments"]["city"], "Paris");
    let frame: Value = serde_json::from_str(text(&entries, "Copy as JSON-RPC")).unwrap();
    assert_eq!(frame["id"], json!(1));
    assert_eq!(frame["method"], "tools/call");
    let curl = text(&entries, "Copy as curl");
    assert!(curl.contains("$MCP_TOKEN"), "{curl}");
    assert!(curl.contains(r#""method":"tools/call""#), "{curl}");
    assert_eq!(
        text(&entries, "Copy line"),
        format!("{} → tools/call {}", row.time, row.body)
    );
}

#[test]
fn only_a_frame_sent_to_an_http_server_copies_as_curl() {
    let entries = row_entries(&request(json!({})), &stdio());
    assert_eq!(
        labels(&entries),
        ["Copy message", "Copy as JSON-RPC", "Copy line"],
        "a stdio server has no endpoint"
    );
    let sink = EventSink::new(8);
    let stderr = log_row(&sink.emit(EventKind::Stderr {
        line: "booting".into(),
    }))
    .unwrap();
    let entries = row_entries(&stderr, &http());
    assert_eq!(
        labels(&entries),
        ["Copy message", "Copy line"],
        "stderr was never a frame"
    );
    assert_eq!(
        text(&entries, "Copy line"),
        format!("{} · stderr booting", stderr.time)
    );
}

#[test]
fn a_truncated_row_names_its_size_in_every_entry() {
    let blob = "x".repeat(LOG_PAYLOAD_LIMIT * 3);
    let row = request(json!({"name": "upload", "arguments": {"blob": blob}}));
    let size = size_label(row.truncated.expect("over the limit"));
    let entries = row_entries(&row, &http());
    assert_eq!(
        labels(&entries),
        ["Copy message", "Copy as JSON-RPC", "Copy line"],
        "the head alone would send another request"
    );
    for entry in &entries {
        assert!(entry.text.contains(&size), "{} lacks {size}", entry.label);
    }
    for label in ["Copy message", "Copy as JSON-RPC"] {
        assert!(text(&entries, label).contains("originalBytes"), "{label}");
    }
}
