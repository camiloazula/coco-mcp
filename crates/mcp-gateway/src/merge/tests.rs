//! The names, URIs and capabilities of several servers merged into one.

use super::*;

#[test]
fn names_are_prefixed_and_split_back() {
    assert_eq!(
        prefixed("weather", "get_forecast").as_deref(),
        Some("weather__get_forecast")
    );
    assert_eq!(prefixed("a", &"x".repeat(MAX_NAME)), None, "over the limit");
    let namespaces = ["a", "a_b", "weather"];
    assert_eq!(
        split("weather__get_forecast", namespaces),
        Some(("weather", "get_forecast"))
    );
    // The longest namespace that fits, and a name that holds the separator.
    assert_eq!(split("a_b__tool", namespaces), Some(("a_b", "tool")));
    assert_eq!(split("a__b__tool", namespaces), Some(("a", "b__tool")));
    assert_eq!(split("nobody__tool", namespaces), None);
    assert_eq!(split("weather_tool", namespaces), None, "no separator");
}

#[test]
fn the_version_is_one_every_server_speaks() {
    assert_eq!(
        negotiated("2025-11-25", &["2025-11-25", "2025-11-25"]),
        "2025-11-25"
    );
    assert_eq!(
        negotiated("2025-11-25", &["2025-11-25", "2025-06-18"]),
        "2025-06-18"
    );
    assert_eq!(
        negotiated("2099-01-01", &["2025-11-25"]),
        "2025-11-25",
        "not an unknown one"
    );
    assert_eq!(negotiated("2025-11-25", &[]), "2025-11-25");
}

#[test]
fn templates_match_what_they_expand_to() {
    assert!(template_matches(
        "weather://city/{name}",
        "weather://city/oslo"
    ));
    assert!(!template_matches(
        "weather://city/{name}",
        "weather://city/"
    ));
    assert!(!template_matches(
        "weather://city/{name}",
        "weather://station/oslo"
    ));
    assert!(template_matches("file:///{path}", "file:///a/b/c.txt"));
    assert!(template_matches(
        "big://{kind}/{kilobytes}",
        "big://prose/12"
    ));
    assert!(!template_matches("big://{kind}/{kilobytes}", "big://prose"));
    assert!(template_matches("mock://plain", "mock://plain"));
    assert!(!template_matches("mock://plain", "mock://plain/more"));
    assert!(!template_matches("broken://{open", "broken://x"));
}

#[test]
fn an_expression_with_an_operator_may_be_left_out() {
    let search = "docs://find{?q,page}";
    assert!(template_matches(search, "docs://find?q=x"));
    assert!(template_matches(search, "docs://find"));
    assert!(!template_matches(search, "docs://other"));
    assert!(template_matches("docs://{id}{/part}/raw", "docs://7/raw"));
    assert!(!template_matches("docs://{+path}", "docs://"));
}

#[test]
fn a_result_names_the_resources_it_points_at() {
    let result = json!({"content": [
        {"type": "text", "text": "hi"},
        {"type": "resource_link", "uri": "mock://a", "name": "a"},
        {"type": "resource", "resource": {"uri": "mock://b", "text": "b"}},
    ]});
    assert_eq!(uris_in_result(&result), ["mock://a", "mock://b"]);
    assert!(uris_in_result(&json!({"isError": true})).is_empty());
}

#[test]
fn capabilities_are_what_any_server_can_do() {
    let first = json!({"tools": {"listChanged": true}, "logging": {}});
    let second = json!({"tools": {}, "resources": {"subscribe": true, "listChanged": false}});
    let all = capabilities([&first, &second]);
    assert_eq!(all["tools"]["listChanged"], true);
    assert_eq!(all["resources"]["subscribe"], true);
    assert_eq!(all["resources"]["listChanged"], false);
    assert!(all.get("logging").is_some());
    assert!(all.get("prompts").is_none(), "no server has prompts");
}

#[test]
fn a_uri_belongs_to_the_server_that_listed_it() {
    let mut owners = Owners::default();
    owners.uri("a", "file:///x");
    owners.uri("b", "file:///x");
    owners.template("b", "weather://city/{name}");
    let order = ["a", "b"];
    assert_eq!(
        owners.owner("file:///x", &order),
        Some("a"),
        "the first listed"
    );
    assert_eq!(
        owners.owner("weather://city/oslo", &order),
        Some("b"),
        "by template"
    );
    assert_eq!(owners.owner("nowhere://x", &order), None);
    owners.forget_uris("a");
    assert_eq!(owners.owner("file:///x", &order), Some("b"));
    // With three servers, only those after the first to list a URI are
    // told: here `c`, not `b`, which is the one that serves it.
    let listed = vec![
        ("a".to_owned(), vec!["mock://a".to_owned()]),
        ("b".to_owned(), vec!["file:///x".to_owned()]),
        ("c".to_owned(), vec!["file:///x".to_owned()]),
    ];
    assert_eq!(
        Owners::clashes(&listed),
        [("file:///x".to_owned(), "c".to_owned())]
    );
}

#[test]
fn a_uri_a_tool_linked_survives_listing_again() {
    let mut owners = Owners::default();
    owners.link("a", "a://tmp/1");
    owners.uri("a", "a://doc");
    owners.forget_uris("a");
    owners.forget_templates("a");
    let order = ["a", "b"];
    assert_eq!(owners.owner("a://tmp/1", &order), Some("a"), "still linked");
    assert_eq!(
        owners.owner("a://doc", &order),
        None,
        "the listed one is forgotten"
    );
    // What is remembered is bounded.
    for n in 0..(MAX_LINKED + 10) {
        owners.link("b", &format!("b://{n}"));
    }
    assert_eq!(
        owners.owner("b://0", &order),
        None,
        "the oldest was dropped"
    );
    assert_eq!(
        owners.owner(&format!("b://{}", MAX_LINKED + 9), &order),
        Some("b")
    );
}
