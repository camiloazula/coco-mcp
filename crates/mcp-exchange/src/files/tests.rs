//! What each exported file holds.

use super::*;
use mcp_store::{CallKind, CallStatus};
use serde_json::json;

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(secs).unwrap()
}

#[test]
fn log_lines_are_one_message_each() {
    let params = json!({"name": "get_weather"});
    let note = json!("spawned");
    let text = log_jsonl(&[
        LogLine {
            at: at(0),
            direction: "out",
            method: "tools/call",
            payload: &params,
        },
        LogLine {
            at: at(61),
            direction: "note",
            method: "stderr",
            payload: &note,
        },
    ]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first["at"], "1970-01-01T00:00:00Z");
    assert_eq!(first["direction"], "out");
    assert_eq!(first["payload"]["name"], "get_weather");
    assert!(text.ends_with('\n'));
}

#[test]
fn history_is_written_oldest_first() {
    let call = |id: &str, secs: i64| CallRecord {
        id: id.to_owned(),
        server_id: "s".into(),
        kind: CallKind::Tool,
        name: "get_weather".into(),
        args: json!({}),
        result: None,
        status: CallStatus::Ok,
        error: None,
        elapsed_ms: 3,
        at: at(secs),
        agent: None,
    };
    // The app keeps history newest first; a file reads better in order.
    let text = history_jsonl(&[call("new", 100), call("old", 1)]);
    let ids: Vec<String> = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["id"].to_string())
        .collect();
    assert_eq!(ids, vec!["\"old\"", "\"new\""]);
}

#[test]
fn a_summary_cannot_break_the_table() {
    let mut snapshot = Snapshot {
        protocol_version: "2025-06-18".into(),
        server_info: json!({"name": "weather"}),
        capabilities: json!({}),
        instructions: None,
        tools: Vec::new(),
        resources: Vec::new(),
        resource_templates: Vec::new(),
        prompts: Vec::new(),
        list_failures: Vec::new(),
        taken_at: at(0),
    };
    let before = snapshot.clone();
    snapshot.instructions = Some("a | b".into());
    let diff = mcp_diff::diff(Some(&before), &snapshot);
    let text = diff_markdown("weather", &diff);
    assert!(text.starts_with("# weather: changes since the last snapshot"));
    for row in text.lines().filter(|line| line.starts_with("| ")) {
        assert_eq!(row.matches(" | ").count(), 3, "{row}");
    }
}

#[test]
fn a_list_that_was_not_compared_is_named() {
    let before = Snapshot {
        protocol_version: "2025-06-18".into(),
        server_info: json!({"name": "weather"}),
        capabilities: json!({"resources": {}}),
        instructions: None,
        tools: Vec::new(),
        resources: Vec::new(),
        resource_templates: Vec::new(),
        prompts: Vec::new(),
        list_failures: Vec::new(),
        taken_at: at(0),
    };
    let mut after = before.clone();
    after.instructions = Some("new".into());
    after.list_failures.push(mcp_core::ListFailure {
        method: mcp_core::list_method::RESOURCES.into(),
        error: "server error -32603: resources are unavailable".into(),
    });
    let text = diff_markdown("weather", &mcp_diff::diff(Some(&before), &after));
    assert!(
        text.contains("\n1 cosmetic · resources/list not compared\n"),
        "{text}"
    );
}

#[test]
fn names_are_derived_from_the_server() {
    assert_eq!(file_name("weather", "log", "jsonl"), "weather-log.jsonl");
    assert_eq!(
        file_name("My Server (2)", "snapshot", "json"),
        "my-server-2-snapshot.json"
    );
    assert_eq!(file_name("", "history", "jsonl"), "history.jsonl");
}
