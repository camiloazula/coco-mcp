//! What the mock server lists and answers, without a client.

use super::*;

#[test]
fn schema_parses() {
    assert_eq!(Schema::parse("V1"), Some(Schema::V1));
    assert_eq!(Schema::parse(" v2 "), Some(Schema::V2));
    assert_eq!(Schema::parse("1"), Some(Schema::V1));
    assert_eq!(Schema::parse("2"), Some(Schema::V2));
    assert_eq!(Schema::default(), Schema::V1);
    assert_eq!(Schema::V2.as_str(), "v2");
    // The old `a`/`b` names are gone rather than silently accepted.
    assert_eq!(Schema::parse("a"), None);
    assert_eq!(Schema::parse("b"), None);
}

#[test]
fn tool_lists_differ_between_schemas() {
    let a: Vec<String> = MockServer::new(Schema::V1)
        .tool_router
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    let b: Vec<String> = MockServer::new(Schema::V2)
        .tool_router
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(a.contains(&"echo".to_string()));
    assert!(!b.contains(&"echo".to_string()));
    assert!(b.contains(&"multiply".to_string()));
    assert!(a.contains(&"add".to_string()) && b.contains(&"add".to_string()));
}

#[test]
fn reads_known_resources() {
    let server = MockServer::new(Schema::V1);
    for r in server.resources() {
        assert!(server.read(&r.uri).is_some(), "{}", r.uri);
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
    assert!(tools.iter().any(|t| t.name == "echo"));
    assert!(server.read("mock://text/hello").is_some());
    assert!(server.read("mock://item/42").is_some());
}

#[test]
fn prose_and_markdown_reach_the_size_asked_for() {
    let asked = 64 * 1024;
    let plain = prose(asked);
    assert!(
        plain.len() >= asked && plain.len() < asked + 256,
        "{}",
        plain.len()
    );
    assert!(plain.starts_with("Line 1: "));
    let md = markdown(asked);
    assert!(md.len() >= asked && md.len() < asked + 1024, "{}", md.len());
    assert!(md.starts_with("# A long document"));
    assert!(md.contains("## Section 2"));
    let json = big_json(asked);
    assert!(
        json.len() >= asked && json.len() < asked + 256,
        "{}",
        json.len()
    );
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        parsed["records"].as_array().map(Vec::len),
        parsed["count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok()),
        "counted and well formed"
    );
    let default = ProseArgs { kilobytes: None };
    assert_eq!(prose_bytes(&default), 256 * 1024);
    let capped = ProseArgs {
        kilobytes: Some(u32::MAX),
    };
    assert_eq!(prose_bytes(&capped), 8 * 1024 * 1024);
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

#[test]
fn faults_parse_from_their_flag_names() {
    assert_eq!(Faults::parse(""), Some(Faults::default()));
    assert_eq!(
        Faults::parse("broken-resources"),
        Some(Faults {
            broken_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse(" no-templates, broken-resources "),
        Some(Faults {
            no_templates: true,
            broken_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("stalled-resources"),
        Some(Faults {
            stalled_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("ignore-pings"),
        Some(Faults {
            ignore_pings: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("paged-resources"),
        Some(Faults {
            paged_resources: true,
            ..Faults::default()
        })
    );
    assert_eq!(
        Faults::parse("legacy-only,modern-only,legacy-versions"),
        Some(Faults {
            legacy_only: true,
            modern_only: true,
            legacy_versions: true,
            ..Faults::default()
        })
    );
    assert_eq!(Faults::parse("no-tools"), None);
}
