//! The values a form starts with, writes as JSON and reads back.

use super::*;
use serde_json::json;

fn model() -> FormModel {
    FormModel::from_schema(&json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "n": {"type": "number", "minimum": 1.5},
            "i": {"type": "integer", "exclusiveMinimum": 0},
            "b": {"type": "boolean", "default": true},
            "e": {"enum": ["x", "y"]},
            "tags": {"type": "array", "items": {"type": "string"}, "minItems": 2},
            "opt": {"type": "string"},
            "nul": {"type": ["string", "null"]},
            "raw": {"additionalProperties": {"type": "integer"}, "type": "object"},
            "u": {"oneOf": [{"type": "string"}, {"type": "integer"}]}
        },
        "required": ["name", "n", "i", "b", "e", "tags", "nul", "raw", "u"]
    }))
}

#[test]
fn initial_state_respects_defaults_bounds_and_required() {
    let m = model();
    let v = m.default_json();
    assert_eq!(
        v,
        json!({"name": "", "n": 1.5, "i": 1, "b": true, "e": "x", "tags": ["", ""], "nul": "", "raw": {}, "u": ""})
    );
    assert!(crate::validate(&m_schema(), &v).is_empty());
}

fn m_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "n": {"type": "number", "minimum": 1.5},
            "i": {"type": "integer", "exclusiveMinimum": 0},
            "b": {"type": "boolean", "default": true},
            "e": {"enum": ["x", "y"]},
            "tags": {"type": "array", "items": {"type": "string"}, "minItems": 2},
            "opt": {"type": "string"},
            "nul": {"type": ["string", "null"]},
            "raw": {"additionalProperties": {"type": "integer"}, "type": "object"},
            "u": {"oneOf": [{"type": "string"}, {"type": "integer"}]}
        },
        "required": ["name", "n", "i", "b", "e", "tags", "nul", "raw", "u"]
    })
}

#[test]
fn errors_carry_paths() {
    let m = model();
    let mut state = FormState::initial(&m);
    if let FormState::Object(values) = &mut state {
        values[1] = Some(FormState::Number("abc".into()));
    }
    let err = state.to_json(&m).unwrap_err();
    assert_eq!(err.path, "$.n");
    assert!(err.message.contains("not a number"));

    let mut state = FormState::initial(&m);
    if let FormState::Object(values) = &mut state {
        values[0] = None;
    }
    assert_eq!(state.to_json(&m).unwrap_err().path, "$.name");

    let mut state = FormState::initial(&m);
    if let FormState::Object(values) = &mut state {
        values[5] = Some(FormState::Array(vec![
            FormState::Text("a".into()),
            FormState::Bool(true),
        ]));
    }
    assert_eq!(state.to_json(&m).unwrap_err().path, "$.tags[1]");

    let mut state = FormState::initial(&m);
    if let FormState::Object(values) = &mut state {
        values[8] = Some(FormState::Raw("{".into()));
    }
    assert_eq!(state.to_json(&m).unwrap_err().path, "$.raw");
}

#[test]
fn a_null_default_starts_null_and_blank_is_the_zero_value() {
    let m = FormModel::from_schema(&json!({"type": ["string", "null"], "default": null}));
    assert!(matches!(FormState::initial(&m), FormState::Null));
    assert!(matches!(FormState::blank(&m), FormState::Text(s) if s.is_empty()));
}

#[test]
fn null_only_where_nullable() {
    let m = model();
    let mut state = FormState::initial(&m);
    if let FormState::Object(values) = &mut state {
        values[7] = Some(FormState::Null);
    }
    assert_eq!(state.to_json(&m).unwrap()["nul"], Value::Null);
    if let FormState::Object(values) = &mut state {
        values[0] = Some(FormState::Null);
    }
    assert_eq!(state.to_json(&m).unwrap_err().path, "$.name");
}

#[test]
fn state_from_value_round_trips() {
    let m = model();
    let value = json!({"name": "a", "n": 2.5, "i": 3, "b": false, "e": "y", "tags": ["t"], "opt": "o", "nul": null, "raw": {"k": 1}, "u": 7});
    let state = FormState::from_value(&m, &value).unwrap();
    assert_eq!(state.to_json(&m).unwrap(), value);
    assert!(
        FormState::from_value(&m, &json!({"name": 1})).is_some(),
        "wrong types are dropped, not fatal"
    );
    assert!(
        FormState::from_value(
            &FormModel::from_schema(&json!({"type": "string"})),
            &json!(1)
        )
        .is_none()
    );
}

#[test]
fn a_number_default_passes_an_exclusive_bound_of_any_size() {
    for min in [0.0, 1.0, 2.0, 1e6] {
        let bounds = crate::model::NumberBounds {
            exclusive_minimum: Some(min),
            ..Default::default()
        };
        let n: f64 = zero_within(&bounds, false).parse().unwrap();
        assert!(n > min, "{n} is not above {min}");
    }
    let bounds = crate::model::NumberBounds {
        exclusive_maximum: Some(-2.0),
        ..Default::default()
    };
    let n: f64 = zero_within(&bounds, false).parse().unwrap();
    assert!(n < -2.0, "{n} is not below -2");
}

#[test]
fn an_integer_default_stays_inside_a_fractional_bound() {
    let default = |schema: &Value| FormModel::from_schema(schema).default_json();
    for (schema, number) in [
        (json!({"type": "integer", "maximum": -0.5}), -1),
        (json!({"type": "integer", "exclusiveMaximum": -0.5}), -1),
        (json!({"type": "integer", "exclusiveMaximum": 0}), -1),
        (json!({"type": "integer", "minimum": 0.5}), 1),
        (json!({"type": "integer", "exclusiveMinimum": 0.5}), 1),
        (json!({"type": "integer", "exclusiveMinimum": 1}), 2),
    ] {
        assert_eq!(default(&schema), json!(number), "{schema}");
    }
}
