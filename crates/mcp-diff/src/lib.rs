//! Snapshot diffing with `Breaking` / `Compatible` / `Cosmetic` classification.
//!
//! Direction matters for schemas:
//!
//! - An *input* schema describes what the client must send. Tightening it (a
//!   new required field, a removed enum value, a raised minimum) breaks
//!   existing callers, while loosening it is compatible.
//! - An *output* schema describes what the client receives, so the rules flip.
//!   Loosening it (a field that may now be absent, a new enum value) breaks
//!   consumers, while tightening it is compatible.
//!
//! `$ref`s into `$defs` and `definitions` are resolved before comparing, so a
//! change inside a shared definition is reported at every use.
//!
//! Hand-written: JSON Schema diff crates on crates.io either lack the
//! breaking/compatible semantics or are unmaintained. Validation stays with
//! `jsonschema`; this module only classifies differences.
//!
//! UI-free: must never depend on `gpui` or `gpui-kit`.

#![forbid(unsafe_code)]

mod change;
mod lists;
mod schema;
mod snapshot_diff;

use mcp_core::{Snapshot, list_method};

use crate::lists::{diff_prompts, diff_resources, diff_server, diff_templates, diff_tools};

pub use change::{Change, ItemKind, Severity};
pub use schema::Direction;
pub use snapshot_diff::{Outcome, SnapshotDiff};

/// Compares `before` (the earlier snapshot, `None` on first contact) with `after`.
pub fn diff(before: Option<&Snapshot>, after: &Snapshot) -> SnapshotDiff {
    let Some(before) = before else {
        return SnapshotDiff {
            outcome: Outcome::First,
            breaking: 0,
            compatible: 0,
            cosmetic: 0,
            skipped: Vec::new(),
        };
    };
    // A list that could not be read on either side is not compared: its
    // items are unknown, not removed. Worked out before the digests are
    // compared, because the digest leaves the failures out.
    let skipped: Vec<String> = list_method::ALL
        .into_iter()
        .filter(|method| before.list_failed(method) || after.list_failed(method))
        .map(str::to_owned)
        .collect();
    if before.digest() == after.digest() {
        return SnapshotDiff::from_changes(Vec::new(), skipped);
    }
    let mut changes = Vec::new();
    diff_server(before, after, &mut changes);
    let compared = |method: &str| !skipped.iter().any(|skipped| skipped == method);
    if compared(list_method::TOOLS) {
        diff_tools(before, after, &mut changes);
    }
    if compared(list_method::RESOURCES) {
        diff_resources(before, after, &mut changes);
    }
    if compared(list_method::RESOURCE_TEMPLATES) {
        diff_templates(before, after, &mut changes);
    }
    if compared(list_method::PROMPTS) {
        diff_prompts(before, after, &mut changes);
    }
    SnapshotDiff::from_changes(changes, skipped)
}

#[cfg(test)]
mod tests;
