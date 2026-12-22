//! A point-in-time capture of everything a server advertises.
//!
//! All schema-bearing fields are `serde_json::Value` so unknown spec fields
//! survive a round trip through the store and the CLI. Wire names are
//! camelCase, matching the MCP JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

/// A tool advertised by `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    /// Unique name.
    pub name: String,
    /// Display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON Schema for the arguments.
    pub input_schema: Value,
    /// JSON Schema for `structuredContent`, if declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Behaviour hints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Value>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A concrete resource advertised by `resources/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    /// URI to read.
    pub uri: String,
    /// Programmatic name.
    pub name: String,
    /// Display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// MIME type, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A resource template advertised by `resources/templates/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceTemplate {
    /// RFC 6570 URI template.
    pub uri_template: String,
    /// Programmatic name.
    pub name: String,
    /// Display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// MIME type, if uniform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One argument of a prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptArgument {
    /// Argument name.
    pub name: String,
    /// Display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the argument must be supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

/// A prompt advertised by `prompts/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    /// Unique name.
    pub name: String,
    /// Display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<PromptArgument>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// Display names, in the order the spec gives for each kind: the `title`,
// then (tools only) the older `annotations.title`, then the `name`.

impl Tool {
    /// Returns the name to show a person.
    pub fn display_name(&self) -> &str {
        self.title
            .as_deref()
            .or_else(|| {
                self.annotations
                    .as_ref()
                    .and_then(|annotations| annotations.get("title"))
                    .and_then(Value::as_str)
            })
            .unwrap_or(&self.name)
    }
}

impl Resource {
    /// Returns the name to show a person.
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

impl ResourceTemplate {
    /// Returns the name to show a person.
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

impl Prompt {
    /// Returns the name to show a person.
    pub fn display_name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

/// The list requests a snapshot is taken with, by JSON-RPC method name.
///
/// The session records a failure under one of these and every reader matches
/// against the same constant, so a misspelt name cannot compile.
pub mod list_method {
    /// Tools.
    pub const TOOLS: &str = "tools/list";
    /// Concrete resources.
    pub const RESOURCES: &str = "resources/list";
    /// Resource templates.
    pub const RESOURCE_TEMPLATES: &str = "resources/templates/list";
    /// Prompts.
    pub const PROMPTS: &str = "prompts/list";
    /// All four, in the order a snapshot lists them.
    pub const ALL: [&str; 4] = [TOOLS, RESOURCES, RESOURCE_TEMPLATES, PROMPTS];
}

/// A list the server advertised but could not deliver when the snapshot was
/// taken.
///
/// Its field in [`Snapshot`] is left empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListFailure {
    /// The list request, one of [`list_method`].
    ///
    /// A string rather than an enum so a snapshot file naming a method this
    /// version does not know still parses.
    pub method: String,
    /// What went wrong, as the error's text.
    pub error: String,
}

/// Everything a server advertised at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Negotiated protocol version.
    pub protocol_version: String,
    /// `serverInfo` from `initialize` (name, version, ...).
    pub server_info: Value,
    /// `capabilities` from `initialize`.
    pub capabilities: Value,
    /// `instructions` from `initialize`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// Tools, in server order.
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// Resources, in server order.
    #[serde(default)]
    pub resources: Vec<Resource>,
    /// Resource templates, in server order.
    #[serde(default)]
    pub resource_templates: Vec<ResourceTemplate>,
    /// Prompts, in server order.
    #[serde(default)]
    pub prompts: Vec<Prompt>,
    /// Lists that failed, whose fields above are empty for that reason.
    ///
    /// Absent from the JSON of a complete snapshot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list_failures: Vec<ListFailure>,
    /// When the snapshot was taken.
    #[serde(with = "time::serde::rfc3339")]
    pub taken_at: OffsetDateTime,
}

impl Snapshot {
    /// Returns the server name from `serverInfo`, if present.
    pub fn server_name(&self) -> Option<&str> {
        self.server_info.get("name").and_then(Value::as_str)
    }

    /// Returns the server version from `serverInfo`, if present.
    pub fn server_version(&self) -> Option<&str> {
        self.server_info.get("version").and_then(Value::as_str)
    }

    /// Whether the server declared a capability (`tools`, `resources`, `prompts`, ...).
    pub fn has_capability(&self, name: &str) -> bool {
        self.capabilities
            .get(name)
            .is_some_and(|value| !value.is_null())
    }

    /// Whether `method` (`tools/list`, `resources/list`, ...) failed.
    ///
    /// Its list is then empty for want of an answer rather than by the server's
    /// word.
    pub fn list_failed(&self, method: &str) -> bool {
        self.list_failures
            .iter()
            .any(|failure| failure.method == method)
    }

    /// Returns the digest-relevant content: what the server advertises.
    ///
    /// `taken_at` and the lists that failed are left out.
    pub fn content(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(obj) = value.as_object_mut() {
            obj.remove("takenAt");
            obj.remove("listFailures");
        }
        value
    }

    /// Returns the SHA-256 hex digest of [`Self::content`].
    ///
    /// Object keys are sorted first, so the digest is stable.
    pub fn digest(&self) -> String {
        let canonical = canonicalize(self.content());
        let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
        hex::encode(Sha256::digest(bytes))
    }

    /// Finds a tool by name.
    pub fn tool(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|tool| tool.name == name)
    }

    /// Finds a prompt by name.
    pub fn prompt(&self, name: &str) -> Option<&Prompt> {
        self.prompts.iter().find(|prompt| prompt.name == name)
    }

    /// Finds a resource by URI.
    pub fn resource(&self, uri: &str) -> Option<&Resource> {
        self.resources.iter().find(|resource| resource.uri == uri)
    }
}

/// Sorts object keys at every depth, so serialization is order-independent.
///
/// Hand-written (about ten lines) rather than pulling in a canonical-JSON
/// crate: we only need key ordering, not full RFC 8785 number formatting.
pub fn canonicalize(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, canonicalize(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonicalize).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests;
