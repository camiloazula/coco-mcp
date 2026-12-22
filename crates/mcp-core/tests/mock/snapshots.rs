//! What a snapshot reads, and what it does with a list that fails.

use std::time::Duration;

use mcp_core::{EventKind, ListKind, Session, SessionOptions, list_method};
use mcp_mockserver::{Faults, MockServer, Schema};
use serde_json::json;

use crate::harness::{collect_until, connect, spec};

#[tokio::test]
async fn snapshot_lists_everything() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let snap = session.snapshot().await.unwrap();
    assert_eq!(snap.server_name(), Some("mcp-mockserver"));
    assert!(snap.has_capability("tools"));
    assert!(snap.has_capability("resources"));
    assert!(snap.has_capability("prompts"));
    assert!(snap.instructions.as_deref().unwrap().contains("schema v1"));

    let tool_names: Vec<&str> = snap.tools.iter().map(|tool| tool.name.as_str()).collect();
    for expected in [
        "echo", "add", "fail", "sleep", "complex", "bump", "log", "elicit", "sample", "roots",
        "rows",
    ] {
        assert!(
            tool_names.contains(&expected),
            "missing {expected}: {tool_names:?}"
        );
    }
    let add = snap.tool("add").unwrap();
    assert_eq!(add.input_schema["properties"]["a"]["type"], "number");
    assert!(
        add.output_schema.is_some(),
        "add declares structured output"
    );

    assert_eq!(snap.resources.len(), 8);
    assert_eq!(snap.resource_templates.len(), 2);
    assert_eq!(snap.resource_templates[0].uri_template, "mock://item/{id}");
    assert_eq!(snap.prompts.len(), 3);
    let summarize = snap.prompt("summarize").unwrap();
    assert!(
        summarize
            .arguments
            .iter()
            .any(|argument| argument.name == "text" && argument.required == Some(true))
    );
    assert!(
        summarize
            .arguments
            .iter()
            .any(|argument| argument.name == "style" && argument.required != Some(true))
    );

    assert_eq!(snap.digest().len(), 64);
    let again = session.snapshot().await.unwrap();
    assert_eq!(
        snap.digest(),
        again.digest(),
        "digest is stable across calls"
    );
}

#[tokio::test]
async fn schemas_differ() {
    let before = connect(Schema::V1, SessionOptions::default())
        .await
        .snapshot()
        .await
        .unwrap();
    let after = connect(Schema::V2, SessionOptions::default())
        .await
        .snapshot()
        .await
        .unwrap();
    assert_ne!(before.digest(), after.digest());
    assert!(before.tool("echo").is_some() && after.tool("echo").is_none());
    assert!(before.tool("multiply").is_none() && after.tool("multiply").is_some());
    let required = |snapshot: &mcp_core::Snapshot| -> Vec<String> {
        snapshot.tool("add").unwrap().input_schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect()
    };
    assert!(!required(&before).contains(&"precision".to_string()));
    assert!(required(&after).contains(&"precision".to_string()));
}

