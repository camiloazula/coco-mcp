//! The schemas inside a schema: properties, items and alternatives.
//!
//! Each function returns the keywords it compared.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Comparison, Direction, Versions, forbids_others};
use crate::change::Severity;

/// Compares the properties of an object, and which of them are required.
pub(super) fn compare_properties(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 2] {
    let nothing = Map::new();
    let before = properties(versions.before).unwrap_or(&nothing);
    let after = properties(versions.after).unwrap_or(&nothing);
    let was_required = required(versions.before);
    let is_required = required(versions.after);
    for (name, old) in before {
        let path = format!("{}.properties.{name}", versions.path);
        match after.get(name) {
            None => {
                let severity = match comparison.direction {
                    Direction::Input if !forbids_others(versions.after) => Severity::Compatible,
                    _ => Severity::Breaking,
                };
                comparison.add(severity, &path, "property removed", (Some(old), None));
            }
            Some(new) => {
                let name = name.as_str();
                let change = match (was_required.contains(name), is_required.contains(name)) {
                    (false, true) => Some((true, "property is now required")),
                    (true, false) => Some((false, "property is now optional")),
                    _ => None,
                };
                if let Some((is_stricter, summary)) = change {
                    let severity = comparison.direction.severity_of(is_stricter);
                    comparison.add(severity, &path, summary, (None, None));
                }
                comparison.walk((old, new), &path, versions.depth + 1);
            }
        }
    }
    for (name, new) in after {
        if before.contains_key(name) {
            continue;
        }
        let (severity, summary) = match (is_required.contains(name.as_str()), comparison.direction)
        {
            (true, Direction::Input) => (Severity::Breaking, "required property added"),
            (true, Direction::Output) => (Severity::Compatible, "required property added"),
            (false, _) => (Severity::Compatible, "optional property added"),
        };
        let path = format!("{}.properties.{name}", versions.path);
        comparison.add(severity, &path, summary, (None, Some(new)));
    }
    ["properties", "required"]
}

fn properties(schema: &Map<String, Value>) -> Option<&Map<String, Value>> {
    schema.get("properties")?.as_object()
}

/// Returns the names of the properties a schema requires.
fn required(schema: &Map<String, Value>) -> BTreeSet<&str> {
    let names = schema.get("required").and_then(Value::as_array);
    names
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Compares the schema of an array's items.
pub(super) fn compare_items(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 1] {
    match versions.get("items") {
        (Some(before), Some(after)) => {
            let path = format!("{}.items", versions.path);
            comparison.walk((before, after), &path, versions.depth + 1);
        }
        (None, None) => {}
        _ => {
            let summary = "items schema changed";
            comparison.add_keyword(Severity::Breaking, versions, "items", summary);
        }
    }
    ["items"]
}

/// Compares the alternatives of a schema, by their order.
pub(super) fn compare_alternatives(
    comparison: &mut Comparison<'_>,
    versions: Versions<'_>,
) -> [&'static str; 3] {
    let keys = ["anyOf", "oneOf", "allOf"];
    for key in keys {
        let path = format!("{}.{key}", versions.path);
        let (before, after) = versions.get(key);
        let lists = (
            before.and_then(Value::as_array),
            after.and_then(Value::as_array),
        );
        match lists {
            (None, None) => {}
            (Some(before), Some(after)) if before.len() == after.len() => {
                for (i, pair) in before.iter().zip(after).enumerate() {
                    comparison.walk(pair, &format!("{path}[{i}]"), versions.depth + 1);
                }
            }
            (Some(before), Some(after)) => {
                // One more schema that must all hold is stricter; one more to
                // choose from is looser.
                let is_stricter = (after.len() > before.len()) == (key == "allOf");
                let severity = comparison.direction.severity_of(is_stricter);
                let summary = format!("{key} alternatives {} → {}", before.len(), after.len());
                comparison.add(severity, &path, summary, (None, None));
            }
            _ => {
                let summary = format!("{key} changed");
                comparison.add_keyword(Severity::Breaking, versions, key, summary);
            }
        }
    }
    keys
}
