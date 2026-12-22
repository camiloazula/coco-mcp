//! What a request brings back.

use std::time::Duration;

use serde_json::Value;

/// What a `completion/complete` request completes an argument of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionTarget {
    /// An argument of the prompt with this name.
    Prompt(String),
    /// A variable of the resource template with this URI template.
    ResourceTemplate(String),
}

/// Suggestions from `completion/complete`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Completion {
    /// Suggested values, in the server's order.
    pub values: Vec<String>,
    /// How many values there are in all, if the server said.
    pub total: Option<u32>,
    /// Whether the server has more values than it sent.
    pub has_more: bool,
}

/// Result of `tools/call`.
#[derive(Debug, Clone, PartialEq)]
pub struct CallOutcome {
    /// Raw `CallToolResult` JSON.
    pub raw: Value,
    /// `content` blocks.
    pub content: Vec<Value>,
    /// `isError` flag (absent means `false`).
    pub is_error: bool,
    /// Round-trip time.
    pub elapsed: Duration,
}

/// Result of `resources/read`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceOutcome {
    /// Raw `ReadResourceResult` JSON.
    pub raw: Value,
    /// `contents` entries (text or blob).
    pub contents: Vec<Value>,
    /// Round-trip time.
    pub elapsed: Duration,
}

/// Result of `prompts/get`.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptOutcome {
    /// Raw `GetPromptResult` JSON.
    pub raw: Value,
    /// Round-trip time.
    pub elapsed: Duration,
}
