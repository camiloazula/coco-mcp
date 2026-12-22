//! What a snapshot keeps of a server's lists, and its digest.

use super::*;
use serde_json::json;

fn sample() -> Snapshot {
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "mock", "version": "1.0"},
        "capabilities": {"tools": {"listChanged": true}},
        "tools": [{
            "name": "echo",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
            "customField": 42
        }],
        "prompts": [{"name": "greet", "arguments": [{"name": "who", "required": true}]}],
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap()
}

#[test]
fn unknown_fields_survive_round_trip() {
    let snap = sample();
    assert_eq!(snap.tools[0].extra["customField"], 42);
    let back: Snapshot = serde_json::from_value(serde_json::to_value(&snap).unwrap()).unwrap();
    assert_eq!(back, snap);
}

#[test]
fn digest_ignores_taken_at_and_key_order() {
    let original = sample();
    let mut reordered = sample();
    reordered.taken_at = OffsetDateTime::UNIX_EPOCH;
    assert_eq!(original.digest(), reordered.digest());

    let mut described = sample();
    described.tools[0].input_schema =
        json!({"properties": {"text": {"type": "string"}}, "type": "object"});
    assert_eq!(original.digest(), described.digest());

    let mut other = sample();
    other.tools[0].description = Some("changed".into());
    assert_ne!(original.digest(), other.digest());
}

#[test]
fn list_failures_round_trip_and_stay_out_of_the_digest() {
    let complete = sample();
    let mut partial = sample();
    partial.list_failures.push(ListFailure {
        method: "resources/list".into(),
        error: "server error -32603: resources are unavailable".into(),
    });
    let json = serde_json::to_value(&partial).unwrap();
    assert_eq!(json["listFailures"][0]["method"], "resources/list");
    let back: Snapshot = serde_json::from_value(json).unwrap();
    assert_eq!(back, partial);
    assert!(back.list_failed("resources/list"));
    assert!(!back.list_failed("tools/list"));
    assert_eq!(partial.digest(), complete.digest());

    // A method this version does not know still parses.
    let mut unknown = serde_json::to_value(&complete).unwrap();
    unknown["listFailures"] = json!([{"method": "widgets/list", "error": "boom"}]);
    let parsed: Snapshot = serde_json::from_value(unknown).unwrap();
    assert!(parsed.list_failed("widgets/list"));
}

#[test]
fn a_complete_snapshot_has_no_list_failures_field() {
    let json = serde_json::to_value(sample()).unwrap();
    assert!(json.get("listFailures").is_none(), "{json}");
}

#[test]
fn helpers_find_items() {
    let snap = sample();
    assert_eq!(snap.server_name(), Some("mock"));
    assert!(snap.has_capability("tools"));
    assert!(!snap.has_capability("resources"));
    assert!(snap.tool("echo").is_some());
    assert!(snap.prompt("greet").is_some());
    assert!(snap.resource("x").is_none());
}

#[test]
fn display_names_follow_the_spec_order() {
    let tool = |value: Value| serde_json::from_value::<Tool>(value).unwrap();
    let schema = json!({"type": "object"});
    let bare = tool(json!({"name": "echo", "inputSchema": schema}));
    assert_eq!(bare.display_name(), "echo");
    let annotated = tool(json!({
        "name": "echo", "inputSchema": schema, "annotations": {"title": "Echo (hint)"}
    }));
    assert_eq!(annotated.display_name(), "Echo (hint)");
    let titled = tool(json!({
        "name": "echo", "title": "Echo", "inputSchema": schema,
        "annotations": {"title": "Echo (hint)"}
    }));
    assert_eq!(titled.display_name(), "Echo");

    let resource: Resource =
        serde_json::from_value(json!({"uri": "mock://a", "name": "a.txt"})).unwrap();
    assert_eq!(resource.display_name(), "a.txt", "the name, never the URI");
    let template: ResourceTemplate = serde_json::from_value(
        json!({"uriTemplate": "mock://{id}", "name": "item", "title": "Item"}),
    )
    .unwrap();
    assert_eq!(template.display_name(), "Item");
    assert_eq!(sample().prompts[0].display_name(), "greet");
}
