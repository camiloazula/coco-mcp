//! The outcome of comparing two snapshots, counted and summed up.

use serde::{Deserialize, Serialize};

use crate::change::{Change, Severity};

/// Result of comparing two snapshots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// No earlier snapshot to compare with.
    First,
    /// Digests match.
    Unchanged,
    /// At least one difference.
    Changed {
        /// All differences, most severe first.
        changes: Vec<Change>,
    },
}

/// A classified diff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotDiff {
    /// What happened.
    #[serde(flatten)]
    pub outcome: Outcome,
    /// Number of breaking changes.
    pub breaking: usize,
    /// Number of compatible changes.
    pub compatible: usize,
    /// Number of cosmetic changes.
    pub cosmetic: usize,
    /// Lists left out of the comparison because they failed on either side, by
    /// method (`resources/list`).
    ///
    /// Their items are unknown, not unchanged. Absent from the JSON when every
    /// list was compared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

impl SnapshotDiff {
    /// Whether any change is breaking.
    pub fn has_breaking(&self) -> bool {
        self.breaking > 0
    }

    /// Returns the changes, if any.
    pub fn changes(&self) -> &[Change] {
        match &self.outcome {
            Outcome::Changed { changes } => changes,
            _ => &[],
        }
    }

    /// Returns a one-line summary such as `2 breaking · 1 compatible · 3
    /// cosmetic`.
    ///
    /// It ends in [`Self::not_compared`] when a list was skipped, so no summary
    /// reads as a clean pass while a list went unread.
    pub fn summary(&self) -> String {
        let head = match &self.outcome {
            Outcome::First => "first snapshot".into(),
            Outcome::Unchanged => "unchanged".into(),
            Outcome::Changed { .. } => {
                let mut parts = Vec::new();
                for (n, label) in [
                    (self.breaking, "breaking"),
                    (self.compatible, "compatible"),
                    (self.cosmetic, "cosmetic"),
                ] {
                    if n > 0 {
                        parts.push(format!("{n} {label}"));
                    }
                }
                parts.join(" · ")
            }
        };
        match self.not_compared() {
            Some(note) => format!("{head} · {note}"),
            None => head,
        }
    }

    /// Returns `resources/list not compared` when a list was skipped.
    pub fn not_compared(&self) -> Option<String> {
        (!self.skipped.is_empty()).then(|| format!("{} not compared", self.skipped.join(", ")))
    }

    pub(crate) fn from_changes(mut changes: Vec<Change>, skipped: Vec<String>) -> Self {
        changes.sort_by(|left, right| {
            right
                .severity
                .cmp(&left.severity)
                .then_with(|| left.name.cmp(&right.name))
        });
        let count = |severity: Severity| {
            changes
                .iter()
                .filter(|change| change.severity == severity)
                .count()
        };
        Self {
            breaking: count(Severity::Breaking),
            compatible: count(Severity::Compatible),
            cosmetic: count(Severity::Cosmetic),
            outcome: if changes.is_empty() {
                Outcome::Unchanged
            } else {
                Outcome::Changed { changes }
            },
            skipped,
        }
    }
}
