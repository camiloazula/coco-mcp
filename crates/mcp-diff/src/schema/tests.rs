//! How severe each change to a JSON Schema is, in each direction.

use super::*;
use crate::ItemKind;
use serde_json::json;

fn run(a: Value, b: Value, direction: Direction) -> Vec<(Severity, String, String)> {
    let tool = Item {
        kind: ItemKind::Tool,
        name: "t",
    };
    compare(tool, direction, "schema", (&a, &b))
        .into_iter()
        .map(|c| (c.severity, c.path, c.summary))
        .collect()
}

#[test]
fn new_required_input_field_is_breaking_and_optional_is_compatible() {
    let a = json!({"type": "object", "properties": {"a": {"type": "number"}}, "required": ["a"]});
    let b = json!({"type": "object", "properties": {"a": {"type": "number"}, "p": {"type": "integer"}, "q": {"type": "string"}}, "required": ["a", "p"]});
    let changes = run(a, b, Direction::Input);
    assert!(changes.contains(&(
        Severity::Breaking,
        "schema.properties.p".into(),
        "required property added".into()
    )));
    assert!(changes.contains(&(
        Severity::Compatible,
        "schema.properties.q".into(),
        "optional property added".into()
    )));
}

#[test]
fn bounds_patterns_and_formats_by_direction() {
    let at = |changes: &[(Severity, String, String)], path: &str| {
        changes.iter().find(|c| c.1 == path).map(|c| c.0)
    };
    let a = json!({"type": "string", "minLength": 1, "maxLength": 80});
    let b = json!({"type": "string", "minLength": 2, "maxLength": 100, "pattern": "^[a-z]+$"});
    let input = run(a.clone(), b.clone(), Direction::Input);
    assert_eq!(at(&input, "schema.minLength"), Some(Severity::Breaking));
    assert_eq!(at(&input, "schema.maxLength"), Some(Severity::Compatible));
    assert_eq!(at(&input, "schema.pattern"), Some(Severity::Breaking));
    let output = run(a, b, Direction::Output);
    assert_eq!(at(&output, "schema.minLength"), Some(Severity::Compatible));
    assert_eq!(at(&output, "schema.maxLength"), Some(Severity::Breaking));
    assert_eq!(at(&output, "schema.pattern"), Some(Severity::Compatible));

    // A dropped bound loosens; a format that changes breaks either way.
    let c = json!({"type": "number", "minimum": 0, "format": "float"});
    let d = json!({"type": "number", "format": "double", "multipleOf": 0.5});
    let changes = run(c, d, Direction::Input);
    assert_eq!(at(&changes, "schema.minimum"), Some(Severity::Compatible));
    assert_eq!(at(&changes, "schema.format"), Some(Severity::Breaking));
    assert_eq!(at(&changes, "schema.multipleOf"), Some(Severity::Breaking));
}

#[test]
fn output_direction_flips_tightening() {
    let a = json!({"type": "object", "properties": {"v": {"type": "number", "minimum": 0}}, "required": ["v"]});
    let b = json!({"type": "object", "properties": {"v": {"type": "number", "minimum": 1}}});
    let input = run(a.clone(), b.clone(), Direction::Input);
    assert!(input.contains(&(
        Severity::Breaking,
        "schema.properties.v.minimum".into(),
        "minimum 0 → 1".into()
    )));
    assert!(input.contains(&(
        Severity::Compatible,
        "schema.properties.v".into(),
        "property is now optional".into()
    )));
    let output = run(a, b, Direction::Output);
    assert!(output.contains(&(
        Severity::Compatible,
        "schema.properties.v.minimum".into(),
        "minimum 0 → 1".into()
    )));
    assert!(output.contains(&(
        Severity::Breaking,
        "schema.properties.v".into(),
        "property is now optional".into()
    )));
}

#[test]
fn enums_types_nullability_and_metadata() {
    let a = json!({"properties": {"e": {"enum": ["x", "y"]}, "n": {"anyOf": [{"type": "string"}, {"type": "null"}]}, "t": {"type": "integer", "description": "old"}}});
    let b = json!({"properties": {"e": {"enum": ["x"]}, "n": {"type": "string"}, "t": {"type": "integer", "description": "new"}}});
    let changes = run(a, b, Direction::Input);
    assert!(changes.iter().any(|(s, p, m)| *s == Severity::Breaking
        && p == "schema.properties.e.enum"
        && m.contains("removed: \"y\"")));
    assert!(
        changes
            .iter()
            .any(|(s, p, _)| *s == Severity::Breaking && p == "schema.properties.n.type")
    );
    assert!(
        changes
            .iter()
            .any(|(s, p, _)| *s == Severity::Cosmetic && p == "schema.properties.t.description")
    );
}

#[test]
fn refs_are_resolved_through_defs() {
    let a = json!({"$defs": {"P": {"type": "object", "properties": {"x": {"type": "string"}}}}, "properties": {"p": {"$ref": "#/$defs/P"}}});
    let b = json!({"$defs": {"P": {"type": "object", "properties": {"x": {"type": "string"}, "y": {"type": "string"}}, "required": ["y"]}}, "properties": {"p": {"$ref": "#/$defs/P"}}});
    let changes = run(a, b, Direction::Input);
    assert_eq!(
        changes,
        vec![(
            Severity::Breaking,
            "schema.properties.p.properties.y".into(),
            "required property added".into()
        )]
    );
}

#[test]
fn removed_property_depends_on_additional_properties() {
    let a = json!({"properties": {"old": {"type": "string"}}});
    let loose = json!({"properties": {}});
    let strict = json!({"properties": {}, "additionalProperties": false});
    assert_eq!(
        run(a.clone(), loose, Direction::Input)[0].0,
        Severity::Compatible
    );
    let changes = run(a, strict, Direction::Input);
    assert!(
        changes
            .iter()
            .any(|(s, p, _)| *s == Severity::Breaking && p == "schema.properties.old")
    );
}

#[test]
fn unknown_keyword_changes_are_breaking_and_cycles_terminate() {
    let a = json!({"type": "string", "contentEncoding": "base64"});
    let b = json!({"type": "string"});
    assert_eq!(run(a, b, Direction::Input)[0].0, Severity::Breaking);
    let cyc_a = json!({"$defs": {"N": {"properties": {"next": {"$ref": "#/$defs/N"}}}}, "$ref": "#/$defs/N"});
    let cyc_b = json!({"$defs": {"N": {"properties": {"next": {"$ref": "#/$defs/N"}, "v": {"type": "integer"}}}}, "$ref": "#/$defs/N"});
    let changes = run(cyc_a, cyc_b, Direction::Input);
    assert!(!changes.is_empty());
}

#[test]
fn a_schema_that_holds_itself_is_compared_once() {
    let tree = |value: &str| {
        json!({"type": "object", "properties": {
            "left": {"$ref": "#"},
            "right": {"$ref": "#"},
            "value": {"type": value}
        }})
    };
    let changes = run(tree("string"), tree("number"), Direction::Input);
    let paths: Vec<&str> = changes.iter().map(|(_, path, _)| path.as_str()).collect();
    assert_eq!(paths, ["schema.properties.value.type"]);
}
