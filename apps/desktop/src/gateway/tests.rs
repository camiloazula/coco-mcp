//! The gateway's paths and settings, and its traffic as recorded calls.

use std::collections::BTreeMap;

use mcp_core::{Direction, EventKind};
use mcp_gateway::valid_namespace;
use mcp_store::{CallKind, CallStatus, ServerRecord, Store};
use serde_json::Value;

use super::agent_calls::{UnansweredCall, answer_of, call_of, pending_key};
use super::credentials::new_token;
use super::gateway_settings::PORT_SETTING;
use super::*;

fn record(id: &str, name: &str) -> ServerRecord {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": name,
        "spec": {"transport": "stdio", "command": "x", "args": [], "env": {}},
        "policy": serde_json::to_value(mcp_core::ServerRequestPolicy::default()).unwrap(),
    }))
    .unwrap()
}

#[test]
fn a_namespace_is_made_from_a_name() {
    assert_eq!(default_namespace("Weather API"), "weather-api");
    assert_eq!(default_namespace("  my_server!! v2 "), "my_server-v2");
    assert_eq!(default_namespace("日本語"), "server");
    assert_eq!(default_namespace(&"a".repeat(100)).len(), 64);
    assert!(valid_namespace(&default_namespace("Weather API")));
    assert_eq!(unique_namespace("a", |n| n == "a" || n == "a-2"), "a-3");
}

#[test]
fn servers_are_planned_into_free_paths() {
    let servers = [
        record("1", "Search"),
        record("2", "search"),
        record("3", "Files"),
    ];
    let mut settings = GatewaySettings::default();
    let plan = settings.plan(&servers);
    let paths: Vec<&str> = plan
        .iter()
        .map(|(_, included)| included.namespace.as_str())
        .collect();
    assert_eq!(paths, ["search", "search-2", "files"]);
    assert!(
        plan.iter().all(|(_, included)| included.on),
        "included until switched off"
    );

    // What was chosen is kept; a clash or an invalid path is not.
    settings.servers.insert(
        "3".into(),
        Included {
            on: false,
            namespace: "search".into(),
        },
    );
    settings.servers.insert(
        "2".into(),
        Included {
            on: true,
            namespace: "not valid!".into(),
        },
    );
    let plan = settings.plan(&servers);
    let paths: Vec<&str> = plan
        .iter()
        .map(|(_, included)| included.namespace.as_str())
        .collect();
    assert_eq!(paths, ["search", "search-2", "search-3"]);
    assert!(!plan[2].1.on);
}

#[test]
fn settings_are_read_back() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(
        GatewaySettings::load(&store).unwrap(),
        GatewaySettings::default()
    );
    let mut settings = GatewaySettings {
        on: true,
        port: 7400,
        servers: BTreeMap::new(),
    };
    settings.servers.insert(
        "1".into(),
        Included {
            on: false,
            namespace: "x".into(),
        },
    );
    settings.save(&store).unwrap();
    assert_eq!(GatewaySettings::load(&store).unwrap(), settings);
    // A port that cannot be chosen is not read back either.
    store.set_setting(PORT_SETTING, &80u16).unwrap();
    assert_eq!(GatewaySettings::load(&store).unwrap().port, DEFAULT_PORT);
}

#[test]
fn the_token_is_never_printed() {
    let mut state = GatewayState::default();
    state.running.token = Some("coco_secretsecretsecret1234".into());
    assert_eq!(state.token_hint().as_deref(), Some("coco_••••1234"));
    assert!(!format!("{state:?}").contains("secret"));
    assert_eq!(new_token().len(), "coco_".len() + 64);
}

#[test]
fn what_an_agent_asks_becomes_a_call_as_coco_records_its_own() {
    use serde_json::json;
    let tool = call_of(
        "tools/call",
        Some(&json!({"name": "echo", "arguments": {"a": 1}})),
    );
    assert_eq!(
        tool,
        Some(UnansweredCall {
            kind: CallKind::Tool,
            name: "echo".into(),
            args: json!({"a": 1}),
            seq: 0,
        })
    );
    let resource = call_of("resources/read", Some(&json!({"uri": "mock://x"}))).unwrap();
    assert_eq!(resource.kind, CallKind::Resource);
    assert_eq!(resource.name, "mock://x");
    assert_eq!(
        resource.args,
        json!("mock://x"),
        "the URI, as a read's arguments are"
    );
    let prompt = call_of("prompts/get", Some(&json!({"name": "brief"}))).unwrap();
    assert_eq!(prompt.kind, CallKind::Prompt);
    assert_eq!(prompt.args, Value::Null, "no arguments given");
    // What History does not keep.
    assert_eq!(call_of("tools/list", Some(&json!({}))), None);
    assert_eq!(call_of("ping", None), None);
    assert_eq!(call_of("tools/call", Some(&json!({}))), None, "no name");
    assert_ne!(
        pending_key("a/s1", &json!(1)),
        pending_key("a/s1", &json!("1")),
        "a number id and a string id are two ids"
    );
}

#[test]
fn how_a_server_answers_is_recorded_as_coco_records_its_own() {
    use serde_json::json;
    let response = |result: Value| EventKind::Response {
        direction: Direction::Inbound,
        id: json!(7),
        method: Some("tools/call".into()),
        result,
        elapsed: Some(std::time::Duration::from_millis(12)),
    };
    let answered = response(json!({"content": []}));
    let (id, ok) = answer_of(&answered).unwrap();
    assert_eq!(*id, json!(7));
    assert_eq!((ok.status, ok.error), (CallStatus::Ok, None));
    assert_eq!(ok.elapsed, Some(std::time::Duration::from_millis(12)));
    // A tool's own error is a result, recorded as one.
    let failed = response(json!({"isError": true, "content": []}));
    let (_, tool) = answer_of(&failed).unwrap();
    assert_eq!(tool.status, CallStatus::ToolError);
    assert!(tool.result.is_some());

    let error = |data: Option<Value>| EventKind::Error {
        direction: Direction::Inbound,
        id: Some(json!("a")),
        method: Some("resources/read".into()),
        code: -32002,
        message: "Resource not found".into(),
        data,
        elapsed: None,
    };
    let plain = error(None);
    let (id, bare) = answer_of(&plain).unwrap();
    assert_eq!(*id, json!("a"), "a string id is its own");
    assert_eq!(bare.status, CallStatus::Failed);
    assert_eq!(
        bare.error.as_deref(),
        Some("server error -32002: Resource not found")
    );
    assert_eq!(
        bare.result, None,
        "no data, no result, as for a call made in Coco"
    );
    let detailed = error(Some(json!({"uri": "x://y"})));
    let (_, with) = answer_of(&detailed).unwrap();
    assert_eq!(with.result.unwrap()["data"]["uri"], "x://y");

    // What is not an answer, or is the agent's own, is not one.
    let request = EventKind::Request {
        direction: Direction::Outbound,
        id: json!(1),
        method: "tools/call".into(),
        params: None,
    };
    assert!(answer_of(&request).is_none());
    let from_agent = EventKind::Response {
        direction: Direction::Outbound,
        id: json!(1),
        method: None,
        result: json!({}),
        elapsed: None,
    };
    assert!(
        answer_of(&from_agent).is_none(),
        "an answer to the server's request"
    );
}
