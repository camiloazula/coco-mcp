//! The form each kind of JSON Schema becomes.

use super::*;
use serde_json::json;

#[test]
fn resolves_defs_and_definitions() {
    let schema = json!({
        "$defs": {"Name": {"type": "string", "description": "a name"}},
        "definitions": {"Age": {"type": "integer", "minimum": 0}},
        "type": "object",
        "properties": {
            "name": {"$ref": "#/$defs/Name", "title": "Name override"},
            "age": {"$ref": "#/definitions/Age"}
        },
        "required": ["name"]
    });
    let model = FormModel::from_schema(&schema);
    let name = model.field("name").unwrap();
    assert!(name.required);
    assert!(matches!(name.model, FormModel::Text { .. }));
    assert_eq!(name.model.meta().title.as_deref(), Some("Name override"));
    assert_eq!(name.model.meta().description.as_deref(), Some("a name"));
    let age = model.field("age").unwrap();
    assert!(
        matches!(age.model, FormModel::Integer { ref bounds, .. } if bounds.minimum == Some(0.0))
    );
}

#[test]
fn cyclic_refs_fall_back_to_unknown() {
    let schema = json!({
        "$defs": {"Node": {"type": "object", "properties": {"next": {"$ref": "#/$defs/Node"}}}},
        "$ref": "#/$defs/Node"
    });
    let model = FormModel::from_schema(&schema);
    assert!(matches!(model, FormModel::Object { .. }));
    assert!(model.has_unknown());
}

#[test]
fn unwraps_nullable_anyof_and_type_arrays() {
    let schema = json!({
        "type": "object",
        "properties": {
            "a": {"anyOf": [{"type": "string"}, {"type": "null"}], "default": null},
            "b": {"type": ["integer", "null"]},
            "c": {"oneOf": [{"type": "null"}, {"type": "boolean"}]}
        }
    });
    let model = FormModel::from_schema(&schema);
    for (name, kind) in [("a", "text"), ("b", "integer"), ("c", "bool")] {
        let field = model.field(name).unwrap();
        assert_eq!(field.model.kind(), kind, "{name}");
        assert!(field.model.meta().nullable, "{name}");
    }
}

