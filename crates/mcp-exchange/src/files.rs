//! File formats: what an export writes and an import reads.
//!
//! One JSON document per artefact, JSON Lines for the two streams, and Markdown
//! for a diff that is going into a pull request.

use std::fmt::Write as _;

use mcp_core::Snapshot;
use mcp_diff::{ItemKind, SnapshotDiff};
use mcp_store::CallRecord;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// One wire message, as a log export writes it.
#[derive(Debug, Clone, Copy)]
pub struct LogLine<'a> {
    /// When it was observed.
    pub at: OffsetDateTime,
    /// `out`, `in` or `note`.
    pub direction: &'a str,
    /// JSON-RPC method, or the label of a note.
    pub method: &'a str,
    /// Params, result or error body.
    pub payload: &'a Value,
}

#[derive(Serialize)]
struct LogRecord<'a> {
    at: String,
    direction: &'a str,
    method: &'a str,
    payload: &'a Value,
}

/// Returns a snapshot as indented JSON.
///
/// This is the artefact `mcp-diff` compares, so an exported snapshot can serve
/// as a baseline in a repository.
pub fn snapshot_json(snapshot: &Snapshot) -> String {
    line(serde_json::to_value(snapshot).unwrap_or(Value::Null))
}

/// Returns the log as JSON Lines, oldest first.
///
/// One message per line, so the file greps and streams; the wall-clock time is
/// RFC 3339 rather than the drawer's `HH:MM:SS.mmm`, which is only good for
/// reading on screen.
pub fn log_jsonl(lines: &[LogLine<'_>]) -> String {
    jsonl(lines.iter().map(|line| LogRecord {
        at: line.at.format(&Rfc3339).unwrap_or_default(),
        direction: line.direction,
        method: line.method,
        payload: line.payload,
    }))
}

/// Writes recorded calls as JSON Lines, oldest first.
pub fn history_jsonl(records: &[CallRecord]) -> String {
    jsonl(records.iter().rev())
}

/// Returns a diff as a Markdown table, for a changelog or a pull request.
pub fn diff_markdown(server: &str, diff: &SnapshotDiff) -> String {
    let mut out = format!(
        "# {server}: changes since the last snapshot\n\n{}\n",
        diff.summary()
    );
    let changes = diff.changes();
    if changes.is_empty() {
        return out;
    }
    out.push_str("\n| Impact | Item | Path | Change |\n| --- | --- | --- | --- |\n");
    for change in changes {
        let kind = match change.kind {
            ItemKind::Server => "server",
            ItemKind::Tool => "tool",
            ItemKind::Resource => "resource",
            ItemKind::ResourceTemplate => "template",
            ItemKind::Prompt => "prompt",
        };
        let item = if change.kind == ItemKind::Server {
            "server".to_owned()
        } else {
            format!("{kind} `{}`", change.name)
        };
        let path = if change.path.is_empty() {
            String::new()
        } else {
            format!("`{}`", change.path)
        };
        let _ = writeln!(
            out,
            "| {} | {item} | {path} | {} |",
            change.severity.label(),
            cell(&change.summary)
        );
    }
    out
}

/// Returns a suggested file name: `weather-log.jsonl`.
pub fn file_name(server: &str, what: &str, extension: &str) -> String {
    let stem = slug(server);
    if stem.is_empty() {
        format!("{what}.{extension}")
    } else {
        format!("{stem}-{what}.{extension}")
    }
}

/// Escapes `text` for a Markdown table cell.
///
/// A pipe would end the cell early, and a newline the row.
fn cell(text: &str) -> String {
    text.replace('|', r"\|").replace('\n', " ")
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

fn jsonl<T: Serialize>(items: impl Iterator<Item = T>) -> String {
    let mut out = String::new();
    for item in items {
        if let Ok(text) = serde_json::to_string(&item) {
            out.push_str(&text);
            out.push('\n');
        }
    }
    out
}

fn line(value: Value) -> String {
    let mut out = crate::pretty(&value);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests;
