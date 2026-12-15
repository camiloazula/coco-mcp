//! The docs of the mock server, the same server every other crate's tests
//! talk to: every tool, resource, template and prompt it offers is on the
//! page, at its anchor, and the spec is the snapshot.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mcp_core::{ServerSpec, Session, SessionOptions, Snapshot};
use mcp_docs::{Options, Sections, html, readiness, render};
use mcp_mockserver::{MockServer, Schema};

async fn snapshot() -> Snapshot {
    let spec = ServerSpec::Stdio {
        command: "in-process".into(),
        args: vec![],
        env: Default::default(),
        cwd: None,
    };
    let session = Session::connect_with_transport(
        spec,
        MockServer::serve_duplex(Schema::V1),
        SessionOptions::default(),
    )
    .await
    .unwrap();
    session.snapshot().await.unwrap()
}

#[tokio::test]
async fn every_item_has_its_anchor() {
    let snap = snapshot().await;
    let page = html(&snap, &Sections::default());
    assert!(page.starts_with("<!DOCTYPE html>"));
    for tool in &snap.tools {
        assert!(
            page.contains(&format!("id=\"tool/{}\"", tool.name)),
            "no article for tool {}",
            tool.name
        );
    }
    for prompt in &snap.prompts {
        assert!(page.contains(&format!("id=\"prompt/{}\"", prompt.name)));
    }
    for template in &snap.resource_templates {
        assert!(page.contains(&format!("id=\"template/{}\"", template.name)));
    }
    assert_eq!(
        page.matches("<article class=\"item\"").count(),
        snap.tools.len()
            + snap.resources.len()
            + snap.resource_templates.len()
            + snap.prompts.len()
    );
}

#[tokio::test]
async fn the_page_fetches_nothing() {
    let page = html(&snapshot().await, &Sections::default());
    assert!(page.contains("default-src 'none'"));
    // Every script and style is inline: no tag loads one from elsewhere.
    assert!(!page.contains("<script src"));
    assert!(!page.contains("<link"));
    assert_eq!(page.matches("<script>").count(), 1);
}

#[tokio::test]
async fn sections_left_out_are_left_out() {
    let snap = snapshot().await;
    let sections = Sections {
        tools: false,
        capabilities: false,
        ..Sections::default()
    };
    let page = html(&snap, &sections);
    assert!(!page.contains("id=\"tool/"));
    assert!(!page.contains("id=\"capabilities\""));
    assert!(page.contains("id=\"prompt/"));
}

#[tokio::test]
async fn the_spec_is_the_snapshot() {
    let snap = snapshot().await;
    let files = render(&snap, &Options::default());
    let names: Vec<&str> = files.iter().map(|f| f.name).collect();
    assert_eq!(names, ["index.html", "spec.json"]);
    let spec: Snapshot = serde_json::from_str(&files[1].contents).unwrap();
    assert_eq!(spec, snap);
    assert_eq!(files[1].contents, mcp_exchange::snapshot_json(&snap));
}

#[tokio::test]
async fn readiness_counts_what_the_page_holds() {
    let snap = snapshot().await;
    let ready = readiness(&snap, &Sections::default());
    assert_eq!(ready.tools, snap.tools.len());
    assert_eq!(ready.prompts, snap.prompts.len());
    assert!(ready.summary().contains("tools"));
}
