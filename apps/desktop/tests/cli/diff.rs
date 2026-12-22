//! The `diff` command: its classes of change and its exit codes.

use crate::harness::{cli, mockserver, run, run_with, stderr, stdout_json, temp_path};

/// Checks that a list one side could not read is not compared.
///
/// It is so whichever kind of source that side is, and the diff does not exit 0
/// as if it had been.
#[test]
fn diff_exits_2_when_a_list_could_not_be_compared() {
    // A `stdio:` source is read like a shell command line, so a path with a
    // backslash in it is quoted.
    let command = mcp_core::command_line([mockserver().to_str().unwrap()]);
    let live = |schema: &str, flags: &str| format!("stdio:{command} --schema {schema}{flags}");
    let out = cli()
        .args(["diff", &live("v1", ""), &live("v1", " --broken-resources")])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let json = stdout_json(&out);
    assert_eq!(json["outcome"], "unchanged", "{json}");
    assert_eq!(json["skipped"], serde_json::json!(["resources/list"]));
    let err = stderr(&out);
    assert!(
        err.contains("--broken-resources: `resources/list` failed"),
        "{err}"
    );
    assert!(err.contains("resources/list not compared"), "{err}");

    // Snapshot files carry their failures, so the same holds for them.
    let complete = temp_path("complete.json");
    let partial = temp_path("partial.json");
    let out = run(
        &["snapshot", "stdio", "--out", complete.to_str().unwrap()],
        "v1",
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let out = run_with(
        &["snapshot", "stdio", "--out", partial.to_str().unwrap()],
        "v1",
        &["--broken-resources"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let out = cli()
        .args([
            "diff",
            partial.to_str().unwrap(),
            complete.to_str().unwrap(),
            "--text",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let listing = String::from_utf8_lossy(&out.stdout);
    assert!(
        listing.starts_with("unchanged · resources/list not compared"),
        "{listing}"
    );
    let err = stderr(&out);
    assert!(
        err.contains(&format!("{}: `resources/list` failed", partial.display())),
        "{err}"
    );

    // A breaking change among the lists that were compared still exits 1.
    let out = cli()
        .args(["diff", &live("v2", ""), &live("v1", " --broken-resources")])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stdout_json(&out)["skipped"],
        serde_json::json!(["resources/list"])
    );
    for path in [&complete, &partial] {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn diff_classifies_schemas_and_exits_1_on_breaking() {
    let db = temp_path("diff.db");
    let db_arg = db.to_str().unwrap();
    let a_file = temp_path("a.json");
    let b_file = temp_path("b.json");
    // Schema v1 twice (so `~1` resolves), v2 once; the schemas are
    // separate saved servers because their command lines differ.
    for (schema, file) in [("v1", &a_file), ("v1", &a_file), ("v2", &b_file)] {
        let out = run(
            &[
                "--db",
                db_arg,
                "snapshot",
                "stdio",
                "--out",
                file.to_str().unwrap(),
            ],
            schema,
        );
        assert!(out.status.success(), "{}", stderr(&out));
    }
    let store = mcp_store::Store::open(&db).unwrap();
    let servers = store.list_servers().unwrap();
    let saved = |schema: &str| {
        servers
            .iter()
            .find(|server| server.name.ends_with(&format!("--schema {schema}")))
            .map(|server| server.name.clone())
            .unwrap()
    };
    let (name, name_b) = (saved("v1"), saved("v2"));

    let out = cli()
        .args(["diff", a_file.to_str().unwrap(), b_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let json = stdout_json(&out);
    assert_eq!(json["outcome"], "changed");
    assert_eq!(json["breaking"], 2);
    let removed = json["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["name"] == "echo")
        .unwrap();
    assert_eq!(removed["severity"], "breaking");

    let text = cli()
        .args([
            "--db",
            db_arg,
            "diff",
            &format!("saved:{name}~1"),
            &format!("saved:{name_b}"),
            "--text",
        ])
        .output()
        .unwrap();
    assert_eq!(text.status.code(), Some(1), "{}", stderr(&text));
    let listing = String::from_utf8_lossy(&text.stdout);
    assert!(listing.starts_with("2 breaking"), "{listing}");
    assert!(
        listing.contains("breaking    tool echo: tool removed"),
        "{listing}"
    );
    assert!(
        listing.contains("cosmetic    tool sleep description: description changed"),
        "{listing}"
    );

    let same = cli()
        .args([
            "diff",
            a_file.to_str().unwrap(),
            a_file.to_str().unwrap(),
            "--compact",
        ])
        .output()
        .unwrap();
    assert_eq!(same.status.code(), Some(0));
    assert_eq!(stdout_json(&same)["outcome"], "unchanged");

    let missing = cli()
        .args([
            "--db",
            db_arg,
            "diff",
            &format!("saved:{name}~5"),
            a_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
    assert!(
        stderr(&missing).contains("none at offset ~5"),
        "{}",
        stderr(&missing)
    );
    let no_db = cli()
        .args(["diff", "saved:x", a_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(no_db.status.code(), Some(2));
    assert!(stderr(&no_db).contains("--db"));

    for path in [&db, &a_file, &b_file] {
        let _ = std::fs::remove_file(path);
    }
}
