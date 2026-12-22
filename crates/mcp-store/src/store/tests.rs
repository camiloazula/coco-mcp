//! What the store writes, reads back, orders and deletes.

use super::*;
use mcp_core::AuthRef;
use serde_json::json;
use std::collections::BTreeMap;

fn stdio(cmd: &str) -> ServerSpec {
    ServerSpec::Stdio {
        command: cmd.into(),
        args: vec![],
        env: BTreeMap::new(),
        cwd: None,
    }
}

fn snapshot(desc: &str) -> Snapshot {
    serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "mock", "version": "1"},
        "capabilities": {"tools": {}},
        "tools": [{"name": "echo", "description": desc, "inputSchema": {"type": "object"}}],
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap()
}

#[test]
fn servers_crud() {
    let store = Store::open_in_memory().unwrap();
    let rec = store
        .add_server("mock", &stdio("mock"), &ServerRequestPolicy::default())
        .unwrap();
    assert_eq!(rec.name, "mock");
    assert_eq!(store.list_servers().unwrap().len(), 1);
    assert_eq!(
        store.find_server_by_name("mock").unwrap().unwrap().id,
        rec.id
    );
    assert!(
        store
            .add_server("mock", &stdio("x"), &ServerRequestPolicy::default())
            .is_err(),
        "unique name"
    );

    let mut updated = rec.clone();
    updated.name = "renamed".into();
    updated.spec = stdio("other");
    store.update_server(&updated).unwrap();
    let back = store.get_server(&rec.id).unwrap().unwrap();
    assert_eq!(back.name, "renamed");
    assert_eq!(back.spec, stdio("other"));

    let same = store
        .get_or_add_server("renamed", &stdio("ignored"))
        .unwrap();
    assert_eq!(same.id, rec.id);
    let fresh = store.get_or_add_server("new", &stdio("n")).unwrap();
    assert_ne!(fresh.id, rec.id);

    assert!(store.delete_server(&rec.id).unwrap());
    assert!(!store.delete_server(&rec.id).unwrap());
    assert!(store.get_server(&rec.id).unwrap().is_none());
    assert!(store.update_server(&updated).is_err());
}

#[test]
fn a_batch_is_saved_whole_or_not_at_all() {
    let store = Store::open_in_memory().unwrap();
    let policy = ServerRequestPolicy::default();
    let stdio = ServerSpec::Stdio {
        command: "srv".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let new = |name| NewServer {
        name,
        spec: &stdio,
        policy: &policy,
        protocol: ProtocolMode::Legacy,
    };
    // The second name is the first one's: the whole batch is refused.
    let err = store.add_servers(&[new("a"), new("a")]).unwrap_err();
    assert!(err.is_refusal(), "{err}");
    assert!(store.list_servers().unwrap().is_empty(), "nothing saved");

    let saved = store.add_servers(&[new("a"), new("b")]).unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].name, "a");
    assert_eq!(saved[1].name, "b");
    assert_eq!(store.list_servers().unwrap().len(), 2);

    // A spec the store refuses anywhere in the batch saves none of it.
    let leaky = ServerSpec::Stdio {
        command: "srv".into(),
        args: vec![],
        env: [("API_TOKEN".to_owned(), "x".to_owned())].into(),
        cwd: None,
    };
    let refused = store
        .add_servers(&[
            new("c"),
            NewServer {
                name: "d",
                spec: &leaky,
                policy: &policy,
                protocol: ProtocolMode::Legacy,
            },
        ])
        .unwrap_err();
    assert!(matches!(refused, Error::SecretInSpec(_)), "{refused}");
    assert_eq!(store.list_servers().unwrap().len(), 2, "still the two");
}

#[test]
fn the_protocol_mode_round_trips() {
    let store = Store::open_in_memory().unwrap();
    let policy = ServerRequestPolicy::default();
    let legacy = store.add_server("old", &stdio("old"), &policy).unwrap();
    assert_eq!(legacy.protocol, ProtocolMode::Legacy);
    let auto = store
        .add_server_with("new", &stdio("new"), &policy, ProtocolMode::Auto)
        .unwrap();
    assert_eq!(auto.protocol, ProtocolMode::Auto);

    let mut modern = auto.clone();
    modern.protocol = ProtocolMode::Modern;
    store.update_server(&modern).unwrap();
    assert_eq!(
        store.get_server(&auto.id).unwrap().unwrap().protocol,
        ProtocolMode::Modern
    );
    let listed: Vec<_> = store
        .list_servers()
        .unwrap()
        .into_iter()
        .map(|s| (s.name, s.protocol))
        .collect();
    assert_eq!(
        listed,
        [
            ("new".to_owned(), ProtocolMode::Modern),
            ("old".to_owned(), ProtocolMode::Legacy)
        ]
    );
}

