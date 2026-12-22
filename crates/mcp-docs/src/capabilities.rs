//! The capabilities a server declared, named for a reader.
//!
//! The page and the Markdown use the same words.

use mcp_core::Snapshot;
use serde_json::Value;

/// One declared capability and the flags it turned on.
pub(crate) struct Capability {
    pub name: String,
    pub flags: Vec<String>,
}

pub(crate) fn capabilities(snapshot: &Snapshot) -> Vec<Capability> {
    let Some(capabilities) = snapshot.capabilities.as_object() else {
        return Vec::new();
    };
    capabilities
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| Capability {
            name: match key.as_str() {
                "tools" => "Tools",
                "resources" => "Resources",
                "prompts" => "Prompts",
                "logging" => "Logging",
                "completions" => "Argument completions",
                "experimental" => "Experimental",
                other => other,
            }
            .to_owned(),
            flags: value
                .as_object()
                .map(|object| {
                    object
                        .iter()
                        .filter(|(_, value)| !matches!(value, Value::Bool(false) | Value::Null))
                        .map(|(flag, _)| match flag.as_str() {
                            "listChanged" => "list changes".to_owned(),
                            "subscribe" => "subscriptions".to_owned(),
                            other => other.to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

/// Returns what a flag means, for a tooltip.
pub(crate) fn flag_meaning(flag: &str) -> &str {
    match flag {
        "list changes" => "tells clients when the list changes",
        "subscriptions" => "clients can subscribe to updates",
        other => other,
    }
}

/// Returns the annotation hints a tool declared, as words: (key, declared
/// value, word).
///
/// Only hints the server states are listed, whatever the protocol's default;
/// `destructiveHint` means nothing for a read-only tool.
pub(crate) fn hints(annotations: &Value) -> Vec<(&'static str, bool, &'static str)> {
    let hint = |key: &str| annotations.get(key).and_then(Value::as_bool);
    let read_only = hint("readOnlyHint");
    [
        ("readOnlyHint", read_only, "read-only", "writes"),
        (
            "destructiveHint",
            hint("destructiveHint").filter(|_| read_only != Some(true)),
            "destructive",
            "not destructive",
        ),
        (
            "idempotentHint",
            hint("idempotentHint"),
            "idempotent",
            "not idempotent",
        ),
        (
            "openWorldHint",
            hint("openWorldHint"),
            "open world",
            "closed world",
        ),
    ]
    .into_iter()
    .filter_map(|(key, value, yes, no)| {
        value.map(|value| (key, value, if value { yes } else { no }))
    })
    .collect()
}

/// Returns a resource size for a reader.
pub(crate) fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{:.1} MB", size / KB / KB)
    }
}
