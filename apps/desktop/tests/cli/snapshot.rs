//! The `snapshot` command, whole and with a list missing.

use serde_json::Value;

use crate::harness::{cli, mockserver, run, run_with, stderr, stdout_json, temp_path};

#[test]
fn snapshot_prints_tools_resources_prompts() {
    let out = run(&["snapshot", "stdio"], "v1");
    assert!(out.status.success(), "{}", stderr(&out));
    let snap = stdout_json(&out);
    assert_eq!(snap["serverInfo"]["name"], "mcp-mockserver");
    let tools: Vec<&str> = snap["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(tools.contains(&"echo"));
    assert_eq!(snap["resources"].as_array().unwrap().len(), 8);
    assert_eq!(snap["prompts"].as_array().unwrap().len(), 3);
    assert_eq!(snap["digest"].as_str().unwrap().len(), 64);
}

#[test]
fn snapshot_connects_in_each_protocol_mode() {
    for (mode, flags, version) in [
        ("legacy", &[][..], "2025-11-25"),
        ("modern", &[], "2026-07-28"),
        ("auto", &[], "2026-07-28"),
        ("auto", &["--legacy-only"], "2025-11-25"),
        ("auto", &["--legacy-versions"], "2025-11-25"),
    ] {
        let out = run_with(&["snapshot", "--protocol", mode, "stdio"], "v1", flags);
        assert!(out.status.success(), "{mode} {flags:?}: {}", stderr(&out));
        let snap = stdout_json(&out);
        assert_eq!(snap["protocolVersion"], version, "{mode} {flags:?}");
        assert!(
            snap["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "echo")
        );
    }
    let out = run_with(
        &["snapshot", "--protocol", "modern", "stdio"],
        "v1",
        &["--legacy-only"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Legacy or Auto"), "{}", stderr(&out));
}

#[test]
fn snapshot_out_file_round_trips_as_a_source() {
    let file = temp_path("snap.json");
    let out = run(
        &["snapshot", "stdio", "--out", file.to_str().unwrap()],
        "v2",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    // Cargo-style status line: a right-aligned verb, then the detail.
    assert!(
        stderr(&out).contains("Wrote snapshot of"),
        "{}",
        stderr(&out)
    );

    let again = cli()
        .args(["--compact", "snapshot", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(again.status.success(), "{}", stderr(&again));
    let text = String::from_utf8_lossy(&again.stdout);
    assert_eq!(text.lines().count(), 1, "compact output is one line");
    let snap: Value = serde_json::from_str(&text).unwrap();
    assert!(
        snap["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "multiply")
    );
    let _ = std::fs::remove_file(file);
}

#[test]
fn snapshot_warns_about_a_list_that_failed() {
    let faults = ["--no-templates", "--broken-resources"];
    let out = run_with(&["snapshot", "stdio"], "v1", &faults);
    assert!(out.status.success(), "{}", stderr(&out));
    let snap = stdout_json(&out);
    assert!(
        snap["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "echo")
    );
    assert_eq!(snap["listFailures"].as_array().unwrap().len(), 1);
    assert_eq!(snap["listFailures"][0]["method"], "resources/list");
    let err = stderr(&out);
    assert!(err.contains("warning"), "{err}");
    assert!(err.contains("resources/list"), "{err}");
    assert!(!err.contains("resources/templates/list"), "{err}");

    let out = run_with(
        &["call", "stdio", "echo", "--args", r#"{"text": "x"}"#],
        "v1",
        &faults,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout_json(&out)["content"][0]["text"], "x");
    let out = run_with(&["read", "stdio", "mock://text/hello"], "v1", &faults);
    assert!(out.status.success(), "{}", stderr(&out));
    let out = run_with(
        &["prompt", "stdio", "greet", "--args", r#"{"name": "Ada"}"#],
        "v1",
        &faults,
    );
    assert!(out.status.success(), "{}", stderr(&out));
}

/// Checks that a snapshot missing a list is printed but not stored with `--db`.
///
/// The app follows the same rule, so such a snapshot never becomes the baseline
/// a `saved:` diff is measured against.
#[test]
fn a_snapshot_missing_a_list_is_not_stored() {
    let db = temp_path("partial.db");
    let db_arg = db.to_str().unwrap();
    // The fault comes from the environment so both runs share one command
    // line, and with it one saved server.
    let partial = cli()
        .env("MCP_MOCK_FAULTS", "broken-resources")
        .args(["--db", db_arg, "snapshot", "stdio", "--"])
        .arg(mockserver())
        .args(["--schema", "v1"])
        .output()
        .unwrap();
    assert!(partial.status.success(), "{}", stderr(&partial));
    let err = stderr(&partial);
    assert!(err.contains("snapshot not stored"), "{err}");
    assert!(err.contains("`resources/list` failed"), "{err}");
    assert_eq!(
        stdout_json(&partial)["listFailures"][0]["method"],
        "resources/list"
    );
    let store = mcp_store::Store::open(&db).unwrap();
    let servers = store.list_servers().unwrap();
    assert_eq!(servers.len(), 1);
    assert!(store.latest_snapshot(&servers[0].id).unwrap().is_none());

    let complete = run(&["--db", db_arg, "snapshot", "stdio"], "v1");
    assert!(complete.status.success(), "{}", stderr(&complete));
    assert!(
        !stderr(&complete).contains("not stored"),
        "{}",
        stderr(&complete)
    );
    let servers = store.list_servers().unwrap();
    assert_eq!(servers.len(), 1, "both runs saved under one server");
    let stored = store.list_snapshots(&servers[0].id, 10).unwrap();
    assert_eq!(stored.len(), 1);
    let latest = store.get_snapshot(&stored[0].id).unwrap().unwrap().snapshot;
    assert_eq!(latest.resources.len(), 8);
    assert!(latest.list_failures.is_empty());
    let _ = std::fs::remove_file(&db);
}
