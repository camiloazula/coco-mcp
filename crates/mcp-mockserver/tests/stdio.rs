//! Drives the real `mcp-mockserver` binary over stdio, through `mcp-core`.
//!
//! The app and the CLI spawn a server the same way.

use std::collections::BTreeMap;
use std::time::Duration;

use mcp_core::{Era, EventKind, ProtocolMode, ServerSpec, Session, SessionOptions};
use serde_json::json;

fn spec(schema: &str) -> ServerSpec {
    ServerSpec::Stdio {
        command: env!("CARGO_BIN_EXE_mcp-mockserver").into(),
        args: vec!["--schema".into(), schema.into()],
        env: BTreeMap::default(),
        cwd: None,
    }
}

#[tokio::test]
async fn spawn_snapshot_and_call() {
    let session = Session::connect(spec("v1"), SessionOptions::default())
        .await
        .expect("spawn mock server");
    let snap = session.snapshot().await.unwrap();
    assert_eq!(snap.server_name(), Some(mcp_mockserver::SERVER_NAME));
    assert!(snap.tool("echo").is_some());

    let outcome = session
        .call_tool("echo", json!({"text": "over stdio"}))
        .await
        .unwrap();
    assert_eq!(outcome.content[0]["text"], "over stdio");
    assert!(outcome.elapsed < Duration::from_secs(5));

    let session = Session::connect(spec("v2"), SessionOptions::default())
        .await
        .unwrap();
    let snap_b = session.snapshot().await.unwrap();
    assert!(snap_b.tool("echo").is_none());
    assert!(snap_b.tool("multiply").is_some());
    assert_ne!(snap.digest(), snap_b.digest());
}

#[tokio::test]
async fn the_binary_serves_both_eras() {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    let with = |flag: Option<&str>| ServerSpec::Stdio {
        command: command.clone(),
        args: ["--schema", "v1"]
            .into_iter()
            .chain(flag)
            .map(str::to_owned)
            .collect(),
        env: BTreeMap::default(),
        cwd: None,
    };
    let options = |protocol| SessionOptions {
        protocol,
        ..SessionOptions::default()
    };
    for (flag, mode, era) in [
        (None, ProtocolMode::Modern, Era::Modern),
        (None, ProtocolMode::Legacy, Era::Legacy),
        // Discovery refused before the server sees it, so the handshake that
        // follows on the same process is served.
        (Some("--legacy-only"), ProtocolMode::Auto, Era::Legacy),
        // Discovery answered without 2026-07-28: a second process is spawned
        // for the handshake.
        (Some("--legacy-versions"), ProtocolMode::Auto, Era::Legacy),
        (Some("--modern-only"), ProtocolMode::Auto, Era::Modern),
    ] {
        let session = Session::connect(with(flag), options(mode))
            .await
            .unwrap_or_else(|error| panic!("{flag:?} {mode:?}: {error}"));
        assert_eq!(session.era(), era, "{flag:?} {mode:?}");
        let echo = session
            .call_tool("echo", json!({"text": "either era"}))
            .await
            .unwrap();
        assert_eq!(echo.content[0]["text"], "either era");
    }
    let refused = Session::connect(with(Some("--modern-only")), options(ProtocolMode::Legacy))
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("2026-07-28"), "{refused}");
}

