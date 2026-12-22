//! One labelled field row, and the hints and reasons shown under its control.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};
use mcp_schema_form::{Field, FormModel};
use serde_json::Value;

use super::ToolForm;
use crate::theme::tokens;
use crate::views::{mono, muted};

pub(super) fn kind_label(model: &FormModel) -> &'static str {
    model.kind_label()
}

/// Returns one form row: 140px mono label with required marker, then the control.
pub(super) fn row(
    cx: &Context<ToolForm>,
    field: &Field,
    control: AnyElement,
    trailing: Option<AnyElement>,
) -> AnyElement {
    let theme = *tokens(cx);
    let model = &field.model;
    let hint = hints(model);
    let block = matches!(
        model,
        FormModel::Object { .. }
            | FormModel::Array { .. }
            | FormModel::Unknown { .. }
            | FormModel::OneOf { .. }
    );
    h_flex()
        .gap(px(16.))
        .when(block, Styled::items_start)
        .child(
            h_flex()
                .w(px(140.))
                .flex_none()
                .gap(px(4.))
                .when(block, |element| element.pt(px(6.)))
                .child(mono(cx, 12., field.name.clone()).text_color(theme.muted))
                .when(field.required, |element| {
                    element.child(div().text_size(px(12.)).text_color(theme.accent).child("*"))
                })
                .children(trailing),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(control)
                .children(
                    model
                        .meta()
                        .description
                        .clone()
                        .map(|description| muted(cx, 11., description)),
                )
                .when(!hint.is_empty(), |element| {
                    element.child(muted(cx, 11., hint))
                }),
        )
        .into_any_element()
}

/// Returns what a field accepts beyond its type, as the schema states it.
///
/// Its format, lengths, pattern, bounds, examples and deprecation.
pub(super) fn hints(model: &FormModel) -> String {
    let mut parts = Vec::new();
    match model {
        FormModel::Text {
            format,
            min_length,
            max_length,
            pattern,
            ..
        } => {
            parts.extend(format.clone());
            match (min_length, max_length) {
                (Some(min), Some(max)) => parts.push(format!("{min}–{max} characters")),
                (Some(min), None) => parts.push(format!("at least {min} characters")),
                (None, Some(max)) => parts.push(format!("at most {max} characters")),
                (None, None) => {}
            }
            parts.extend(pattern.as_ref().map(|pattern| format!("matches {pattern}")));
        }
        FormModel::Number { bounds, .. } | FormModel::Integer { bounds, .. } => {
            parts.extend(bounds.minimum.map(|minimum| format!("≥ {minimum}")));
            parts.extend(
                bounds
                    .exclusive_minimum
                    .map(|minimum| format!("> {minimum}")),
            );
            parts.extend(bounds.maximum.map(|maximum| format!("≤ {maximum}")));
            parts.extend(
                bounds
                    .exclusive_maximum
                    .map(|maximum| format!("< {maximum}")),
            );
            parts.extend(bounds.multiple_of.map(|step| format!("multiple of {step}")));
        }
        _ => {}
    }
    let meta = model.meta();
    if !meta.examples.is_empty() {
        let examples: Vec<String> = meta.examples.iter().map(Value::to_string).collect();
        parts.push(format!("e.g. {}", examples.join(", ")));
    }
    if meta.nullable {
        parts.push("or null".to_owned());
    }
    if meta.deprecated {
        parts.push("deprecated".to_owned());
    }
    parts.join(" · ")
}

/// Returns why the form drew a schema as raw JSON rather than as fields.
pub(super) fn unknown_reason(schema: &Value) -> String {
    const CONSTRUCTS: [&str; 9] = [
        "allOf",
        "anyOf",
        "not",
        "if",
        "patternProperties",
        "additionalProperties",
        "dependentSchemas",
        "prefixItems",
        "$ref",
    ];
    let used: Vec<&str> = CONSTRUCTS
        .into_iter()
        .filter(|key| schema.get(key).is_some())
        .collect();
    if !used.is_empty() {
        return format!("It uses {}", used.join(", "));
    }
    match schema.get("type") {
        None => "It names no type".to_owned(),
        Some(Value::Array(types)) => format!(
            "it allows several types: {}",
            types
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Some(other) => format!("Type {other} has no form"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_says_what_it_accepts() {
        let model = FormModel::from_schema(&serde_json::json!({
            "type": "integer", "minimum": 1, "exclusiveMaximum": 10,
            "examples": [3], "deprecated": true
        }));
        assert_eq!(hints(&model), "≥ 1 · < 10 · e.g. 3 · deprecated");
        let text = FormModel::from_schema(&serde_json::json!({
            "type": "string", "format": "uri", "maxLength": 80
        }));
        assert_eq!(hints(&text), "uri · at most 80 characters");
    }

    #[test]
    fn a_schema_without_a_form_says_why() {
        let reason = |schema: Value| unknown_reason(&schema);
        assert_eq!(
            reason(serde_json::json!({"allOf": [], "not": {}})),
            "It uses allOf, not"
        );
        assert_eq!(reason(serde_json::json!({})), "It names no type");
        assert_eq!(
            reason(serde_json::json!({"type": ["string", "integer"]})),
            "it allows several types: string, integer"
        );
    }
}
