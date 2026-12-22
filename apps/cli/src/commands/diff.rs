//! `diff`: two sources compared, as JSON or as text.

use std::fmt::Write as _;

use crate::args::SourceArgs;
use crate::context::Ctx;
use crate::failure::Failure;
use crate::{EXIT_BREAKING, EXIT_FAILURE, EXIT_OK, style};

/// Compares two sources, and prints every change with how severe it is.
pub(super) async fn diff(
    ctx: &Ctx,
    (before, after): (&SourceArgs, &SourceArgs),
    as_text: bool,
) -> Result<u8, Failure> {
    let older = ctx.load_snapshot(before, &[]).await?;
    let newer = ctx.load_snapshot(after, &[]).await?;
    super::warn_list_failures(&older, Some(&before.source));
    super::warn_list_failures(&newer, Some(&after.source));
    let diff = mcp_diff::diff(Some(&older), &newer);
    if as_text {
        anstream::print!("{}", diff_text(&diff));
    } else {
        ctx.print(&serde_json::to_value(&diff)?)?;
    }
    if diff.has_breaking() {
        return Ok(EXIT_BREAKING);
    }
    // A list that was not compared may hide a breaking change, so a gate on
    // the exit code must not pass it as unchanged.
    if let Some(note) = diff.not_compared() {
        style::error(note);
        return Ok(EXIT_FAILURE);
    }
    Ok(EXIT_OK)
}

/// Returns the diff as a human-readable listing.
fn diff_text(diff: &mcp_diff::SnapshotDiff) -> String {
    let severity_style = |severity: mcp_diff::Severity| match severity {
        mcp_diff::Severity::Breaking => style::ERROR,
        mcp_diff::Severity::Compatible => style::GOOD,
        mcp_diff::Severity::Cosmetic => style::MUTED,
    };
    let counts: Vec<String> = [
        (diff.breaking, "breaking", mcp_diff::Severity::Breaking),
        (
            diff.compatible,
            "compatible",
            mcp_diff::Severity::Compatible,
        ),
        (diff.cosmetic, "cosmetic", mcp_diff::Severity::Cosmetic),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, label, severity)| style::paint(severity_style(severity), format!("{n} {label}")))
    .collect();
    let mut out = if counts.is_empty() {
        format!("{}\n", diff.summary())
    } else {
        let note = diff.not_compared().map(|note| format!(" · {note}"));
        format!("{}{}\n", counts.join(" · "), note.unwrap_or_default())
    };
    for change in diff.changes() {
        let kind = match change.kind {
            mcp_diff::ItemKind::Server => "server",
            mcp_diff::ItemKind::Tool => "tool",
            mcp_diff::ItemKind::Resource => "resource",
            mcp_diff::ItemKind::ResourceTemplate => "template",
            mcp_diff::ItemKind::Prompt => "prompt",
        };
        let path = if change.path.is_empty() {
            String::new()
        } else {
            format!(" {}", change.path)
        };
        // `server` is both the kind and the name of the initialize row.
        let subject = if change.kind == mcp_diff::ItemKind::Server {
            kind.to_owned()
        } else {
            format!("{kind} {}", change.name)
        };
        let _ = writeln!(
            out,
            "{} {subject}{path}: {}",
            style::paint(
                severity_style(change.severity),
                format!("{:<11}", change.severity.label())
            ),
            change.summary
        );
    }
    out
}
