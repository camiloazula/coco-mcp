//! The rows of a parameter table, and the example values.

use super::*;

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {"type": "string", "description": "Where to look"},
            "when": {"type": "string", "format": "date-time"},
            "mode": {"type": "string", "enum": ["fast", "full"], "default": "fast"},
            "options": {
                "type": "object",
                "properties": {
                    "recursive": {"type": "boolean"},
                    "depth": {"type": "integer", "minimum": 1}
                },
                "required": ["depth"]
            },
            "tags": {"type": "array", "items": {"type": "string"}},
            "rows": {"type": "array", "items": {"$ref": "#/$defs/Row"}},
            "node": {"$ref": "#/$defs/Node"}
        },
        "required": ["path", "options"],
        "$defs": {
            "Row": {"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"]},
            "Node": {"type": "object", "properties": {"child": {"$ref": "#/$defs/Node"}}}
        }
    })
}

#[test]
fn rows_nest_under_their_parent() {
    let rows = params(&schema());
    let paths: Vec<&str> = rows.iter().map(|param| param.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "path",
            "when",
            "mode",
            "options",
            "options.recursive",
            "options.depth",
            "tags",
            "rows",
            "rows[].id",
            "node",
            "node.child",
        ]
    );
    let row = |path: &str| rows.iter().find(|param| param.path == path).unwrap();
    assert!(row("path").required);
    assert!(!row("when").required);
    assert_eq!(row("when").ty, "string (date-time)");
    assert_eq!(row("mode").choices, vec![json!("fast"), json!("full")]);
    assert_eq!(row("mode").default, Some(json!("fast")));
    assert!(row("options.depth").required);
    assert_eq!(row("options.depth").depth, 1);
    assert_eq!(row("tags").ty, "array<string>");
    assert_eq!(row("rows").ty, "array<object>");
    assert_eq!(row("path").description.as_deref(), Some("Where to look"));
}

#[test]
fn a_schema_that_refers_to_itself_stops() {
    let rows = params(&schema());
    assert_eq!(
        rows.iter()
            .filter(|param| param.path.starts_with("node"))
            .count(),
        2
    );
    assert_eq!(
        example_value(&json!({"$ref": "#/$defs/Node", "$defs": schema()["$defs"]})),
        json!({"child": null})
    );
}

#[test]
fn examples_fill_required_properties() {
    assert_eq!(
        example_value(&schema()),
        json!({"path": "string", "options": {"depth": 1}})
    );
}

#[test]
fn examples_use_what_the_schema_offers() {
    let schema = json!({
        "type": "object",
        "properties": {
            "a": {"type": "string", "examples": ["Paris"]},
            "b": {"type": "integer", "default": 3},
            "c": {"oneOf": [{"type": "string"}, {"type": "integer"}]}
        }
    });
    assert_eq!(
        example_value(&schema),
        json!({"a": "Paris", "b": 3, "c": "string"})
    );
}

#[test]
fn constants_are_the_choices() {
    let schema = json!({"type": "object", "properties": {
        "role": {"oneOf": [{"const": "admin"}, {"const": "user"}]},
        "mode": {"type": "string", "enum": ["a", "b"]}
    }});
    let rows = params(&schema);
    assert_eq!(rows[0].choices, vec![json!("admin"), json!("user")]);
    assert_eq!(rows[1].choices, vec![json!("a"), json!("b")]);
}

#[test]
fn each_variant_of_a_union_is_its_own_group() {
    let schema = json!({"type": "object", "properties": {
        "shape": {"oneOf": [
            {"type": "object", "description": "A circle.",
             "properties": {"radius": {"type": "number"}, "kind": {"const": "circle"}},
             "required": ["kind", "radius"]},
            {"title": "Rectangle", "type": "object",
             "properties": {"width": {"type": "number"}, "height": {"type": "number"}},
             "required": ["width"]},
            {"$ref": "#/$defs/Dot"}
        ]}
    }, "$defs": {"Dot": {"type": "object", "properties": {"at": {"type": "integer"}}}}});
    let rows = params(&schema);
    let shown: Vec<(String, &str, usize, bool)> = rows
        .iter()
        .map(|param| {
            let name = match &param.variant {
                Some(label) => format!("variant {label}"),
                None => param.path.clone(),
            };
            (name, param.name.as_str(), param.depth, param.required)
        })
        .collect();
    let expected: Vec<(String, &str, usize, bool)> = vec![
        ("shape".into(), "shape", 0, false),
        ("variant circle".into(), "circle", 1, false),
        ("shape.radius".into(), "radius", 2, true),
        ("shape.kind".into(), "kind", 2, true),
        ("variant Rectangle".into(), "Rectangle", 1, false),
        ("shape.width".into(), "width", 2, true),
        ("shape.height".into(), "height", 2, false),
        ("variant Dot".into(), "Dot", 1, false),
        ("shape.at".into(), "at", 2, false),
    ];
    assert_eq!(shown, expected);
    assert_eq!(rows[1].description.as_deref(), Some("A circle."));
    assert_eq!(rows[3].choices, vec![json!("circle")]);
}

#[test]
fn an_object_or_null_keeps_its_required_fields() {
    let schema = json!({"type": "object", "properties": {
        "address": {"anyOf": [
            {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
            {"type": "null"}
        ]}
    }});
    let rows = params(&schema);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|param| param.variant.is_none()));
    assert_eq!(rows[1].path, "address.city");
    assert!(rows[1].required);
}

#[test]
fn bounds_are_read() {
    let schema = json!({"type": "object", "properties": {
        "word": {"type": "string", "minLength": 2, "maxLength": 8, "pattern": "^[a-z]+$"},
        "n": {"type": "integer", "minimum": 0, "exclusiveMaximum": 10}
    }});
    let rows = params(&schema);
    assert_eq!(
        rows[0].limits,
        vec![
            ("Min length", json!(2)),
            ("Max length", json!(8)),
            ("Pattern", json!("^[a-z]+$"))
        ]
    );
    assert_eq!(
        rows[1].limits,
        vec![("Minimum", json!(0)), ("Below", json!(10))]
    );
}

#[test]
fn union_types_are_named() {
    let schema = json!({"type": "object", "properties": {
        "v": {"anyOf": [{"type": "string"}, {"type": "null"}]},
        "w": {"type": ["integer", "null"]}
    }});
    let rows = params(&schema);
    assert_eq!(rows[0].ty, "string | null");
    assert_eq!(rows[1].ty, "integer | null");
}
