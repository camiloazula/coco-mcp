//! What reaches the database and the keyring, and what is said when it does not.

use std::collections::BTreeMap;

use super::*;
use mcp_core::{ServerRequestPolicy, ServerSpec};
use serde_json::json;

fn snapshot(tools: &[&str]) -> Snapshot {
    let tools: Vec<_> = tools
        .iter()
        .map(|name| json!({"name": name, "inputSchema": {"type": "object"}}))
        .collect();
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "weather", "version": "0.4.1"},
        "capabilities": {"tools": {}},
        "tools": tools,
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap()
}

#[test]
fn notes_say_what_is_not_saved() {
    assert_eq!(Persistence::Saved.note(), None);
    assert_eq!(Persistence::Memory.note(), None);
    assert_eq!(
        Persistence::Unavailable("cannot open /x/coco.db: denied".into()).note(),
        Some("not saving · cannot open /x/coco.db: denied".into())
    );
    assert_eq!(
        Persistence::Failed("`weather` was not deleted: disk I/O error".into()).note(),
        Some("`weather` was not deleted: disk I/O error".into())
    );
}

#[test]
fn a_changed_snapshot_is_stored_once() {
    let store = Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let record = store
        .add_server("weather", &spec, &ServerRequestPolicy::default())
        .unwrap();
    let first = snapshot(&["get_weather"]);

    let (diff, error) = compare_and_store(&store, &record.id, &first);
    assert_eq!(error, None);
    assert_eq!(diff.unwrap().outcome, mcp_diff::Outcome::First);
    let (diff, error) = compare_and_store(&store, &record.id, &first);
    assert_eq!(error, None);
    assert_eq!(diff.unwrap().outcome, mcp_diff::Outcome::Unchanged);
    assert_eq!(store.list_snapshots(&record.id, 10).unwrap().len(), 1);

    let (diff, error) = compare_and_store(&store, &record.id, &snapshot(&[]));
    assert_eq!(error, None);
    assert!(diff.unwrap().has_breaking());
    assert_eq!(store.list_snapshots(&record.id, 10).unwrap().len(), 2);
}

