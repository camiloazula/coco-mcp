//! The `export-config` and `import-config` commands.

use std::collections::BTreeMap;

use crate::harness::{cli, stderr, stdout_json, temp_path};

#[test]
fn export_config_prints_saved_servers_without_secrets() {
    let db = temp_path("export.db");
    let store = mcp_store::Store::open(&db).unwrap();
    let mut env = BTreeMap::new();
    env.insert("LOG".to_owned(), "debug".to_owned());
    store
        .add_server(
            "local",
            &mcp_core::ServerSpec::Stdio {
                command: "srv".into(),
                args: vec!["--verbose".into(), "srv".into()],
                env,
                cwd: None,
            },
            &mcp_core::ServerRequestPolicy::default(),
        )
        .unwrap();
    store
        .add_server(
            "remote",
            &mcp_core::ServerSpec::Http {
                url: "https://x.test/mcp".into(),
                headers: BTreeMap::default(),
                auth: mcp_core::AuthRef::Bearer {
                    keyring_id: "server:abc".into(),
                },
            },
            &mcp_core::ServerRequestPolicy::default(),
        )
        .unwrap();
    drop(store);

    let out = cli()
        .args(["--db", db.to_str().unwrap(), "export-config"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let json = stdout_json(&out);
    assert_eq!(json["mcpServers"]["local"]["command"], "srv");
    assert_eq!(json["mcpServers"]["local"]["args"][1], "srv");
    assert_eq!(json["mcpServers"]["local"]["env"]["LOG"], "debug");
    assert_eq!(json["mcpServers"]["remote"]["url"], "https://x.test/mcp");
    assert_eq!(
        json["mcpServers"]["remote"]["headers"]["Authorization"],
        "Bearer <token>"
    );
    assert!(!String::from_utf8_lossy(&out.stdout).contains("server:abc"));
    assert!(stderr(&out).contains("keyring"));

    let one = cli()
        .args([
            "--db",
            db.to_str().unwrap(),
            "export-config",
            "--server",
            "local",
        ])
        .output()
        .unwrap();
    assert!(stdout_json(&one)["mcpServers"]["remote"].is_null());
    let unknown = cli()
        .args([
            "--db",
            db.to_str().unwrap(),
            "export-config",
            "--server",
            "zzz",
        ])
        .output()
        .unwrap();
    assert_eq!(unknown.status.code(), Some(2));
    let _ = std::fs::remove_file(&db);
}

/// Checks that a file with an entry the store refuses lands nowhere.
///
/// The servers before it are not left behind for a rerun to skip.
#[test]
fn import_config_saves_a_file_whole_or_not_at_all() {
    let db = temp_path("import-whole.db");
    let config = temp_path("mcp-whole.json");
    std::fs::write(
        &config,
        r#"{"mcpServers": {
            "files": {"command": "srv", "args": ["/tmp"]},
            "leaky": {"command": "srv", "env": {"API_TOKEN": "x"}}
        }}"#,
    )
    .unwrap();
    let out = cli()
        .args([
            "--db",
            db.to_str().unwrap(),
            "import-config",
            config.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("refusing to store a secret"),
        "{}",
        stderr(&out)
    );
    let store = mcp_store::Store::open(&db).unwrap();
    assert!(store.list_servers().unwrap().is_empty(), "nothing landed");
}

#[test]
fn import_config_adds_the_servers_a_client_file_names() {
    let db = temp_path("import.db");
    let config = temp_path("mcp.json");
    std::fs::write(
        &config,
        r#"{"mcpServers": {
            "files": {"command": "srv", "args": ["--verbose", "filesystem-server", "/tmp"]},
            "remote": {"url": "https://x.test/mcp", "headers": {"X-Tenant": "acme"}},
            "broken": {"note": "neither a command nor a url"}
        }}"#,
    )
    .unwrap();

    let out = cli()
        .args([
            "--db",
            db.to_str().unwrap(),
            "import-config",
            config.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let imported = stdout_json(&out)["imported"].clone();
    assert_eq!(imported.as_array().map(Vec::len), Some(2));
    assert!(stderr(&out).contains("broken"), "{}", stderr(&out));

    // An imported server asks a person about server requests, the same as
    // one added in the app, so opening the database there changes nothing.
    {
        let store = mcp_store::Store::open(&db).unwrap();
        let servers = store.list_servers().unwrap();
        assert_eq!(servers.len(), 2);
        for server in servers {
            assert_eq!(
                server.policy,
                mcp_core::ServerRequestPolicy::default(),
                "{}",
                server.name
            );
            assert_eq!(server.policy.sampling, mcp_core::SamplingPolicy::Prompt);
        }
    }

    // What was imported is what export-config writes back.
    let out = cli()
        .args(["--db", db.to_str().unwrap(), "export-config"])
        .output()
        .unwrap();
    let json = stdout_json(&out);
    assert_eq!(json["mcpServers"]["files"]["command"], "srv");
    assert_eq!(json["mcpServers"]["files"]["args"][2], "/tmp");
    assert_eq!(json["mcpServers"]["remote"]["url"], "https://x.test/mcp");
    assert_eq!(json["mcpServers"]["remote"]["headers"]["X-Tenant"], "acme");

    // A second run adds nothing and says why.
    let again = cli()
        .args([
            "--db",
            db.to_str().unwrap(),
            "import-config",
            config.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(
        stdout_json(&again)["imported"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(
        stderr(&again).contains("already saved"),
        "{}",
        stderr(&again)
    );

    let no_db = cli()
        .args(["import-config", config.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(no_db.status.code(), Some(2));
    assert!(stderr(&no_db).contains("--db"));

    for path in [&db, &config] {
        let _ = std::fs::remove_file(path);
    }
}
