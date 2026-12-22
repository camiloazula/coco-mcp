//! What the model holds and does, one file per subject.

mod connection;
mod history;
mod listing;
mod log_filter;
mod server_log;
mod servers;
mod snapshots;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use mcp_core::{
    ConnectionState, Direction, EventKind, EventSink, ListFailure, ListKind, ProtocolMode,
    ServerSpec, Snapshot,
};
use mcp_store::{CallRecord, Store};
use serde_json::{Value, json};

use super::AppState;
use super::incoming::log_row;
use super::log_row::LogRow;
use super::server_entry::{ServerEntry, Status};
use super::server_form::demo_record;
use crate::persistence::{Persistence, SavedServer, Unsaved};

fn demo() -> AppState {
    let mut state = AppState::new(None, None);
    let spec = ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let mut entry = ServerEntry::new(demo_record("weather", spec));
    entry.status = Status::Connected;
    entry.set_snapshot(Some(
        serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "serverInfo": {"name": "weather", "version": "0.4.1"},
            "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
            "tools": [
                {"name": "get_weather", "inputSchema": {"type": "object"}},
                {"name": "get_forecast", "inputSchema": {"type": "object"}},
                {"name": "search_city", "inputSchema": {"type": "object"}}
            ],
            "resources": [{"uri": "weather://stations", "name": "stations"}],
            "resourceTemplates": [{"uriTemplate": "weather://city/{name}", "name": "city"}],
            "prompts": [{"name": "brief"}],
            "takenAt": "2026-09-11T12:00:00Z"
        }))
        .unwrap(),
    ));
    entry.last_call_ms = Some(142);
    state.servers.push(entry);
    state.selected_server = Some(0);
    state
}

fn stderr_row(line: &str) -> LogRow {
    let sink = EventSink::new(8);
    log_row(&sink.emit(EventKind::Stderr { line: line.into() })).unwrap()
}

fn stdio(command: &str) -> ServerSpec {
    ServerSpec::Stdio {
        command: command.into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    }
}

fn bearer(keyring_id: &str) -> ServerSpec {
    ServerSpec::Http {
        url: "https://remote.test/mcp".into(),
        headers: BTreeMap::default(),
        auth: mcp_core::AuthRef::Bearer {
            keyring_id: keyring_id.into(),
        },
    }
}
