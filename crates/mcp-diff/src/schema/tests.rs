//! How severe each change to a JSON Schema is, in each direction.

use super::*;
use crate::ItemKind;
use serde_json::json;

fn run(before: Value, after: Value, direction: Direction) -> Vec<(Severity, String, String)> {
    let tool = Item {
        kind: ItemKind::Tool,
        name: "t",
    };
    compare(tool, direction, "schema", (&before, &after))
        .into_iter()
        .map(|change| (change.severity, change.path, change.summary))
        .collect()
}

#[test]
fn new_required_input_field_is_breaking_and_optional_is_compatible() {
    let before =
        json!({"type": "object", "properties": {"a": {"type": "number"}}, "required": ["a"]});
    let after = json!({"type": "object", "properties": {"a": {"type": "number"}, "p": {"type": "integer"}, "q": {"type": "string"}}, "required": ["a", "p"]});
    let changes = run(before, after, Direction::Input);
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
        changes
            .iter()
            .find(|change| change.1 == path)
            .map(|change| change.0)
    };
    let before = json!({"type": "string", "minLength": 1, "maxLength": 80});
    let after = json!({"type": "string", "minLength": 2, "maxLength": 100, "pattern": "^[a-z]+$"});
    let input = run(before.clone(), after.clone(), Direction::Input);
    assert_eq!(at(&input, "schema.minLength"), Some(Severity::Breaking));
    assert_eq!(at(&input, "schema.maxLength"), Some(Severity::Compatible));
    assert_eq!(at(&input, "schema.pattern"), Some(Severity::Breaking));
    let output = run(before, after, Direction::Output);
    assert_eq!(at(&output, "schema.minLength"), Some(Severity::Compatible));
    assert_eq!(at(&output, "schema.maxLength"), Some(Severity::Breaking));
    assert_eq!(at(&output, "schema.pattern"), Some(Severity::Compatible));

    // A dropped bound loosens; a format that changes breaks either way.
    let before = json!({"type": "number", "minimum": 0, "format": "float"});
    let after = json!({"type": "number", "format": "double", "multipleOf": 0.5});
    let changes = run(before, after, Direction::Input);
    assert_eq!(at(&changes, "schema.minimum"), Some(Severity::Compatible));
    assert_eq!(at(&changes, "schema.format"), Some(Severity::Breaking));
    assert_eq!(at(&changes, "schema.multipleOf"), Some(Severity::Breaking));
}

#[test]
fn output_direction_flips_tightening() {
    let before = json!({"type": "object", "properties": {"v": {"type": "number", "minimum": 0}}, "required": ["v"]});
    let after = json!({"type": "object", "properties": {"v": {"type": "number", "minimum": 1}}});
    let input = run(before.clone(), after.clone(), Direction::Input);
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
    let output = run(before, after, Direction::Output);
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
    let before = json!({"properties": {"e": {"enum": ["x", "y"]}, "n": {"anyOf": [{"type": "string"}, {"type": "null"}]}, "t": {"type": "integer", "description": "old"}}});
    let after = json!({"properties": {"e": {"enum": ["x"]}, "n": {"type": "string"}, "t": {"type": "integer", "description": "new"}}});
    let changes = run(before, after, Direction::Input);
    assert!(
        changes
            .iter()
            .any(|(severity, path, message)| *severity == Severity::Breaking
                && path == "schema.properties.e.enum"
                && message.contains("removed: \"y\""))
    );
    assert!(
        changes
            .iter()
            .any(|(severity, path, _)| *severity == Severity::Breaking
                && path == "schema.properties.n.type")
    );
    assert!(
        changes
            .iter()
            .any(|(severity, path, _)| *severity == Severity::Cosmetic
                && path == "schema.properties.t.description")
    );
}

#[test]
fn refs_are_resolved_through_defs() {
    let before = json!({"$defs": {"P": {"type": "object", "properties": {"x": {"type": "string"}}}}, "properties": {"p": {"$ref": "#/$defs/P"}}});
    let after = json!({"$defs": {"P": {"type": "object", "properties": {"x": {"type": "string"}, "y": {"type": "string"}}, "required": ["y"]}}, "properties": {"p": {"$ref": "#/$defs/P"}}});
    let changes = run(before, after, Direction::Input);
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
    let before = json!({"properties": {"old": {"type": "string"}}});
    let loose = json!({"properties": {}});
    let strict = json!({"properties": {}, "additionalProperties": false});
    assert_eq!(
        run(before.clone(), loose, Direction::Input)[0].0,
        Severity::Compatible
    );
    let changes = run(before, strict, Direction::Input);
    assert!(
        changes
            .iter()
            .any(|(severity, path, _)| *severity == Severity::Breaking
                && path == "schema.properties.old")
    );
}

#[test]
fn unknown_keyword_changes_are_breaking_and_cycles_terminate() {
    let before = json!({"type": "string", "contentEncoding": "base64"});
    let after = json!({"type": "string"});
    assert_eq!(
        run(before, after, Direction::Input)[0].0,
        Severity::Breaking
    );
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
