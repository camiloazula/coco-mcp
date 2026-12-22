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
    /// Returns the lowercase label.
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

/// The item a change is found in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Item<'a> {
    pub(crate) kind: ItemKind,
    /// Its name, or its URI for a resource and a template.
    pub(crate) name: &'a str,
}

impl Item<'_> {
    /// Returns a change of the item at `path`, summed up as `summary`.
    pub(crate) fn change(
        self,
        severity: Severity,
        path: &str,
        summary: impl Into<String>,
    ) -> Change {
        Change {
            severity,
            kind: self.kind,
            name: self.name.to_owned(),
            path: path.to_owned(),
            summary: summary.into(),
            before: None,
            after: None,
        }
    }
}

impl Change {
    /// Returns the change with the values it is between.
    pub(crate) fn between(mut self, before: Option<&Value>, after: Option<&Value>) -> Self {
        self.before = before.cloned();
        self.after = after.cloned();
        self
    }

    /// Returns the change with the texts it is between.
    pub(crate) fn between_texts(mut self, before: Option<&str>, after: Option<&str>) -> Self {
        self.before = before.map(Value::from);
        self.after = after.map(Value::from);
        self
    }
}
