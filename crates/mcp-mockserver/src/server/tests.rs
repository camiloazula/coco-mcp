//! What the server lists and answers, without a client.

use rmcp::model::{LoggingLevel, ResourceContents};

use super::{MockServer, level_rank};
use crate::big::big_block;
use crate::faults::Faults;
use crate::schema::Schema;

#[test]
fn tool_lists_differ_between_schemas() {
    let first: Vec<String> = MockServer::new(Schema::V1)
        .tool_router
        .list_all()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    let second: Vec<String> = MockServer::new(Schema::V2)
        .tool_router
        .list_all()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert!(first.contains(&"echo".to_string()));
    assert!(!second.contains(&"echo".to_string()));
    assert!(second.contains(&"multiply".to_string()));
    assert!(first.contains(&"add".to_string()) && second.contains(&"add".to_string()));
}

#[test]
fn reads_known_resources() {
    let server = MockServer::new(Schema::V1);
    for resource in server.resources() {
        assert!(server.read(&resource.uri).is_some(), "{}", resource.uri);
    }
    assert!(server.read("mock://item/42").is_some());
    assert!(server.read("mock://nope").is_none());
    // The large ones at any size, of the three kinds.
    for (uri, mime) in [
        ("mock://big/json/8", "application/json"),
        ("mock://big/text/8", "text/plain"),
        ("mock://big/markdown/8", "text/markdown"),
    ] {
        match server.read(uri) {
            Some(ResourceContents::TextResourceContents {
                mime_type, text, ..
            }) => {
                assert_eq!(mime_type.as_deref(), Some(mime), "{uri}");
                assert!(text.len() >= 8 * 1024, "{uri}");
            }
            other => panic!("{uri}: {other:?}"),
        }
    }
    assert!(server.read("mock://big/csv/8").is_none(), "no such kind");
    assert!(server.read("mock://big/json/lots").is_none(), "not a size");
    assert!(big_block("csv", 8, "mock://big/long").is_none());
}

#[test]
fn faults_leave_tools_and_reads_alone() {
    let faults = Faults {
        no_templates: true,
        broken_resources: true,
        stalled_resources: true,
        ignore_pings: true,
        paged_resources: true,
        legacy_only: true,
        modern_only: true,
        legacy_versions: true,
    };
    let server = MockServer::with_faults(Schema::V1, faults);
    assert_eq!(server.faults, faults);
    assert_eq!(MockServer::new(Schema::V1).faults, Faults::default());
    let tools = server.tool_router.list_all();
    assert!(tools.iter().any(|tool| tool.name == "echo"));
    assert!(server.read("mock://text/hello").is_some());
    assert!(server.read("mock://item/42").is_some());
}

#[test]
fn levels_rank_in_protocol_order() {
    assert_eq!(level_rank(LoggingLevel::Debug), 0);
    assert!(level_rank(LoggingLevel::Info) < level_rank(LoggingLevel::Warning));
    assert_eq!(level_rank(LoggingLevel::Emergency), 7);
}

#[test]
fn an_added_resource_is_listed_and_read() {
    let server = MockServer::new(Schema::V1);
    let before = server.resources().len();
    assert!(server.read("mock://extra/notes").is_none());
    server.extra_resources.lock().unwrap().push("notes".into());
    assert_eq!(server.resources().len(), before + 1);
    assert!(server.read("mock://extra/notes").is_some());
}
