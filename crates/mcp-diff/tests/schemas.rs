//! The mock server's two schemas exercise every severity, as documented in
//! `mcp-mockserver`'s module docs.

#![expect(clippy::unwrap_used, reason = "a test fails loudly")]

use std::collections::BTreeMap;

use mcp_core::{ServerSpec, Session, SessionOptions};
use mcp_diff::{ItemKind, Outcome, Severity, diff};
use mcp_mockserver::{MockServer, Schema};

async fn snapshot(schema: Schema) -> mcp_core::Snapshot {
    let spec = ServerSpec::Stdio {
        command: "in-process".into(),
        args: vec![],
        env: BTreeMap::default(),
        cwd: None,
    };
    let session = Session::connect_with_transport(
        spec,
        MockServer::serve_duplex(schema),
        SessionOptions::default(),
    )
    .await
    .unwrap();
    session.snapshot().await.unwrap()
}

#[tokio::test]
async fn v2_changes_are_classified() {
    let before = snapshot(Schema::V1).await;
    let after = snapshot(Schema::V2).await;
    let compared = diff(Some(&before), &after);
    assert!(matches!(compared.outcome, Outcome::Changed { .. }));
    let find = |name: &str, path: &str| {
        compared
            .changes()
            .iter()
            .find(|change| change.name == name && change.path == path)
            .unwrap_or_else(|| panic!("no change for {name} {path}: {:?}", compared.changes()))
    };
    assert_eq!(find("echo", "").severity, Severity::Breaking);
    assert_eq!(find("multiply", "").severity, Severity::Compatible);
    assert_eq!(
        find("add", "inputSchema.properties.precision").severity,
        Severity::Breaking
    );
    assert_eq!(find("sleep", "description").severity, Severity::Cosmetic);
    assert!(
        compared
            .changes()
            .iter()
            .all(|change| change.kind == ItemKind::Tool || change.kind == ItemKind::Server)
    );
    assert!(compared.has_breaking());
    assert!(
        compared.summary().starts_with("2 breaking"),
        "{}",
        compared.summary()
    );

    // Same schema twice is unchanged; first contact is First.
    assert_eq!(
        diff(Some(&before), &snapshot(Schema::V1).await).outcome,
        Outcome::Unchanged
    );
    assert_eq!(diff(None, &before).outcome, Outcome::First);

    // Going back from B to A: precision removed is compatible for callers (add
    // still accepts the old shape), multiply removed is breaking, echo added is compatible.
    let back = diff(Some(&after), &before);
    let find_back = |name: &str, path: &str| {
        back.changes()
            .iter()
            .find(|change| change.name == name && change.path == path)
            .unwrap()
    };
    assert_eq!(find_back("multiply", "").severity, Severity::Breaking);
    assert_eq!(find_back("echo", "").severity, Severity::Compatible);
    assert_eq!(
        find_back("add", "inputSchema.properties.precision").severity,
        Severity::Compatible
    );
}