#[test]
fn a_partial_snapshot_is_compared_but_not_stored() {
    let store = Store::open_in_memory().unwrap();
    let spec = ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let record = store
        .add_server("weather", &spec, &ServerRequestPolicy::default())
        .unwrap();
    let mut partial = snapshot(&[]);
    partial.list_failures.push(mcp_core::ListFailure {
        method: "tools/list".into(),
        error: "request timed out after 60s".into(),
    });

    let (diff, error) = compare_and_store(&store, &record.id, &partial);
    assert_eq!(error, None);
    assert_eq!(diff.unwrap().outcome, mcp_diff::Outcome::First);
    assert!(store.list_snapshots(&record.id, 10).unwrap().is_empty());

    // Against a stored baseline, the unread tools are not reported removed.
    let (_, error) = compare_and_store(&store, &record.id, &snapshot(&["get_weather"]));
    assert_eq!(error, None);
    let (diff, error) = compare_and_store(&store, &record.id, &partial);
    assert_eq!(error, None);
    let diff = diff.unwrap();
    assert!(!diff.has_breaking());
    assert_eq!(diff.skipped, ["tools/list"]);
    assert_eq!(store.list_snapshots(&record.id, 10).unwrap().len(), 1);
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

#[test]
fn a_server_the_database_refuses_leaves_the_keyring_as_it_was() {
    let store = Store::open_in_memory().unwrap();
    let secrets = mcp_auth::MemoryStore::new();
    let weather = ServerSpec::Stdio {
        command: "weather".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    store
        .add_server("weather", &weather, &ServerRequestPolicy::default())
        .unwrap();
    let remote = insert_server(
        Some(&store),
        &secrets,
        "remote",
        bearer("remote-key"),
        mcp_core::ProtocolMode::Legacy,
        Some("old"),
    )
    .unwrap();
    assert!(remote.lost.is_empty());

    // A new server under a name already taken leaves no token behind.
    let refused = insert_server(
        Some(&store),
        &secrets,
        "weather",
        bearer("fresh-key"),
        mcp_core::ProtocolMode::Legacy,
        Some("new"),
    );
    assert!(matches!(refused, Err(Unsaved::Refused(_))), "{refused:?}");
    assert_eq!(secrets.get("fresh-key").unwrap(), None);

    // Renamed to a name already taken, with a new token typed in.
    let mut record = remote.record.clone();
    record.name = "weather".into();
    let refused = replace_server(
        Some(&store),
        &secrets,
        record,
        &bearer("remote-key"),
        Some("new"),
    );
    assert!(refused.is_err());
    assert_eq!(
        secrets.get("remote-key").unwrap().as_deref(),
        Some("old"),
        "the server keeps the token it had"
    );
    assert_eq!(secrets.len(), 1);
    let stored = store.get_server(&remote.record.id).unwrap().unwrap();
    assert_eq!(stored.name, "remote");
}

#[test]
fn an_edit_removes_the_token_it_no_longer_uses() {
    let store = Store::open_in_memory().unwrap();
    let secrets = mcp_auth::MemoryStore::new();
    let saved = insert_server(
        Some(&store),
        &secrets,
        "remote",
        bearer("old"),
        mcp_core::ProtocolMode::Legacy,
        Some("s3cret"),
    )
    .unwrap();
    let kept = replace_server(Some(&store), &secrets, saved.record, &bearer("old"), None).unwrap();
    assert_eq!(
        secrets.get("old").unwrap().as_deref(),
        Some("s3cret"),
        "still in use"
    );

    let mut record = kept.record;
    record.name = "local".into();
    record.spec = ServerSpec::Stdio {
        command: "local".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let moved = replace_server(Some(&store), &secrets, record, &bearer("old"), None).unwrap();
    assert!(moved.lost.is_empty());
    assert!(secrets.is_empty());
    assert_eq!(store.list_servers().unwrap()[0].name, "local");
}

fn call(id: &str, second: i64) -> CallRecord {
    CallRecord {
        id: id.into(),
        server_id: "weather".into(),
        kind: mcp_store::CallKind::Tool,
        name: id.into(),
        args: json!({}),
        result: None,
        status: mcp_store::CallStatus::Ok,
        error: None,
        elapsed_ms: 1,
        at: time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(second),
        agent: None,
    }
}

fn ids(calls: &[CallRecord]) -> Vec<&str> {
    calls.iter().map(|call| call.id.as_str()).collect()
}

#[test]
fn history_read_late_keeps_the_calls_of_the_session_once() {
    // `b` was recorded this session and is already in the store.
    let session = vec![call("d", 4), call("b", 2)];
    let stored = vec![call("c", 3), call("b", 2), call("a", 1)];
    assert_eq!(ids(&merge_history(session, stored)), ["d", "c", "b", "a"]);

    // Calls made in the same instant are ordered by id, as the store does.
    let tied = merge_history(vec![call("x", 5)], vec![call("y", 5), call("w", 5)]);
    assert_eq!(ids(&tied), ["y", "x", "w"]);

    assert_eq!(ids(&merge_history(vec![call("only", 9)], vec![])), ["only"]);

    let most = i64::try_from(MAX_HISTORY).unwrap();
    let stored: Vec<_> = (0..most)
        .map(|i| call(&format!("s{i:04}"), i))
        .rev()
        .collect();
    let merged = merge_history(vec![call("new", most)], stored);
    assert_eq!(merged.len(), MAX_HISTORY);
    assert_eq!(merged[0].id, "new");
    assert_eq!(merged[MAX_HISTORY - 1].id, "s0001", "the oldest goes");
}

#[test]
fn a_snapshot_that_cannot_be_stored_says_why() {
    let store = Store::open_in_memory().unwrap();
    // No server row: the foreign key refuses the insert.
    let (diff, error) = compare_and_store(&store, "gone", &snapshot(&["get_weather"]));
    assert_eq!(diff.unwrap().outcome, mcp_diff::Outcome::First);
    assert!(error.unwrap().contains("FOREIGN KEY"));
}