#[test]
fn a_refusal_is_told_apart_from_a_failed_write() {
    let store = Store::open_in_memory().unwrap();
    let policy = ServerRequestPolicy::default();
    store.add_server("weather", &stdio("a"), &policy).unwrap();
    let taken = store
        .add_server("weather", &stdio("b"), &policy)
        .unwrap_err();
    assert!(taken.is_refusal(), "{taken}");

    let mut env = BTreeMap::new();
    env.insert("GITHUB_TOKEN".to_string(), "ghp_x".to_string());
    let secret = ServerSpec::Stdio {
        command: "gh-mcp".into(),
        args: vec![],
        env,
        cwd: None,
    };
    let secret = store.add_server("gh", &secret, &policy).unwrap_err();
    assert!(secret.is_refusal(), "{secret}");

    // A snapshot whose server row is gone is lost, not refused.
    let snapshot = serde_json::from_value(json!({
        "protocolVersion": "2025-11-25",
        "serverInfo": {"name": "gone", "version": "1"},
        "capabilities": {},
        "takenAt": "2026-09-11T12:00:00Z"
    }))
    .unwrap();
    let orphan = store.add_snapshot("gone", &snapshot).unwrap_err();
    assert!(!orphan.is_refusal(), "{orphan}");
    let io = Error::Sqlite(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR),
        None,
    ));
    assert!(!io.is_refusal());
    assert!(!Error::Poisoned.is_refusal());
}

#[test]
fn secrets_are_refused() {
    let store = Store::open_in_memory().unwrap();
    let mut headers = BTreeMap::new();
    headers.insert("Authorization".to_string(), "Bearer abc".to_string());
    let spec = ServerSpec::Http {
        url: "https://example.com/mcp".into(),
        headers,
        auth: AuthRef::None,
    };
    let err = store
        .add_server("remote", &spec, &ServerRequestPolicy::default())
        .unwrap_err();
    assert!(matches!(err, Error::SecretInSpec(_)), "{err}");

    let mut env = BTreeMap::new();
    env.insert("GITHUB_TOKEN".to_string(), "ghp_x".to_string());
    let spec = ServerSpec::Stdio {
        command: "gh-mcp".into(),
        args: vec![],
        env,
        cwd: None,
    };
    assert!(matches!(
        store.add_server("gh", &spec, &ServerRequestPolicy::default()),
        Err(Error::SecretInSpec(_))
    ));

    // Keyring references are fine.
    let spec = ServerSpec::Http {
        url: "https://example.com/mcp".into(),
        headers: BTreeMap::new(),
        auth: AuthRef::Bearer {
            keyring_id: "remote-token".into(),
        },
    };
    assert!(
        store
            .add_server("remote", &spec, &ServerRequestPolicy::default())
            .is_ok()
    );
    assert_eq!(store.list_servers().unwrap().len(), 1);
}

#[test]
fn snapshots_and_cascade() {
    let store = Store::open_in_memory().unwrap();
    let server = store.get_or_add_server("mock", &stdio("mock")).unwrap();
    assert!(store.latest_snapshot(&server.id).unwrap().is_none());
    let first = store
        .add_snapshot(&server.id, &snapshot("v1"))
        .unwrap()
        .unwrap();
    let mut later = snapshot("v2");
    later.taken_at += time::Duration::minutes(1);
    let second = store.add_snapshot(&server.id, &later).unwrap().unwrap();
    assert_ne!(first.digest, second.digest);

    let latest = store.latest_snapshot(&server.id).unwrap().unwrap();
    assert_eq!(latest.id, second.id);
    assert_eq!(latest.snapshot.tools[0].description.as_deref(), Some("v2"));
    assert_eq!(
        store.get_snapshot(&first.id).unwrap().unwrap().digest,
        first.digest
    );
    let list = store.list_snapshots(&server.id, 10).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, second.id);
    assert_eq!(store.list_snapshots(&server.id, 1).unwrap().len(), 1);

    store.delete_server(&server.id).unwrap();
    assert!(store.get_snapshot(&first.id).unwrap().is_none(), "cascade");
}

