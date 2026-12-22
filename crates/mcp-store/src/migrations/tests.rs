//! Databases of older versions brought up to date.

use std::time::Duration;

use mcp_core::{ElicitationPolicy, RootsPolicy, SamplingPolicy, ServerRequestPolicy};
use rusqlite::{Connection, params};

use super::*;

#[test]
fn migrations_are_valid() {
    MIGRATIONS.validate().unwrap();
}

#[test]
fn servers_saved_with_the_old_refusing_default_now_ask() {
    let old = ServerRequestPolicy {
        sampling: SamplingPolicy::Reject,
        elicitation: ElicitationPolicy::Decline,
        roots: RootsPolicy::Fixed { roots: Vec::new() },
        prompt_timeout: Duration::from_secs(120),
    };
    let old_json = serde_json::to_string(&old).unwrap();
    let new_json = serde_json::to_string(&ServerRequestPolicy::default()).unwrap();
    // The literals must be byte for byte what serde writes, or the
    // update matches nothing.
    assert!(
        V2.contains(&format!("WHERE policy = '{old_json}'")),
        "{old_json}"
    );
    assert!(
        V2.contains(&format!("SET policy = '{new_json}'")),
        "{new_json}"
    );

    let chosen = ServerRequestPolicy {
        prompt_timeout: Duration::from_secs(5),
        ..old.clone()
    };
    let mut conn = Connection::open_in_memory().unwrap();
    MIGRATIONS.to_version(&mut conn, 1).unwrap();
    let insert = |conn: &Connection, id: &str, policy: &ServerRequestPolicy| {
        conn.execute(
            "INSERT INTO servers (id, name, spec, policy, created_at, updated_at) \
             VALUES (?1, ?1, '{}', ?2, '', '')",
            params![id, serde_json::to_string(policy).unwrap()],
        )
        .unwrap();
    };
    insert(&conn, "imported", &old);
    insert(&conn, "chosen", &chosen);

    MIGRATIONS.to_latest(&mut conn).unwrap();
    let policy = |id: &str| -> ServerRequestPolicy {
        let json: String = conn
            .query_row(
                "SELECT policy FROM servers WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str(&json).unwrap()
    };
    assert_eq!(policy("imported"), ServerRequestPolicy::default());
    assert_eq!(policy("chosen"), chosen, "a policy that differs is kept");
}

#[test]
fn servers_saved_before_the_protocol_column_are_legacy() {
    let mut conn = Connection::open_in_memory().unwrap();
    MIGRATIONS.to_version(&mut conn, 3).unwrap();
    conn.execute(
        "INSERT INTO servers (id, name, spec, policy) VALUES ('old', 'old', '{}', '{}')",
        [],
    )
    .unwrap();
    MIGRATIONS.to_latest(&mut conn).unwrap();
    let protocol: String = conn
        .query_row("SELECT protocol FROM servers WHERE id = 'old'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(protocol, mcp_core::ProtocolMode::Legacy.as_str());
}

#[test]
fn calls_recorded_before_agents_have_none() {
    let mut conn = Connection::open_in_memory().unwrap();
    MIGRATIONS.to_version(&mut conn, 4).unwrap();
    conn.execute(
        "INSERT INTO servers (id, name, spec, policy) VALUES ('s', 's', '{}', '{}')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO calls (id, server_id, kind, name, args, status, elapsed_ms, at) \
         VALUES ('c', 's', 'tool', 'echo', '{}', 'ok', 1, '2026-10-01T00:00:00Z')",
        [],
    )
    .unwrap();
    MIGRATIONS.to_latest(&mut conn).unwrap();
    let agent: Option<String> = conn
        .query_row("SELECT agent FROM calls WHERE id = 'c'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(agent, None);
}