#[tokio::test]
async fn fault_flags_reach_the_lists() {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    let session = Session::connect(
        ServerSpec::Stdio {
            command,
            args: vec![
                "--schema".into(),
                "v1".into(),
                "--no-templates".into(),
                "--broken-resources".into(),
            ],
            env: BTreeMap::default(),
            cwd: None,
        },
        SessionOptions::default(),
    )
    .await
    .unwrap();
    let snap = session.snapshot().await.unwrap();
    assert!(snap.tool("echo").is_some());
    assert!(snap.resources.is_empty());
    assert!(snap.resource_templates.is_empty());
    assert_eq!(snap.list_failures.len(), 1, "{:?}", snap.list_failures);
    assert_eq!(snap.list_failures[0].method, "resources/list");
    assert!(
        snap.list_failures[0].error.contains("-32603"),
        "{}",
        snap.list_failures[0].error
    );

    let echo = session
        .call_tool("echo", json!({"text": "still here"}))
        .await
        .unwrap();
    assert_eq!(echo.content[0]["text"], "still here");
    let read = session.read_resource("mock://text/hello").await.unwrap();
    assert!(
        read.contents[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("Hello")
    );
}

#[tokio::test]
async fn env_var_selects_schema() {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    let mut env = BTreeMap::new();
    env.insert("MCP_MOCK_SCHEMA".to_string(), "v2".to_string());
    let session = Session::connect(
        ServerSpec::Stdio {
            command,
            args: vec![],
            env,
            cwd: None,
        },
        SessionOptions::default(),
    )
    .await
    .unwrap();
    let snap = session.snapshot().await.unwrap();
    assert!(snap.instructions.as_deref().unwrap().contains("schema v2"));
}

#[tokio::test]
async fn schema_flag_accepts_an_equals_sign() {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    let session = Session::connect(
        ServerSpec::Stdio {
            command,
            args: vec!["--schema=v2".into()],
            env: BTreeMap::default(),
            cwd: None,
        },
        SessionOptions::default(),
    )
    .await
    .unwrap();
    let snap = session.snapshot().await.unwrap();
    assert!(snap.instructions.as_deref().unwrap().contains("schema v2"));
}

/// Returns the mock server started with an argument it refuses.
///
/// It says why on stderr and exits.
fn refused() -> ServerSpec {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    ServerSpec::Stdio {
        command,
        args: vec!["--bogus".into()],
        env: BTreeMap::default(),
        cwd: None,
    }
}

/// What a connect with the handshake says of a server that exited while
/// starting.
const EXITED_WHILE_STARTING: &str =
    "the server closed the connection before answering the initialize request";

#[tokio::test]
async fn bad_arguments_fail_initialize_with_failed_state() {
    // The process exits before or after the first request is written, as
    // timing has it: either way the start failed, in the same words.
    let err = Session::connect(refused(), SessionOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(&err, mcp_core::Error::Initialize(why) if why == EXITED_WHILE_STARTING),
        "{err}"
    );
}

#[tokio::test]
async fn a_server_gone_before_the_first_request_failed_its_start() {
    use tokio::io::AsyncReadExt;
    let ServerSpec::Stdio { command, args, .. } = refused() else {
        unreachable!()
    };
    for (protocol, words) in [
        (ProtocolMode::Legacy, EXITED_WHILE_STARTING),
        (
            ProtocolMode::Modern,
            "the server closed the connection before answering server/discover",
        ),
        (
            ProtocolMode::Auto,
            "the server closed the connection before answering server/discover",
        ),
    ] {
        let (transport, stderr) =
            mcp_core::transport::spawn_stdio(&command, &args, &BTreeMap::default(), None).unwrap();
        // Its stderr ends as the process exits, so the first request is
        // written once the server is gone, or all but: the order
        // `Session::connect` only meets on a busy machine.
        let mut said = String::new();
        stderr.unwrap().read_to_string(&mut said).await.unwrap();
        assert!(said.contains("--bogus"), "{said}");
        let options = SessionOptions {
            protocol,
            ..SessionOptions::default()
        };
        let err = Session::connect_with_transport(refused(), transport, options)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, mcp_core::Error::Initialize(why) if why == words),
            "{protocol:?}: {err}"
        );
    }
}

#[tokio::test]
async fn missing_command_is_a_transport_error() {
    let err = Session::connect(
        ServerSpec::Stdio {
            command: "/definitely/not/a/real/binary".into(),
            args: vec![],
            env: BTreeMap::default(),
            cwd: None,
        },
        SessionOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, mcp_core::Error::Transport(_)), "{err}");
}

#[tokio::test]
async fn child_exit_is_reported_as_state_change() {
    let session = Session::connect(spec("v1"), SessionOptions::default())
        .await
        .unwrap();
    let mut events = session.events();
    session.close();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let event = tokio::time::timeout_at(deadline, events.recv())
            .await
            .expect("event")
            .unwrap();
        if let EventKind::StateChange { state, .. } = event.kind
            && state != mcp_core::ConnectionState::Connected
            && state != mcp_core::ConnectionState::Connecting
        {
            break;
        }
    }
}

#[tokio::test]
async fn paged_resources_are_listed_whole() {
    let ServerSpec::Stdio { command, .. } = spec("v1") else {
        unreachable!()
    };
    let paged = Session::connect(
        ServerSpec::Stdio {
            command,
            args: vec!["--paged-resources".into()],
            env: BTreeMap::default(),
            cwd: None,
        },
        SessionOptions::default(),
    )
    .await
    .unwrap();
    let whole = Session::connect(spec("v1"), SessionOptions::default())
        .await
        .unwrap();
    let paged = paged.snapshot().await.unwrap();
    let whole = whole.snapshot().await.unwrap();
    assert!(whole.resources.len() > mcp_mockserver::PAGE_SIZE);
    assert_eq!(paged.resources, whole.resources, "every page was followed");
    assert!(paged.list_failures.is_empty(), "{:?}", paged.list_failures);
}

#[tokio::test]
async fn stderr_lines_arrive_and_exit_ends_the_session() {
    let session = Session::connect(spec("v1"), SessionOptions::default())
        .await
        .unwrap();
    let mut events = session.events();
    session
        .call_tool("stderr", json!({"lines": ["first", "second"]}))
        .await
        .unwrap();
    let exit = session
        .call_tool("exit", json!({"code": 3, "delay_ms": 20}))
        .await
        .unwrap();
    assert_eq!(exit.content[0]["text"], "exiting with 3 in 20ms");

    let mut lines = Vec::new();
    let ended =
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match events.recv().await {
                    Ok(event) => match event.kind {
                        EventKind::Stderr { line } => lines.push(line),
                        EventKind::StateChange {
                            state:
                                mcp_core::ConnectionState::Disconnected
                                | mcp_core::ConnectionState::Failed,
                            ..
                        } => return true,
                        _ => {}
                    },
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => return false,
                }
            }
        })
        .await;
    assert_eq!(ended, Ok(true), "the session ends with the process");
    assert!(
        lines.iter().any(|line| line == "first") && lines.iter().any(|line| line == "second"),
        "{lines:?}"
    );
}
