use super::*;

/// Returns `template` filled with `id`, `path` and `q`; no other has a value.
fn filled(template: &str) -> String {
    fill_template(template, |name| {
        let value = match name {
            "id" => "7",
            "path" => "a b/ø?",
            "q" => "x&y",
            _ => return None,
        };
        Some(value.to_owned())
    })
}

#[test]
fn every_kind_of_expression_names_its_variables() {
    let template = "other://{id}/x{/seg}{?q*,page}{&lang:2}{+path}{id}";
    let variables = template_variables(template);
    let names: Vec<&str> = variables
        .iter()
        .map(|variable| variable.name.as_str())
        .collect();
    assert_eq!(names, ["id", "seg", "q", "page", "lang", "path"]);
    assert!(variables[2].explode);
    assert!(!variables[3].explode);
    assert!(variables[3].role.contains("query"));
    assert!(template_variables("weather://stations").is_empty());
}

#[test]
fn every_kind_of_expression_is_filled() {
    for (template, uri) in [
        ("plain://x", "plain://x"),
        ("a://{id}/{id}", "a://7/7"),
        ("a://{id,q}", "a://7,x%26y"),
        ("a://{path}", "a://a%20b%2F%C3%B8%3F"),
        ("a://{+path}", "a://a%20b/%C3%B8?"),
        ("a://x{#path}", "a://x#a%20b/%C3%B8?"),
        ("a://x{.id}", "a://x.7"),
        ("a://x{/id,q}", "a://x/7/x%26y"),
        ("a://x{;id}", "a://x;id=7"),
        ("a://x{?id,q*}", "a://x?id=7&q=x%26y"),
        ("a://x?y=1{&id}", "a://x?y=1&id=7"),
        ("a://{path:3}", "a://a%20b"),
        ("a://{open", "a://{open"),
    ] {
        assert_eq!(filled(template), uri, "{template}");
    }
}

#[test]
fn a_variable_without_a_value_leaves_nothing() {
    assert_eq!(filled("a://x{?none,id}{&none}{/none}"), "a://x?id=7");
    assert_eq!(filled("a://{none}/x"), "a:///x");
}

#[test]
fn a_reserved_expression_keeps_what_is_already_encoded() {
    let value = |_: &str| Some("a%20b%zz".to_owned());
    assert_eq!(fill_template("{+x}", value), "a%20b%25zz");
    assert_eq!(fill_template("{x}", value), "a%2520b%25zz");
}
