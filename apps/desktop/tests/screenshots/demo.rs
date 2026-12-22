//! The model behind the screens that need no server.

use std::collections::BTreeMap;

use coco_mcp::state::{AppState, Status};
use mcp_core::{Direction, EventKind, EventSink, ServerSpec};
use serde_json::json;

use crate::harness::log_row;

pub(crate) fn demo_state(connected: bool) -> AppState {
    let mut state = AppState::new(None, None);
    if !connected {
        return state;
    }
    for (name, status) in [
        ("weather", Status::Connected),
        ("files", Status::Off),
        ("github", Status::Error("spawn failed".into())),
    ] {
        let spec = ServerSpec::Stdio {
            command: name.into(),
            args: vec![],
            env: BTreeMap::default(),
            cwd: None,
        };
        state.add_demo_server(name, spec, status);
    }
    let weather = &mut state.servers[0];
    weather.set_snapshot(Some(
        serde_json::from_value(json!({
            "protocolVersion": "2025-06-18",
            "serverInfo": {"name": "weather", "version": "0.4.1"},
            "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
            "tools": [
                {"name": "get_weather", "description": "Returns current conditions for a city. Temperature, humidity, wind and a one-word conditions summary; optionally a 24-hour hourly breakdown.",
                 "inputSchema": {"type": "object", "properties": {"city": {"type": "string"}, "units": {"type": "string", "enum": ["metric", "imperial"]}, "include_hourly": {"type": "boolean", "default": false}}, "required": ["city"]}},
                {"name": "get_forecast", "inputSchema": {"type": "object"}},
                {"name": "list_stations", "inputSchema": {"type": "object"}},
                {"name": "search_city", "inputSchema": {"type": "object"}},
                {"name": "get_alerts", "inputSchema": {"type": "object"}},
                {"name": "get_air_quality", "inputSchema": {"type": "object"}}
            ],
            "resources": [
                {"uri": "weather://stations", "name": "stations", "mimeType": "application/json"},
                {"uri": "weather://readme", "name": "readme", "mimeType": "text/markdown"}
            ],
            "prompts": [{"name": "brief", "arguments": [{"name": "city", "required": true}]}],
            "takenAt": "2026-09-11T12:00:00Z"
        }))
        .unwrap(),
    ));
    weather.last_call_ms = Some(142);
    let sink = EventSink::new(64);
    let events = [
        EventKind::Request {
            direction: Direction::Outbound,
            id: json!(1),
            method: "initialize".into(),
            params: Some(json!({"protocolVersion": "2025-06-18", "capabilities": {}})),
        },
        EventKind::Response {
            direction: Direction::Inbound,
            id: json!(1),
            method: Some("initialize".into()),
            result: json!({"serverInfo": {"name": "weather", "version": "0.4.1"}}),
            elapsed: None,
        },
        EventKind::Notification {
            direction: Direction::Outbound,
            method: "notifications/initialized".into(),
            params: None,
        },
        EventKind::Request {
            direction: Direction::Outbound,
            id: json!(2),
            method: "tools/list".into(),
            params: Some(json!({})),
        },
        EventKind::Response {
            direction: Direction::Inbound,
            id: json!(2),
            method: Some("tools/list".into()),
            result: json!({"tools": [1, 2, 3, 4, 5, 6]}),
            elapsed: None,
        },
        EventKind::Request {
            direction: Direction::Outbound,
            id: json!(3),
            method: "tools/call".into(),
            params: Some(
                json!({"name": "get_weather", "arguments": {"city": "San Francisco", "units": "metric"}}),
            ),
        },
        EventKind::Response {
            direction: Direction::Inbound,
            id: json!(3),
            method: Some("tools/call".into()),
            result: json!({"content": [{"type": "text", "text": "{\"temp\":17.2}"}]}),
            elapsed: None,
        },
        EventKind::Notification {
            direction: Direction::Inbound,
            method: "notifications/message".into(),
            params: Some(json!({"level": "info", "data": "cache miss, fetched upstream"})),
        },
    ];
    for kind in events {
        let event = sink.emit(kind);
        weather.log.push(log_row(&event).unwrap());
    }
    state.selected_server = Some(0);
    state.listing.selected = Some(0);
    state
}