#[test]
fn a_snapshot_missing_a_list_is_never_a_baseline() {
    let store = Store::open_in_memory().unwrap();
    let server = store.get_or_add_server("mock", &stdio("mock")).unwrap();
    let mut partial = snapshot("v1");
    partial.list_failures.push(mcp_core::ListFailure {
        method: mcp_core::list_method::RESOURCES.into(),
        error: "server error -32603: resources are unavailable".into(),
    });
    assert!(store.add_snapshot(&server.id, &partial).unwrap().is_none());
    assert!(store.latest_snapshot(&server.id).unwrap().is_none());

    let complete = store
        .add_snapshot(&server.id, &snapshot("v1"))
        .unwrap()
        .unwrap();
    assert!(store.add_snapshot(&server.id, &partial).unwrap().is_none());
    assert_eq!(
        store.latest_snapshot(&server.id).unwrap().unwrap().id,
        complete.id
    );
    assert_eq!(store.list_snapshots(&server.id, 10).unwrap().len(), 1);
}

#[test]
fn calls_history() {
    let store = Store::open_in_memory().unwrap();
    let a = store.get_or_add_server("a", &stdio("a")).unwrap();
    let b = store.get_or_add_server("b", &stdio("b")).unwrap();
    let ok = store
        .record_call(NewCall {
            server_id: a.id.clone(),
            kind: CallKind::Tool,
            name: "echo".into(),
            args: json!({"text": "hi"}),
            result: Some(json!({"content": []})),
            status: CallStatus::Ok,
            error: None,
            elapsed_ms: 12,
            agent: None,
        })
        .unwrap();
    store
        .record_call(NewCall {
            server_id: b.id.clone(),
            kind: CallKind::Resource,
            name: "mock://x".into(),
            args: Value::Null,
            result: None,
            status: CallStatus::Failed,
            error: Some("boom".into()),
            elapsed_ms: 3,
            agent: None,
        })
        .unwrap();
    // A call an agent made through the gateway keeps the name it gave.
    let by_agent = store
        .record_call(NewCall {
            server_id: a.id.clone(),
            kind: CallKind::Tool,
            name: "echo".into(),
            args: json!({"text": "from an agent"}),
            result: None,
            status: CallStatus::Ok,
            error: None,
            elapsed_ms: 5,
            agent: Some("some-agent".into()),
        })
        .unwrap();
    assert_eq!(by_agent.agent.as_deref(), Some("some-agent"));
    let read = store.get_call(&by_agent.id).unwrap().unwrap();
    assert_eq!(read.agent.as_deref(), Some("some-agent"));
    assert_eq!(store.get_call(&ok.id).unwrap().unwrap().agent, None);
    assert!(
        store
            .list_calls(None, 10)
            .unwrap()
            .iter()
            .any(|c| c.agent.is_some()),
        "and in a list"
    );
    // Only an agent's calls are pruned, the newest kept.
    for n in 0..5 {
        store
            .record_call(NewCall {
                server_id: a.id.clone(),
                kind: CallKind::Tool,
                name: format!("t{n}"),
                args: Value::Null,
                result: None,
                status: CallStatus::Ok,
                error: None,
                elapsed_ms: 1,
                agent: Some("some-agent".into()),
            })
            .unwrap();
    }
    assert_eq!(store.prune_agent_calls(&a.id, 2).unwrap(), 4, "of six");
    let agents: Vec<String> = store
        .list_calls(Some(&a.id), 20)
        .unwrap()
        .into_iter()
        .filter(|c| c.agent.is_some())
        .map(|c| c.name)
        .collect();
    assert_eq!(agents, ["t4", "t3"], "the newest two");
    assert!(
        store.get_call(&ok.id).unwrap().is_some(),
        "Coco's own is kept"
    );
    assert_eq!(store.prune_agent_calls(&b.id, 0).unwrap(), 0);
    let by_agent = store
        .record_call(NewCall {
            server_id: a.id.clone(),
            kind: CallKind::Tool,
            name: "echo".into(),
            args: Value::Null,
            result: None,
            status: CallStatus::Ok,
            error: None,
            elapsed_ms: 1,
            agent: Some("some-agent".into()),
        })
        .unwrap();
    assert!(store.delete_call(&by_agent.id).unwrap());
    store.prune_agent_calls(&a.id, 0).unwrap();
    assert_eq!(store.list_calls(None, 10).unwrap().len(), 2);
    let only_a = store.list_calls(Some(&a.id), 10).unwrap();
    assert_eq!(only_a.len(), 1);
    assert_eq!(only_a[0], ok);
    assert_eq!(store.get_call(&ok.id).unwrap().unwrap().args["text"], "hi");
    // One call goes alone; the others stay.
    let extra = store
        .record_call(NewCall {
            server_id: a.id.clone(),
            kind: CallKind::Tool,
            name: "extra".into(),
            args: Value::Null,
            result: None,
            status: CallStatus::Ok,
            error: None,
            elapsed_ms: 1,
            agent: None,
        })
        .unwrap();
    assert!(store.delete_call(&extra.id).unwrap());
    assert!(store.get_call(&extra.id).unwrap().is_none());
    assert!(!store.delete_call(&extra.id).unwrap(), "already gone");
    assert_eq!(store.list_calls(Some(&a.id), 10).unwrap().len(), 1);
    let failed = &store.list_calls(Some(&b.id), 10).unwrap()[0];
    assert_eq!(failed.status, CallStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("boom"));
    assert_eq!(store.clear_calls(Some(&a.id)).unwrap(), 1);
    assert_eq!(store.clear_calls(None).unwrap(), 1);
    assert!(store.list_calls(None, 10).unwrap().is_empty());
}

