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
    let model = model();
    let value = model.default_json();
    assert_eq!(
        value,
        json!({"name": "", "n": 1.5, "i": 1, "b": true, "e": "x", "tags": ["", ""], "nul": "", "raw": {}, "u": ""})
    );
    assert!(crate::validate(&m_schema(), &value).is_empty());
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
    let model = model();
    let mut state = FormState::initial(&model);
    if let FormState::Object(values) = &mut state {
        values[1] = Some(FormState::Number("abc".into()));
    }
    let err = state.to_json(&model).unwrap_err();
    assert_eq!(err.path, "$.n");
    assert!(err.message.contains("not a number"));

    let mut state = FormState::initial(&model);
    if let FormState::Object(values) = &mut state {
        values[0] = None;
    }
    assert_eq!(state.to_json(&model).unwrap_err().path, "$.name");

    let mut state = FormState::initial(&model);
    if let FormState::Object(values) = &mut state {
        values[5] = Some(FormState::Array(vec![
            FormState::Text("a".into()),
            FormState::Bool(true),
        ]));
    }
    assert_eq!(state.to_json(&model).unwrap_err().path, "$.tags[1]");

    let mut state = FormState::initial(&model);
    if let FormState::Object(values) = &mut state {
        values[8] = Some(FormState::Raw("{".into()));
    }
    assert_eq!(state.to_json(&model).unwrap_err().path, "$.raw");
}

#[test]
fn a_null_default_starts_null_and_blank_is_the_zero_value() {
    let model = FormModel::from_schema(&json!({"type": ["string", "null"], "default": null}));
    assert!(matches!(FormState::initial(&model), FormState::Null));
    assert!(matches!(FormState::blank(&model), FormState::Text(text) if text.is_empty()));
}

#[test]
fn an_unfilled_number_is_empty_unless_the_schema_gives_one() {
    let model = FormModel::from_schema(&json!({
        "type": "object",
        "required": ["count", "ratio", "days", "span"],
        "properties": {
            "count": {"type": "integer"},
            "ratio": {"type": "number", "minimum": 1.5},
            "days": {"type": "integer", "default": 3},
            "span": {
                "type": "object",
                "properties": {"hours": {"type": "integer"}},
                "default": {"hours": 5}
            }
        }
    }));
    let FormState::Object(values) = FormState::unfilled(&model) else {
        panic!("an object");
    };
    let hours = FormState::Object(vec![Some(FormState::Integer("5".into()))]);
    assert_eq!(
        values,
        [
            Some(FormState::Integer(String::new())),
            Some(FormState::Number(String::new())),
            Some(FormState::Integer("3".into())),
            Some(hours),
        ]
    );
}

#[test]
fn null_only_where_nullable() {
    let model = model();
    let mut state = FormState::initial(&model);
    if let FormState::Object(values) = &mut state {
        values[7] = Some(FormState::Null);
    }
    assert_eq!(state.to_json(&model).unwrap()["nul"], Value::Null);
    if let FormState::Object(values) = &mut state {
        values[0] = Some(FormState::Null);
    }
    assert_eq!(state.to_json(&model).unwrap_err().path, "$.name");
}

#[test]
fn state_from_value_round_trips() {
    let model = model();
    let value = json!({"name": "a", "n": 2.5, "i": 3, "b": false, "e": "y", "tags": ["t"], "opt": "o", "nul": null, "raw": {"k": 1}, "u": 7});
    let state = FormState::from_value(&model, &value).unwrap();
    assert_eq!(state.to_json(&model).unwrap(), value);
    assert!(
        FormState::from_value(&model, &json!({"name": 1})).is_some(),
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