/// Checks a server whose resources are broken and templates never implemented.
///
/// It still gives a snapshot, and its tools still work.
#[tokio::test]
async fn a_failing_list_does_not_fail_the_snapshot() {
    let faults = Faults {
        no_templates: true,
        broken_resources: true,
        ..Faults::default()
    };
    let session = Session::connect_with_transport(
        spec(),
        MockServer::serve_duplex_with(Schema::V1, faults),
        SessionOptions::default(),
    )
    .await
    .expect("connect");
    let snap = session.snapshot().await.unwrap();
    for expected in ["echo", "add", "fail", "sleep", "bump"] {
        assert!(snap.tool(expected).is_some(), "missing {expected}");
    }
    assert_eq!(snap.prompts.len(), 3);
    assert!(snap.resources.is_empty());
    assert!(snap.resource_templates.is_empty());
    // Method-not-found is the server's answer, not a failure.
    assert_eq!(snap.list_failures.len(), 1, "{:?}", snap.list_failures);
    assert_eq!(snap.list_failures[0].method, "resources/list");
    assert!(
        snap.list_failures[0].error.contains("-32603"),
        "{}",
        snap.list_failures[0].error
    );
    assert!(snap.list_failed("resources/list"));
    assert!(!snap.list_failed("resources/templates/list"));

    let echo = session
        .call_tool("echo", json!({"text": "hi"}))
        .await
        .unwrap();
    assert_eq!(echo.content[0]["text"], "hi");
    let text = session.read_resource("mock://text/hello").await.unwrap();
    assert_eq!(text.contents[0]["mimeType"], "text/plain");

    // The digest is about what the server advertised: the same as a healthy
    // server's with those lists empty.
    let mut healthy = connect(Schema::V1, SessionOptions::default())
        .await
        .snapshot()
        .await
        .unwrap();
    assert!(healthy.list_failures.is_empty());
    healthy.resources.clear();
    healthy.resource_templates.clear();
    assert_eq!(snap.digest(), healthy.digest());
}

/// Checks that a list that never answers costs the snapshot one timeout.
///
/// It does not cost one per list: the lists after it are not requested, and the
/// ones before it stay.
#[tokio::test]
async fn a_list_that_times_out_is_the_last_one_requested() {
    let timeout = Duration::from_secs(1);
    let faults = Faults {
        stalled_resources: true,
        ..Faults::default()
    };
    let session = Session::connect_with_transport(
        spec(),
        MockServer::serve_duplex_with(Schema::V1, faults),
        SessionOptions {
            request_timeout: Some(timeout),
            ..SessionOptions::default()
        },
    )
    .await
    .expect("connect");
    let started = std::time::Instant::now();
    let snap = session.snapshot().await.unwrap();
    let elapsed = started.elapsed();
    assert!(
        elapsed >= timeout,
        "resources/list was waited for: {elapsed:?}"
    );
    assert!(
        elapsed < timeout * 2,
        "one timeout, not one per list: {elapsed:?}"
    );

    assert!(snap.tool("echo").is_some(), "the list before it is kept");
    let failed: Vec<&str> = snap
        .list_failures
        .iter()
        .map(|failure| failure.method.as_str())
        .collect();
    assert_eq!(
        failed,
        [
            list_method::RESOURCES,
            list_method::RESOURCE_TEMPLATES,
            list_method::PROMPTS
        ]
    );
    assert!(
        snap.list_failures[0].error.contains("timed out"),
        "{}",
        snap.list_failures[0].error
    );
    for skipped in &snap.list_failures[1..] {
        assert!(
            skipped.error.starts_with("not requested"),
            "{}",
            skipped.error
        );
    }
    assert!(snap.resource_templates.is_empty() && snap.prompts.is_empty());
}

#[tokio::test]
async fn a_changed_list_is_read_again_in_place() {
    let session = connect(Schema::V1, SessionOptions::default()).await;
    let mut rx = session.events();
    let before = session.snapshot().await.unwrap();
    session
        .call_tool("add_resource", json!({"name": "notes"}))
        .await
        .unwrap();
    let events = collect_until(&mut rx, Duration::from_secs(2), |kind| {
        matches!(kind, EventKind::ListChanged(ListKind::Resources))
    })
    .await;
    assert!(
        events
            .iter()
            .any(|kind| matches!(kind, EventKind::ListChanged(ListKind::Resources))),
        "the server announced it"
    );
    let after = session.relist(&before, ListKind::Resources).await.unwrap();
    assert_eq!(after.resources.len(), before.resources.len() + 1);
    assert!(after.resource("mock://extra/notes").is_some());
    assert_eq!(after.tools, before.tools, "other lists are kept");
    assert_eq!(after.prompts, before.prompts);
    assert_eq!(after.server_info, before.server_info);
    let read = session.read_resource("mock://extra/notes").await.unwrap();
    assert_eq!(read.contents[0]["text"], "extra notes");
}