#[test]
fn calls_order_by_time_not_text() {
    let store = Store::open_in_memory().unwrap();
    let a = store.get_or_add_server("a", &stdio("a")).unwrap();
    // Within one second RFC 3339 fractions differ in width, and as text
    // `.1Z` sorts after `.125Z`.
    let mut ids = Vec::new();
    for at in [
        "2026-01-01T00:00:05.1Z",
        "2026-01-01T00:00:05.12Z",
        "2026-01-01T00:00:05.125Z",
    ] {
        let call = store
            .record_call(NewCall {
                server_id: a.id.clone(),
                kind: CallKind::Tool,
                name: at.into(),
                args: Value::Null,
                result: None,
                status: CallStatus::Ok,
                error: None,
                elapsed_ms: 1,
                agent: None,
            })
            .unwrap();
        store
            .conn()
            .unwrap()
            .execute(
                "UPDATE calls SET at = ?1 WHERE id = ?2",
                params![at, call.id],
            )
            .unwrap();
        ids.push(call.id);
    }
    ids.reverse();
    let listed: Vec<String> = store
        .list_calls(Some(&a.id), 10)
        .unwrap()
        .into_iter()
        .map(|call| call.id)
        .collect();
    assert_eq!(listed, ids, "newest first");
}

#[test]
fn settings_round_trip() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.get_setting::<String>("theme").unwrap(), None);
    store.set_setting("theme", &"dark").unwrap();
    store.set_setting("theme", &"light").unwrap();
    assert_eq!(
        store.get_setting::<String>("theme").unwrap().as_deref(),
        Some("light")
    );
    store
        .set_setting("drawer", &json!({"open": true, "height": 240}))
        .unwrap();
    assert_eq!(
        store.get_setting::<Value>("drawer").unwrap().unwrap()["height"],
        240
    );
    assert!(store.delete_setting("theme").unwrap());
    assert!(!store.delete_setting("theme").unwrap());
}

#[test]
fn opens_on_disk_and_reopens() {
    let dir = std::env::temp_dir().join(format!("mcp-store-test-{}", uuid::Uuid::now_v7()));
    let path = dir.join("nested").join("coco.db");
    {
        let store = Store::open(&path).unwrap();
        store.get_or_add_server("persisted", &stdio("p")).unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert!(store.find_server_by_name("persisted").unwrap().is_some());
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
    assert!(Store::default_path().is_some());
}