#[test]
fn enums_and_const_unions() {
    let schema = json!({
        "type": "object",
        "properties": {
            "color": {"enum": ["red", "green", null]},
            "mode": {"oneOf": [
                {"const": "fast", "title": "Fast"},
                {"const": "slow", "title": "Slow"}
            ]},
            "one": {"const": 1}
        }
    });
    let model = FormModel::from_schema(&schema);
    match &model.field("color").unwrap().model {
        FormModel::Enum { options, meta } => {
            assert_eq!(options.len(), 2);
            assert!(meta.nullable);
        }
        other => panic!("{other:?}"),
    }
    match &model.field("mode").unwrap().model {
        FormModel::Enum { options, .. } => {
            assert_eq!(options[0].label, "Fast");
            assert_eq!(options[1].value, json!("slow"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        model.field("one").unwrap().model,
        FormModel::Enum { .. }
    ));
}

#[test]
fn oneof_with_objects_becomes_variants() {
    let schema = json!({
        "oneOf": [
            {"type": "object", "title": "By id", "properties": {"id": {"type": "integer"}}},
            {"type": "object", "properties": {"name": {"type": "string"}}}
        ]
    });
    match FormModel::from_schema(&schema) {
        FormModel::OneOf { variants, .. } => {
            assert_eq!(variants[0].label, "By id");
            assert_eq!(variants[1].label, "object");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn multiple_types_become_variants() {
    let schema = json!({"type": ["string", "integer"]});
    match FormModel::from_schema(&schema) {
        FormModel::OneOf { variants, .. } => {
            let labels: Vec<&str> = variants
                .iter()
                .map(|variant| variant.label.as_str())
                .collect();
            assert_eq!(labels, ["string", "integer"]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn variants_are_named_by_tag_kind_or_place() {
    // Tagged objects take the tag's one value.
    let shapes = json!({"oneOf": [
        {"type": "object", "properties": {"kind": {"type": "string", "const": "circle"}, "radius": {"type": "number"}}, "required": ["kind"]},
        {"type": "object", "properties": {"kind": {"type": "string", "enum": ["rect"]}, "width": {"type": "number"}}, "required": ["kind"]}
    ]});
    let labels = |schema: &Value| match FormModel::from_schema(schema) {
        FormModel::OneOf { variants, .. } => variants
            .into_iter()
            .map(|variant| variant.label)
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(labels(&shapes), ["circle", "rect"]);
    // Untagged objects that read the same are numbered.
    let plain = json!({"oneOf": [
        {"type": "object", "properties": {"a": {"type": "string"}}},
        {"type": "object", "properties": {"b": {"type": "string"}}}
    ]});
    assert_eq!(labels(&plain), ["object 1", "object 2"]);
}

#[test]
fn arrays_maps_and_tuples() {
    let schema = json!({
        "type": "object",
        "properties": {
            "list": {"type": "array", "items": {"type": "string"}, "minItems": 1},
            "map": {"type": "object", "additionalProperties": {"type": "number"}},
            "tuple": {"type": "array", "items": [{"type": "string"}]},
            "anything": {},
            "empty": {"type": "object"}
        }
    });
    let model = FormModel::from_schema(&schema);
    assert_eq!(model.field("list").unwrap().model.kind(), "array");
    assert_eq!(model.field("map").unwrap().model.kind(), "unknown");
    assert_eq!(model.field("tuple").unwrap().model.kind(), "unknown");
    assert_eq!(model.field("anything").unwrap().model.kind(), "unknown");
    assert_eq!(model.field("empty").unwrap().model.kind(), "object");
}

#[test]
fn all_of_merges_object_parts() {
    let schema = json!({
        "$defs": {"Base": {"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"]}},
        "allOf": [
            {"$ref": "#/$defs/Base"},
            {"type": "object", "properties": {"name": {"type": "string"}}}
        ]
    });
    let model = FormModel::from_schema(&schema);
    assert!(model.field("id").unwrap().required);
    assert!(!model.field("name").unwrap().required);
}

#[test]
fn inferred_types_and_metadata() {
    let schema = json!({
        "type": "object",
        "properties": {
            "s": {"minLength": 2, "deprecated": true, "examples": ["ab"]},
            "n": {"maximum": 5, "default": 2, "description": "d"}
        }
    });
    let model = FormModel::from_schema(&schema);
    let text = &model.field("s").unwrap().model;
    assert_eq!(text.kind(), "text");
    assert!(text.meta().deprecated);
    assert_eq!(text.meta().examples.len(), 1);
    let n = &model.field("n").unwrap().model;
    assert_eq!(n.kind(), "number");
    assert_eq!(n.meta().default, Some(json!(2)));
    assert_eq!(n.meta().description.as_deref(), Some("d"));
}

#[test]
fn garbage_never_panics() {
    for schema in [
        json!(null),
        json!(false),
        json!("x"),
        json!([1]),
        json!({"type": 5}),
        json!({"$ref": "#/nope"}),
    ] {
        let model = FormModel::from_schema(&schema);
        assert_eq!(model.kind(), "unknown");
    }
}

#[test]
fn all_of_adds_to_the_properties_beside_it() {
    let model = FormModel::from_schema(&json!({
        "type": "object",
        "properties": {"own": {"type": "string"}},
        "required": ["own"],
        "allOf": [{"properties": {"added": {"type": "boolean"}}, "required": ["added"]}]
    }));
    assert_eq!(model.field("own").map(|field| field.required), Some(true));
    assert_eq!(model.field("added").map(|field| field.required), Some(true));
}
