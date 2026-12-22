//! JSON Schema comparison with direction-aware severity.

use std::collections::BTreeSet;
use std::ptr;

use serde_json::{Map, Value};

use crate::change::{Change, Item, Severity};
use children::{compare_alternatives, compare_items, compare_properties};
use keywords::{
    compare_additional_properties, compare_bounds, compare_enum, compare_metadata, compare_types,
    compare_values,
};

mod children;
mod keywords;

/// Whether the schema constrains what the client sends or what it receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Client → server (tool arguments).
    Input,
    /// Server → client (structured output).
    Output,
}

impl Direction {
    /// Returns the severity of making the schema stricter.
    fn tighten(self) -> Severity {
        match self {
            Self::Input => Severity::Breaking,
            Self::Output => Severity::Compatible,
        }
    }

    /// Returns the severity of making the schema looser.
    fn loosen(self) -> Severity {
        match self {
            Self::Input => Severity::Compatible,
            Self::Output => Severity::Breaking,
        }
    }

    /// Returns the severity of making the schema stricter, or looser.
    fn severity_of(self, is_stricter: bool) -> Severity {
        if is_stricter {
            self.tighten()
        } else {
            self.loosen()
        }
    }
}

/// How deep a schema is read, through its children and its `$ref`s.
const MAX_DEPTH: usize = 32;

/// Returns the classified changes between two schemas of `item`.
///
/// `path` is where the schemas are in the item, such as `inputSchema`.
pub(crate) fn compare(
    item: Item<'_>,
    direction: Direction,
    path: &str,
    (before, after): (&Value, &Value),
) -> Vec<Change> {
    let mut comparison = Comparison {
        roots: (before, after),
        direction,
        item,
        changes: Vec::new(),
        open: Vec::new(),
    };
    comparison.walk((before, after), path, 0);
    comparison.changes
}

/// A comparison under way: what is compared, and the changes found so far.
struct Comparison<'a> {
    /// The two whole schemas, which a `$ref` points into.
    roots: (&'a Value, &'a Value),
    direction: Direction,
    item: Item<'a>,
    changes: Vec<Change>,
    /// The schemas being compared, outermost first.
    ///
    /// A schema can hold itself. Met again inside itself, it is not compared
    /// again.
    open: Vec<(*const Value, *const Value)>,
}

/// The two versions of one object schema, and where it is.
#[derive(Clone, Copy)]
struct Versions<'a> {
    before: &'a Map<String, Value>,
    after: &'a Map<String, Value>,
    path: &'a str,
    depth: usize,
}

impl<'a> Versions<'a> {
    /// Returns what each version has under `key`.
    fn get(&self, key: &str) -> (Option<&'a Value>, Option<&'a Value>) {
        (self.before.get(key), self.after.get(key))
    }
}

impl Comparison<'_> {
    /// Adds a change at `path`, between two values.
    fn add(
        &mut self,
        severity: Severity,
        path: &str,
        summary: impl Into<String>,
        (before, after): (Option<&Value>, Option<&Value>),
    ) {
        let change = self.item.change(severity, path, summary);
        self.changes.push(change.between(before, after));
    }

    /// Adds a change of the keyword `key`, between the values it has.
    fn add_keyword(
        &mut self,
        severity: Severity,
        versions: Versions<'_>,
        key: &str,
        summary: impl Into<String>,
    ) {
        let path = format!("{}.{key}", versions.path);
        self.add(severity, &path, summary, versions.get(key));
    }

    /// Compares two schemas, each followed through its `$ref`s.
    fn walk(&mut self, (before, after): (&Value, &Value), path: &str, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let before = resolve(self.roots.0, before, depth);
        let after = resolve(self.roots.1, after, depth);
        let pair = (ptr::from_ref(before), ptr::from_ref(after));
        if before == after || self.open.contains(&pair) {
            return;
        }
        let (Some(before), Some(after)) = (before.as_object(), after.as_object()) else {
            let values = (Some(before), Some(after));
            self.add(Severity::Breaking, path, "schema changed", values);
            return;
        };
        let versions = Versions {
            before,
            after,
            path,
            depth,
        };
        self.open.push(pair);
        self.compare_versions(versions);
        self.open.pop();
    }

    /// Compares two object schemas, keyword by keyword.
    fn compare_versions(&mut self, versions: Versions<'_>) {
        let mut compared: BTreeSet<&str> = BTreeSet::new();
        compared.extend(compare_metadata(self, versions));
        compared.extend(compare_types(self, versions));
        compared.extend(compare_enum(self, versions));
        compared.extend(compare_bounds(self, versions));
        compared.extend(compare_values(self, versions));
        compared.extend(compare_additional_properties(self, versions));
        compared.extend(compare_properties(self, versions));
        compared.extend(compare_items(self, versions));
        compared.extend(compare_alternatives(self, versions));
        // $defs / definitions are reached through $ref; a definition that is
        // no longer referenced is not a change for callers.
        compared.extend(["$defs", "definitions", "$ref"]);

        // Anything else that differs is reported conservatively.
        let keys: BTreeSet<&String> = versions
            .before
            .keys()
            .chain(versions.after.keys())
            .collect();
        for key in keys {
            let (before, after) = versions.get(key);
            if !compared.contains(key.as_str()) && before != after {
                let summary = format!("{key} changed");
                self.add_keyword(Severity::Breaking, versions, key, summary);
            }
        }
    }
}

/// Returns the schema `schema` stands for in `root`, through its `$ref`s.
fn resolve<'v>(root: &'v Value, schema: &'v Value, depth: usize) -> &'v Value {
    let mut current = schema;
    for _ in depth..MAX_DEPTH {
        let Some(reference) = current.get("$ref").and_then(Value::as_str) else {
            return current;
        };
        let Some(target) = reference
            .strip_prefix('#')
            .and_then(|pointer| root.pointer(pointer))
        else {
            return current;
        };
        current = target;
    }
    current
}

/// Whether the schema refuses a property it does not name.
fn forbids_others(schema: &Map<String, Value>) -> bool {
    schema.get("additionalProperties") == Some(&Value::Bool(false))
}

#[cfg(test)]
mod tests;
