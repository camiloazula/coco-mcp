//! Servers and calls kept in a database with `--db`.

use std::collections::BTreeMap;

use crate::harness::{cli, mockserver, run, stderr, stdout_json, temp_path};

#[test]
fn db_records_snapshots_and_calls() {
    let db = temp_path("history.db");
    let db_arg = db.to_str().unwrap();
    let out = run(&["--db", db_arg, "snapshot", "stdio"], "v1");
    assert!(out.status.success(), "{}", stderr(&out));
    let out = run(
        &[
            "--db",
            db_arg,
            "call",
            "stdio",
            "echo",
            "--args",
            r#"{"text": "kept"}"#,
        ],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let out = run(&["--db", db_arg, "call", "stdio", "nope"], "v1");
    assert_eq!(out.status.code(), Some(2));

    let history = cli().args(["--db", db_arg, "history"]).output().unwrap();
    assert!(history.status.success(), "{}", stderr(&history));
    let rows = stdout_json(&history);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[1]["status"], "ok");
    assert_eq!(rows[1]["args"]["text"], "kept");

    let store = mcp_store::Store::open(&db).unwrap();
    let servers = store.list_servers().unwrap();
    assert_eq!(servers.len(), 1, "same source label reuses the server row");
    assert!(store.latest_snapshot(&servers[0].id).unwrap().is_some());

    let missing = cli().args(["history"]).output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
    assert!(stderr(&missing).contains("--db"));
    let _ = std::fs::remove_file(&db);
}

/// Checks that a server saved with a protocol mode connects in it.
///
/// It does not when `--protocol` says otherwise.
#[test]
fn a_saved_server_connects_in_its_saved_mode_unless_told_otherwise() {
    let db = temp_path("mode.db");
    let db_arg = db.to_str().unwrap();
    let mock = mockserver();
    let spec = mcp_core::ServerSpec::Stdio {
        command: mock.to_str().unwrap().to_owned(),
        args: vec!["--schema".into(), "v1".into()],
        env: BTreeMap::default(),
        cwd: None,
    };
    let store = mcp_store::Store::open(&db).unwrap();
    store
        .add_server_with(
            &spec.label(),
            &spec,
            &mcp_core::ServerRequestPolicy::default(),
            mcp_core::ProtocolMode::Modern,
        )
        .unwrap();
    let snapshot = |flags: &[&str]| {
        cli()
            .args(["--db", db_arg, "snapshot"])
            .args(flags)
            .args(["stdio", "--"])
            .arg(&mock)
            .args(["--schema", "v1"])
            .output()
            .unwrap()
    };
    let saved = snapshot(&[]);
    assert!(saved.status.success(), "{}", stderr(&saved));
    assert_eq!(stdout_json(&saved)["protocolVersion"], "2026-07-28");
    let told = snapshot(&["--protocol", "legacy"]);
    assert!(told.status.success(), "{}", stderr(&told));
    assert_eq!(stdout_json(&told)["protocolVersion"], "2025-11-25");
    assert_eq!(store.list_servers().unwrap().len(), 1);
    let _ = std::fs::remove_file(&db);
}

/// Checks that a server saved under its words joined by spaces keeps its row.
///
/// The label now quotes an argument with `=`. A second server would cut the old
/// history and `saved:` name off.
#[test]
fn db_keeps_a_server_saved_under_its_unquoted_command_line() {
    let db = temp_path("unquoted.db");
    let db_arg = db.to_str().unwrap();
    let mock = mockserver();
    let command = mock.to_str().unwrap().to_owned();
    let spec = mcp_core::ServerSpec::Stdio {
        command: command.clone(),
        args: vec!["--schema=v1".into()],
        env: BTreeMap::default(),
        cwd: None,
    };
    let name = format!("{command} --schema=v1");
    assert_ne!(spec.label(), name);
    let store = mcp_store::Store::open(&db).unwrap();
    let saved = store
        .add_server(&name, &spec, &mcp_core::ServerRequestPolicy::default())
        .unwrap();

    let out = cli()
        .args(["--db", db_arg, "snapshot", "stdio", "--"])
        .arg(&mock)
        .arg("--schema=v1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let servers = store.list_servers().unwrap();
    assert_eq!(servers.len(), 1, "{servers:?}");
    assert_eq!(servers[0].id, saved.id);
    assert_eq!(servers[0].name, name);
    assert!(store.latest_snapshot(&saved.id).unwrap().is_some());

    let same = cli()
        .args([
            "--db",
            db_arg,
            "diff",
            &format!("saved:{name}"),
            &format!("saved:{name}"),
        ])
        .output()
        .unwrap();
    assert_eq!(same.status.code(), Some(0), "{}", stderr(&same));
    let _ = std::fs::remove_file(&db);
}

/// Checks that every spelling of a command line finds the server.
///
/// A server whose argument has `=` in it is saved under the command line the
/// `Connecting` line prints, quoted. That line is a `stdio:` source for the
/// same server. Every command that takes a server name finds it by the printed
/// line, or by the command line as it was typed.
#[test]
fn a_saved_server_is_found_by_any_spelling_of_its_command_line() {
    let db = temp_path("spelling.db");
    let db_arg = db.to_str().unwrap();
    let mock = mockserver();
    let command = mock.to_str().unwrap();
    let out = cli()
        .args(["--db", db_arg, "snapshot", "stdio", "--"])
        .arg(&mock)
        .arg("--schema=v1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let printed = mcp_core::command_line([command, "--schema=v1"]);
    assert!(stderr(&out).contains(&printed), "{}", stderr(&out));
    // As typed at a prompt: the path is quoted only when it must be.
    let typed = format!("{} --schema=v1", mcp_core::command_line([command]));
    assert_ne!(printed, typed);
    let store = mcp_store::Store::open(&db).unwrap();
    let servers = store.list_servers().unwrap();
    assert_eq!(servers.len(), 1, "{servers:?}");
    assert_eq!(servers[0].name, printed);

    let out = cli()
        .args([
            "--db",
            db_arg,
            "call",
            &format!("stdio:{printed}"),
            "echo",
            "--args",
            r#"{"text": "again"}"#,
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        store.list_servers().unwrap().len(),
        1,
        "the printed line is the same server"
    );

    for name in [&printed, &typed] {
        let source = format!("saved:{name}");
        let out = cli()
            .args(["--db", db_arg, "diff", &source, &source])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{source}: {}", stderr(&out));
        let out = cli()
            .args(["--db", db_arg, "history", "--server", name])
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {}", stderr(&out));
        assert_eq!(stdout_json(&out)[0]["args"]["text"], "again");
        let out = cli()
            .args(["--db", db_arg, "export-config", "--server", name])
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {}", stderr(&out));
        assert_eq!(
            stdout_json(&out)["mcpServers"][printed.as_str()]["args"][0],
            "--schema=v1"
        );
    }
    let _ = std::fs::remove_file(&db);
}
