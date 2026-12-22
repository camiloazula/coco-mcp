//! The docs of the mock server, which every other crate's tests talk to too.
//!
//! Every tool, resource, template and prompt it offers is on the page, at its
//! anchor, and the spec is the snapshot.

#![expect(clippy::unwrap_used, reason = "a test fails loudly")]

use std::collections::BTreeMap;

use mcp_core::{ServerSpec, Session, SessionOptions, Snapshot};
use mcp_docs::{Options, Sections, html, readiness, render};
use mcp_mockserver::{MockServer, Schema};

async fn snapshot() -> Snapshot {
    let spec = ServerSpec::Stdio {
        command: "in-process".into(),
        args: vec![],
        env: BTreeMap::default(),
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
    let page = html(&snap, Sections::default());
    assert!(page.starts_with("<!DOCTYPE html>"));
    for tool in &snap.tools {
        assert!(
            page.contains(&format!("id=\"tool-{}\"", tool.name)),
            "no article for tool {}",
            tool.name
        );
    }
    for prompt in &snap.prompts {
        assert!(page.contains(&format!("id=\"prompt-{}\"", prompt.name)));
    }
    for template in &snap.resource_templates {
        assert!(page.contains(&format!("id=\"template-{}\"", template.name)));
    }
    // A template lists its variables and shows a read of a URI it fills.
    assert_eq!(
        page.matches("<h4>Variables</h4>").count(),
        snap.resource_templates.len()
    );
    assert_eq!(
        page.matches("<article class=\"item\"").count(),
        snap.tools.len()
            + snap.resources.len()
            + snap.resource_templates.len()
            + snap.prompts.len()
    );
}

/// Checks that every link within the page lands on an element.
///
/// Every id is used once, and no rustdoc link is left in brackets.
#[tokio::test]
async fn every_link_lands() {
    let snap = snapshot().await;
    let page = html(&snap, Sections::default());
    let ids: Vec<&str> = page
        .split(" id=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "an id is used twice");
    for href in page.split("href=\"#").skip(1) {
        let target = href.split('"').next().unwrap();
        assert!(ids.contains(&target), "#{target} lands nowhere");
    }
    assert!(
        !page.contains("[<code>"),
        "a shortcut link left as brackets"
    );
}

#[tokio::test]
async fn the_page_fetches_nothing() {
    let page = html(&snapshot().await, Sections::default());
    assert!(page.contains("default-src 'none'"));
    assert!(!page.contains("unsafe-inline"));
    assert!(
        !page.contains(" style=\""),
        "no inline style the policy would block"
    );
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
    let page = html(&snap, sections);
    assert!(!page.contains("id=\"tool-"));
    assert!(!page.contains("id=\"capabilities\""));
    assert!(page.contains("id=\"prompt-"));
}

#[tokio::test]
async fn the_spec_is_the_snapshot() {
    let snap = snapshot().await;
    let files = render(&snap, &Options::default());
    let names: Vec<&str> = files.iter().map(|file| file.name).collect();
    assert_eq!(names, ["index.html", "README.md", "spec.json"]);
    let spec: Snapshot = serde_json::from_str(&files[2].contents).unwrap();
    assert_eq!(spec, snap);
    assert_eq!(files[2].contents, mcp_exchange::snapshot_json(&snap));
    // The Markdown names every tool under its own heading and links the spec.
    for tool in &snap.tools {
        assert!(files[1].contents.contains(&format!("### `{}`", tool.name)));
    }
    assert!(files[1].contents.contains("[spec.json](spec.json)"));
    // The page links to the spec written beside it, and only then.
    assert!(files[0].contents.contains("href=\"spec.json\""));
    assert!(!html(&snap, Sections::default()).contains("href=\"spec.json\""));
}

#[tokio::test]
async fn readiness_counts_what_the_page_holds() {
    let snap = snapshot().await;
    let ready = readiness(&snap, Sections::default());
    assert_eq!(ready.tools, snap.tools.len());
    assert_eq!(ready.prompts, snap.prompts.len());
    assert!(ready.summary().contains("tools"));
}
