//! The lines a JSON tree is planned into.

use super::*;
use serde_json::json;

fn kinds(plan: &Plan) -> Vec<(u16, Kind, bool)> {
    plan.lines
        .iter()
        .map(|l| (l.indent, l.kind, l.last))
        .collect()
}

#[test]
fn a_plan_has_a_line_per_bracket_and_leaf() {
    let value = json!({"a": [1, 2], "b": {}, "c": "text"});
    let plan = plan(&value, "t$", &HashSet::new());
    let open = |folded| Kind::Open { folded };
    assert_eq!(
        kinds(&plan),
        vec![
            (0, open(false), true),
            (1, open(false), false),
            (2, Kind::Leaf, false),
            (2, Kind::Leaf, true),
            (1, Kind::Close, false),
            (1, Kind::Leaf, false),
            (1, Kind::Leaf, true),
            (0, Kind::Close, true),
        ]
    );
    assert_eq!(
        plan.path(3),
        vec![Segment::Key("a".into()), Segment::Index(1)]
    );
    assert_eq!(plan.key_of(&plan.path(3)), "t$.a[1]");
    assert_eq!(plan.path(4), plan.path(1), "a closing line is its node's");
    assert_eq!(plan.path(0), Vec::<Segment>::new());
    assert_eq!(plan.key_of(&plan.path(0)), "t$");
}

#[test]
fn a_folded_container_is_one_line() {
    let value = json!({"a": [1, 2], "b": [3]});
    let folded = HashSet::from(["t$.a".to_owned()]);
    let plan = plan(&value, "t$", &folded);
    assert_eq!(
        kinds(&plan),
        vec![
            (0, Kind::Open { folded: false }, true),
            (1, Kind::Open { folded: true }, false),
            (1, Kind::Open { folded: false }, true),
            (2, Kind::Leaf, true),
            (1, Kind::Close, true),
            (0, Kind::Close, true),
        ]
    );
    let root = HashSet::from(["t$".to_owned()]);
    assert_eq!(plan_len(&value, &root), 1, "a folded root is its one line");
}

#[test]
fn a_string_is_drawn_on_one_line() {
    assert_eq!(quoted("plain"), r#""plain""#);
    assert_eq!(
        quoted("one\ntwo\r\n\tthree \"q\" C:\\new \u{1}"),
        r#""one\ntwo\r\n\tthree \"q\" C:\\new \u0001""#
    );
    assert!(!quoted("a\u{2028}b\nc").contains(['\n', '\r']));
}

fn plan_len(value: &Value, collapsed: &HashSet<String>) -> usize {
    plan(value, "t$", collapsed).lines.len()
}

#[test]
fn a_wide_array_plans_in_a_moment() {
    let value = Value::Array((0..100_000).map(|i| json!({"id": i, "ok": true})).collect());
    let started = std::time::Instant::now();
    let n = plan_len(&value, &HashSet::new());
    assert_eq!(n, 2 + 100_000 * 4);
    assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
}
