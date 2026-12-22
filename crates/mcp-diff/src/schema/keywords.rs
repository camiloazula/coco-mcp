//! The keywords that constrain a value itself, not what is inside it.
//!
//! Each function returns the keywords it compared.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Comparison, Versions, forbids_others};
use crate::change::Severity;

/// Keywords that change what a person reads, not what is accepted.
const METADATA: [&str; 10] = [
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "$comment",
    "$schema",
    "$id",
    "readOnly",
    "writeOnly",
];

/// Bounds that a higher value makes stricter.
const LOWER_BOUNDS: [&str; 5] = [
    "minimum",
    "exclusiveMinimum",
    "minLength",
    "minItems",
    "minProperties",
];

/// Bounds that a higher value makes looser.
const UPPER_BOUNDS: [&str; 5] = [
    "maximum",
    "exclusiveMaximum",
    "maxLength",
    "maxItems",
    "maxProperties",
];

/// Compares the keywords that only describe the value.
pub(super) fn compare_metadata(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 10] {
    for key in METADATA {
        let (before, after) = versions.get(key);
        if before != after {
            let summary = format!("{key} changed");
            comparison.add_keyword(Severity::Cosmetic, versions, key, summary);
        }
    }
    METADATA
}

/// Compares the accepted types, `null` among them.
pub(super) fn compare_types(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 1] {
    let (before, after) = (types(versions.before), types(versions.after));
    if before != after {
        let severity = if before.is_empty() || after.is_empty() {
            Severity::Breaking
        } else if after.is_superset(&before) {
            comparison.direction.loosen()
        } else if before.is_superset(&after) {
            comparison.direction.tighten()
        } else {
            Severity::Breaking
        };
        let summary = format!("type {} → {}", type_text(&before), type_text(&after));
        comparison.add_keyword(severity, versions, "type", summary);
    }
    ["type"]
}

/// Returns the types a schema accepts; none when it names none.
fn types(schema: &Map<String, Value>) -> BTreeSet<&str> {
    let mut types: BTreeSet<&str> = match schema.get("type") {
        Some(Value::String(name)) => BTreeSet::from([name.as_str()]),
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).collect(),
        _ => BTreeSet::new(),
    };
    let accepts_null = ["anyOf", "oneOf"]
        .into_iter()
        .filter_map(|key| schema.get(key)?.as_array())
        .flatten()
        .any(|alternative| alternative.get("type").and_then(Value::as_str) == Some("null"));
    if accepts_null {
        types.insert("null");
    }
    types
}

fn type_text(types: &BTreeSet<&str>) -> String {
    if types.is_empty() {
        return "any".to_owned();
    }
    types.iter().copied().collect::<Vec<_>>().join("|")
}

/// Compares the values a schema lists: `enum` and `const`.
pub(super) fn compare_enum(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 2] {
    let (before, after) = versions.get("enum");
    let (before, after) = (listed_values(before), listed_values(after));
    let removed: Vec<&str> = before.difference(&after).map(String::as_str).collect();
    if !removed.is_empty() {
        let summary = format!("enum values removed: {}", removed.join(", "));
        comparison.add_keyword(comparison.direction.tighten(), versions, "enum", summary);
    }
    let added: Vec<&str> = after.difference(&before).map(String::as_str).collect();
    if !added.is_empty() {
        let summary = format!("enum values added: {}", added.join(", "));
        comparison.add_keyword(comparison.direction.loosen(), versions, "enum", summary);
    }
    let (before, after) = versions.get("const");
    if before != after {
        comparison.add_keyword(Severity::Breaking, versions, "const", "const changed");
    }
    ["enum", "const"]
}

/// Returns each value of a list as its JSON text.
fn listed_values(list: Option<&Value>) -> BTreeSet<String> {
    let values = list.and_then(Value::as_array);
    values
        .into_iter()
        .flatten()
        .map(ToString::to_string)
        .collect()
}

/// Compares the bounds of a number, a length and a count.
pub(super) fn compare_bounds(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> impl Iterator<Item = &'static str> + use<> {
    let lower = LOWER_BOUNDS.map(|key| (key, true));
    let upper = UPPER_BOUNDS.map(|key| (key, false));
    for (key, higher_is_stricter) in lower.into_iter().chain(upper) {
        let (before, after) = versions.get(key);
        let (before, after) = (
            before.and_then(Value::as_f64),
            after.and_then(Value::as_f64),
        );
        let is_stricter = match (before, after) {
            _ if before == after => continue,
            (Some(before), Some(after)) => (after > before) == higher_is_stricter,
            (before, _) => before.is_none(),
        };
        let severity = comparison.direction.severity_of(is_stricter);
        let summary = format!("{key} {} → {}", bound_text(before), bound_text(after));
        comparison.add_keyword(severity, versions, key, summary);
    }
    LOWER_BOUNDS.into_iter().chain(UPPER_BOUNDS)
}

fn bound_text(bound: Option<f64>) -> String {
    bound.map_or_else(|| "none".to_owned(), |bound| bound.to_string())
}

/// Compares the constraints that have no order: one is there, or another.
pub(super) fn compare_values(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 4] {
    let keys = ["pattern", "format", "multipleOf", "uniqueItems"];
    for key in keys {
        let severity = match versions.get(key) {
            (before, after) if before == after => continue,
            (None, Some(_)) => comparison.direction.tighten(),
            (Some(_), None) => comparison.direction.loosen(),
            _ => Severity::Breaking,
        };
        comparison.add_keyword(severity, versions, key, format!("{key} changed"));
    }
    keys
}

/// Compares whether a property the schema does not name is accepted.
pub(super) fn compare_additional_properties(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 1] {
    let key = "additionalProperties";
    let is_forbidden = forbids_others(versions.after);
    if forbids_others(versions.before) != is_forbidden {
        let severity = comparison.direction.severity_of(is_forbidden);
        let summary = if is_forbidden {
            "additional properties no longer allowed"
        } else {
            "additional properties now allowed"
        };
        comparison.add_keyword(severity, versions, key, summary);
    }
    [key]
}
