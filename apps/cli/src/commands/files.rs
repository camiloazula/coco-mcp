//! The commands that write a server down: `snapshot` and `docs`.

use std::path::Path;

use serde_json::Value;

use crate::args::SourceArgs;
use crate::context::Ctx;
use crate::failure::Failure;
use crate::style;

/// Prints a source's snapshot, or writes it to the file `out`.
pub(super) async fn snapshot(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    out: Option<&Path>,
) -> Result<(), Failure> {
    let snapshot = ctx.load_snapshot(source, trailing).await?;
    super::warn_list_failures(&snapshot, None);
    let mut value = serde_json::to_value(&snapshot)?;
    if let Some(members) = value.as_object_mut() {
        members.insert("digest".into(), Value::String(snapshot.digest()));
    }
    let Some(path) = out else {
        return ctx.print(&value);
    };
    let text = serde_json::to_string_pretty(&value)?;
    std::fs::write(path, text).map_err(|source| Failure::File {
        path: path.to_owned(),
        source,
    })?;
    style::status(
        "Wrote",
        format!(
            "snapshot of {} ({} tools, {} resources, {} prompts) to {}",
            snapshot.server_name().unwrap_or("server"),
            snapshot.tools.len(),
            snapshot.resources.len(),
            snapshot.prompts.len(),
            path.display()
        ),
    );
    Ok(())
}

/// Writes a source's docs into `folder`, in the formats named.
///
/// It says what the page holds and what a reader would miss.
pub(super) async fn docs(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    (folder, formats): (&Path, &[String]),
) -> Result<(), Failure> {
    let snapshot = ctx.load_snapshot(source, trailing).await?;
    super::warn_list_failures(&snapshot, None);
    let is_asked = |name: &str| formats.iter().any(|format| format == name);
    let options = mcp_docs::Options {
        formats: mcp_docs::Formats {
            html: is_asked("html"),
            markdown: is_asked("md"),
            spec: is_asked("json"),
        },
        ..mcp_docs::Options::default()
    };
    let files = mcp_docs::render(&snapshot, &options);
    if files.is_empty() {
        return Err(Failure::NoFormat);
    }
    mcp_docs::write(folder, &files).map_err(|source| Failure::File {
        path: folder.to_owned(),
        source,
    })?;
    let ready = mcp_docs::readiness(&snapshot, options.sections);
    let names: Vec<&str> = files.iter().map(|file| file.name).collect();
    style::status(
        "Wrote",
        format!(
            "{} for {} ({}) to {}",
            names.join(", "),
            snapshot.server_name().unwrap_or("server"),
            ready.summary(),
            folder.display()
        ),
    );
    for gap in &ready.gaps {
        if !matches!(gap, mcp_docs::Gap::ListFailed { .. }) {
            style::warn(gap.text());
        }
    }
    Ok(())
}
