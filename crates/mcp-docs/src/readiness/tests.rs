//! The gaps the readiness check finds, and what it says of them.

use super::*;
use mcp_core::{ListFailure, Tool};
use serde_json::{Map, json};
use time::OffsetDateTime;

fn tool(name: &str, description: Option<&str>, schema: serde_json::Value) -> Tool {
    Tool {
        name: name.into(),
        title: None,
        description: description.map(Into::into),
        input_schema: schema,
        output_schema: None,
        annotations: None,
        extra: Map::new(),
    }
}

fn snapshot() -> Snapshot {
    Snapshot {
        protocol_version: "2025-11-25".into(),
        server_info: json!({"name": "s", "version": "1"}),
        capabilities: json!({"tools": {}}),
        instructions: None,
        tools: vec![
            tool(
                "ok",
                Some("Fine"),
                json!({"type": "object", "properties": {
                    "a": {"type": "string", "description": "A"}
                }}),
            ),
            tool(
                "bare",
                None,
                json!({"type": "object", "properties": {
                    "x": {"type": "string"}, "y": {"type": "integer"}
                }}),
            ),
        ],
        resources: vec![],
        resource_templates: vec![],
        prompts: vec![],
        list_failures: vec![ListFailure {
            method: list_method::PROMPTS.into(),
            error: "boom".into(),
        }],
        taken_at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[test]
fn finds_the_gaps_in_order() {
    let ready = readiness(&snapshot(), Sections::default());
    assert_eq!(ready.summary(), "2 tools");
    let lines: Vec<String> = ready.gaps.iter().map(Gap::text).collect();
    assert_eq!(
        lines,
        [
            "prompts/list failed when this snapshot was taken, so its section is empty: boom",
            "1 tool has no description: bare",
            "2 parameters of bare have no description: x, y",
        ]
    );
}

#[test]
fn a_section_left_out_has_no_gaps() {
    let sections = Sections {
        tools: false,
        prompts: false,
        ..Sections::default()
    };
    let ready = readiness(&snapshot(), sections);
    assert!(ready.gaps.is_empty());
    assert_eq!(ready.summary(), "Nothing to document");
}

#[test]
fn long_lists_are_cut() {
    let names: Vec<String> = (1..=7).map(|i| format!("t{i}")).collect();
    assert_eq!(list(&names), "t1, t2, t3, t4, t5 and 2 more");
}
