//! One change between two snapshots, and how much it matters.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a change affects existing clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Only text or metadata changed.
    Cosmetic,
    /// Existing clients keep working.
    Compatible,
    /// Existing clients may break.
    Breaking,
}

impl Severity {
    /// Lowercase label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Breaking => "breaking",
            Self::Compatible => "compatible",
            Self::Cosmetic => "cosmetic",
        }
    }
}

/// What kind of item a change belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// `initialize` result (protocol version, capabilities, server info).
    Server,
    /// A tool.
    Tool,
    /// A concrete resource.
    Resource,
    /// A resource template.
    ResourceTemplate,
    /// A prompt.
    Prompt,
}

/// One difference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Impact.
    pub severity: Severity,
    /// Item kind.
    pub kind: ItemKind,
    /// Tool/prompt name, resource URI, or `server`.
    pub name: String,
    /// Where inside the item (`inputSchema.properties.city`), empty for the item itself.
    pub path: String,
    /// Human-readable description.
    pub summary: String,
    /// Old value, when meaningful.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    /// New value, when meaningful.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Value>,
}

pub(crate) fn change(
    severity: Severity,
    kind: ItemKind,
    name: &str,
    path: &str,
    summary: impl Into<String>,
    before: Option<Value>,
    after: Option<Value>,
) -> Change {
    Change {
        severity,
        kind,
        name: name.to_owned(),
        path: path.to_owned(),
        summary: summary.into(),
        before,
        after,
    }
}
