//! How the difference between two snapshots is classified, list by list.

use mcp_core::Snapshot;
use serde_json::{Value, json};

use super::*;

fn snap(tools: Value, prompts: Value, caps: Value) -> Snapshot {
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "s", "version": "1"},
        "capabilities": caps,
        "tools": tools,
        "prompts": prompts,
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap()
}

fn resources(resources: Value, templates: Value) -> Snapshot {
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "s", "version": "1"},
        "capabilities": {"resources": {}},
        "resources": resources,
        "resourceTemplates": templates,
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap()
}

#[test]
fn resources_and_templates() {
    let a = resources(
        json!([
            {"uri": "mock://a", "name": "a", "mimeType": "text/plain"},
            {"uri": "mock://gone", "name": "gone"},
            {"uri": "mock://t", "name": "t", "description": "old"}
        ]),
        json!([
            {"uriTemplate": "mock://item/{id}", "name": "item", "mimeType": "text/plain"},
            {"uriTemplate": "mock://old/{id}", "name": "old"},
            {"uriTemplate": "mock://doc/{id}", "name": "doc", "mimeType": "text/plain"}
        ]),
    );
    let b = resources(
        json!([
            {"uri": "mock://a", "name": "a", "mimeType": "application/json"},
            {"uri": "mock://t", "name": "t", "description": "new"},
            {"uri": "mock://new", "name": "new"}
        ]),
        json!([
            {"uriTemplate": "mock://item/{id}", "name": "item", "title": "Item", "mimeType": "text/plain"},
            {"uriTemplate": "mock://fresh/{id}", "name": "fresh"},
            {"uriTemplate": "mock://doc/{id}", "name": "doc", "mimeType": "text/markdown"}
        ]),
    );
    let d = diff(Some(&a), &b);
    let severity = |name: &str, summary: &str| {
        d.changes()
            .iter()
            .find(|c| c.name == name && c.summary == summary)
            .map(|c| c.severity)
    };
    let breaking = Some(Severity::Breaking);
    assert_eq!(severity("mock://gone", "resource removed"), breaking);
    assert_eq!(severity("mock://a", "mime type changed"), breaking);
    assert_eq!(
        severity("mock://old/{id}", "resource template removed"),
        breaking
    );
    assert_eq!(severity("mock://doc/{id}", "mime type changed"), breaking);
    let compatible = Some(Severity::Compatible);
    assert_eq!(severity("mock://new", "resource added"), compatible);
    assert_eq!(
        severity("mock://fresh/{id}", "resource template added"),
        compatible
    );
    let cosmetic = Some(Severity::Cosmetic);
    assert_eq!(
        severity("mock://t", "name or description changed"),
        cosmetic
    );
    assert_eq!(
        severity("mock://item/{id}", "name or description changed"),
        cosmetic
    );
    assert_eq!((d.breaking, d.compatible, d.cosmetic), (4, 2, 2));
}

#[test]
fn first_and_unchanged() {
    let s = snap(json!([]), json!([]), json!({}));
    assert_eq!(diff(None, &s).outcome, Outcome::First);
    assert_eq!(diff(Some(&s), &s).outcome, Outcome::Unchanged);
    assert_eq!(diff(Some(&s), &s).summary(), "unchanged");
}

#[test]
fn tools_added_removed_and_described() {
    let a = snap(
        json!([{"name": "echo", "description": "old", "inputSchema": {"type": "object"}}, {"name": "gone", "inputSchema": {"type": "object"}}]),
        json!([]),
        json!({"tools": {}}),
    );
    let b = snap(
        json!([{"name": "echo", "description": "new", "inputSchema": {"type": "object"}}, {"name": "fresh", "inputSchema": {"type": "object"}}]),
        json!([]),
        json!({"tools": {}, "logging": {}}),
    );
    let d = diff(Some(&a), &b);
    assert_eq!((d.breaking, d.compatible, d.cosmetic), (1, 2, 1));
    assert!(d.has_breaking());
    let first = &d.changes()[0];
    assert_eq!(
        (first.severity, first.name.as_str(), first.summary.as_str()),
        (Severity::Breaking, "gone", "tool removed")
    );
    assert_eq!(d.summary(), "1 breaking · 2 compatible · 1 cosmetic");
    let json = serde_json::to_value(&d).unwrap();
    assert_eq!(json["outcome"], "changed");
}

#[test]
fn a_list_that_failed_is_not_reported_as_removed() {
    let before = snap(
        json!([{"name": "echo", "inputSchema": {"type": "object"}}]),
        json!([{"name": "p"}]),
        json!({"tools": {}, "prompts": {}}),
    );
    let mut after = snap(json!([]), json!([]), json!({"tools": {}, "prompts": {}}));
    after.list_failures.push(mcp_core::ListFailure {
        method: "tools/list".into(),
        error: "request timed out after 60s".into(),
    });
    let d = diff(Some(&before), &after);
    let summaries: Vec<&str> = d.changes().iter().map(|c| c.summary.as_str()).collect();
    assert!(!summaries.contains(&"tool removed"), "{summaries:?}");
    assert_eq!(summaries, ["prompt removed"], "prompts are still compared");
    assert_eq!(d.skipped, ["tools/list"]);
    assert_eq!(d.summary(), "1 breaking · tools/list not compared");
    assert_eq!(
        serde_json::to_value(&d).unwrap()["skipped"],
        json!(["tools/list"])
    );

    // The same holds with the failure on the earlier side.
    let d = diff(Some(&after), &before);
    let summaries: Vec<&str> = d.changes().iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(summaries, ["prompt added"]);
    assert_eq!(d.skipped, ["tools/list"]);
}

#[test]
fn a_skipped_list_is_named_even_when_nothing_else_changed() {
    // Both sides advertise no tools, so the digests match; the later
    // side never read its tools, so that is not a clean pass.
    let before = snap(json!([]), json!([]), json!({"tools": {}}));
    let mut after = before.clone();
    after.list_failures.push(mcp_core::ListFailure {
        method: "tools/list".into(),
        error: "server error -32603: tools are unavailable".into(),
    });
    let d = diff(Some(&before), &after);
    assert_eq!(d.outcome, Outcome::Unchanged);
    assert_eq!(d.skipped, ["tools/list"]);
    assert_eq!(d.summary(), "unchanged · tools/list not compared");

    let complete = diff(Some(&before), &before);
    assert!(complete.skipped.is_empty());
    assert_eq!(complete.not_compared(), None);
    let json = serde_json::to_value(&complete).unwrap();
    assert!(json.get("skipped").is_none(), "{json}");
    let back: SnapshotDiff = serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}

#[test]
fn prompts_and_capabilities() {
    let a = snap(
        json!([]),
        json!([{"name": "p", "arguments": [{"name": "x"}]}]),
        json!({"prompts": {}, "resources": {}}),
    );
    let b = snap(
        json!([]),
        json!([{"name": "p", "arguments": [{"name": "x", "required": true}, {"name": "y", "required": true}]}]),
        json!({"prompts": {}}),
    );
    let d = diff(Some(&a), &b);
    let summaries: Vec<&str> = d.changes().iter().map(|c| c.summary.as_str()).collect();
    assert!(summaries.contains(&"argument is now required"));
    assert!(summaries.contains(&"required argument added"));
    assert!(summaries.contains(&"capability `resources` removed"));
    assert_eq!(d.breaking, 3);
}
