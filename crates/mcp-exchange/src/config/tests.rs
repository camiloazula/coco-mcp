//! Saved servers written as `mcpServers`, and read back.

#[test]
fn the_gateway_config_never_carries_the_token() {
    let config = gateway_config(&[
        ("weather".into(), "http://127.0.0.1:7341/weather".into()),
        ("search".into(), "http://127.0.0.1:7341/search".into()),
    ]);
    let weather = &config.value["mcpServers"]["weather"];
    assert_eq!(weather["url"], "http://127.0.0.1:7341/weather");
    assert_eq!(
        weather["headers"]["Authorization"],
        format!("Bearer {GATEWAY_TOKEN_PLACEHOLDER}")
    );
    assert_eq!(config.notes.len(), 1);
    assert!(gateway_config(&[]).notes.is_empty());
    // What the export writes, the import reads back as a bearer server
    // with no token, which is what it is.
    let back = read_client_config(&config.text()).unwrap();
    assert_eq!(back.servers.len(), 2);
    assert!(back.servers.iter().all(|server| server.token.is_none()));
}

use super::*;
use std::collections::BTreeMap;

fn record(name: &str, spec: ServerSpec) -> ServerRecord {
    ServerRecord {
        id: name.to_owned(),
        name: name.to_owned(),
        spec,
        policy: mcp_core::ServerRequestPolicy::default(),
        protocol: mcp_core::ProtocolMode::default(),
    }
}

#[test]
fn reads_the_common_mcp_servers_shape() {
    let config = read_client_config(
        r#"{"mcpServers": {
                "files": {"command": "srv", "args": ["--verbose", "filesystem-server", "/tmp"],
                          "env": {"LOG": "debug"}, "cwd": "/work"}
            }}"#,
    )
    .unwrap();
    assert_eq!(config.servers.len(), 1);
    assert_eq!(config.servers[0].name, "files");
    assert_eq!(
        config.servers[0].spec,
        ServerSpec::Stdio {
            command: "srv".into(),
            args: vec![
                "--verbose".into(),
                "filesystem-server".into(),
                "/tmp".into()
            ],
            env: BTreeMap::from([("LOG".to_owned(), "debug".to_owned())]),
            cwd: Some("/work".into()),
        }
    );
    assert!(config.notes.is_empty());
}

#[test]
fn reads_the_key_vs_code_writes_and_a_bare_object() {
    let vs_code = read_client_config(r#"{"servers": {"a": {"command": "x"}}}"#).unwrap();
    assert_eq!(vs_code.servers.len(), 1);
    let bare = read_client_config(r#"{"a": {"command": "x"}}"#).unwrap();
    assert_eq!(bare.servers, vs_code.servers);
}

#[test]
fn a_real_token_is_lifted_out_of_the_headers() {
    let config = read_client_config(
        r#"{"mcpServers": {"remote": {"url": "https://x.test/mcp",
                "headers": {"Authorization": "Bearer s3cret", "X-Tenant": "acme"}}}}"#,
    )
    .unwrap();
    let server = &config.servers[0];
    assert_eq!(server.token.as_deref(), Some("s3cret"));
    let ServerSpec::Http { headers, auth, .. } = &server.spec else {
        panic!("http");
    };
    assert!(
        !headers.contains_key("Authorization"),
        "the token does not stay in the headers"
    );
    assert_eq!(headers["X-Tenant"], "acme");
    assert!(matches!(auth, AuthRef::Bearer { .. }));
    assert!(config.notes.is_empty());
}

#[test]
fn our_own_export_reads_back_without_inventing_a_secret() {
    let exported = client_config(&[record(
        "remote",
        ServerSpec::Http {
            url: "https://x.test/mcp".into(),
            headers: BTreeMap::new(),
            auth: AuthRef::Bearer {
                keyring_id: "remote".into(),
            },
        },
    )]);
    let config = read_client_config(&exported.text()).unwrap();
    let server = &config.servers[0];
    assert_eq!(server.name, "remote");
    assert!(matches!(server.spec, ServerSpec::Http { .. }));
    assert_eq!(server.token, None, "`<token>` is not a token");
    assert_eq!(config.notes.len(), 1, "{:?}", config.notes);
    assert!(config.notes[0].contains("needs its bearer token"));
}

#[test]
fn an_sse_entry_is_imported_with_a_warning() {
    let config = read_client_config(
        r#"{"mcpServers": {"old": {"type": "sse", "url": "https://x.test/sse"}}}"#,
    )
    .unwrap();
    assert_eq!(config.servers.len(), 1);
    assert!(
        config.notes[0].contains("streamable HTTP"),
        "{:?}",
        config.notes
    );
}

#[test]
fn unreadable_entries_are_named_not_dropped_silently() {
    let config =
        read_client_config(r#"{"mcpServers": {"good": {"command": "x"}, "bad": {"note": 1}}}"#)
            .unwrap();
    assert_eq!(config.servers.len(), 1);
    assert_eq!(config.skipped.len(), 1);
    assert_eq!(config.skipped[0].0, "bad");
    assert!(
        config.skipped[0].1 == EntryError::NoCommandOrUrl,
        "{:?}",
        config.skipped
    );
    assert!(read_client_config("not json").is_err());
    assert!(read_client_config(r#"{"mcpServers": []}"#).is_err());
    assert!(read_client_config(r#"{"mcpServers": {}}"#).is_err());
}

#[test]
fn a_bearer_token_never_reaches_the_config() {
    let servers = [record(
        "remote",
        ServerSpec::Http {
            url: "https://x.test/mcp".into(),
            headers: BTreeMap::new(),
            auth: AuthRef::Bearer {
                keyring_id: "remote".into(),
            },
        },
    )];
    let config = client_config(&servers);
    assert_eq!(
        config.value["mcpServers"]["remote"]["headers"]["Authorization"],
        "Bearer <token>"
    );
    assert_eq!(config.notes.len(), 1);
    assert!(config.text().contains("mcpServers"));
}

#[test]
fn a_stdio_server_keeps_its_command_and_environment() {
    let servers = [record(
        "local",
        ServerSpec::Stdio {
            command: "srv".into(),
            args: vec!["--verbose".into(), "srv".into()],
            env: BTreeMap::from([("LOG".to_owned(), "debug".to_owned())]),
            cwd: None,
        },
    )];
    let config = client_config(&servers);
    assert_eq!(config.value["mcpServers"]["local"]["command"], "srv");
    assert_eq!(config.value["mcpServers"]["local"]["args"][1], "srv");
    assert_eq!(config.value["mcpServers"]["local"]["env"]["LOG"], "debug");
    assert!(config.notes.is_empty());
}
