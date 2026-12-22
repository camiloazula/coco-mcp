//! The table of a tool's parameters, a template's variables and the like.

use std::fmt::Write as _;

use serde_json::Value;

use super::markup::{cell, cell_code};
use crate::schema::Param;

/// Writes a table of `rows`, or `empty` when there is none.
///
/// Each row has a name, a type, whether it is required, and a description
/// that carries its choices, bounds and default.
pub(super) fn table(out: &mut String, rows: &[Param], empty: &str) {
    if rows.is_empty() {
        let _ = writeln!(out, "_{empty}_\n");
        return;
    }
    out.push_str("| Name | Type | Required | Description |\n| --- | --- | --- | --- |\n");
    for row in rows {
        let indent = "&nbsp;&nbsp;".repeat(row.depth);
        let _ = match &row.variant {
            Some(label) => {
                let aside = row
                    .description
                    .as_deref()
                    .map(|text| format!(" {}", cell(text)));
                let aside = aside.unwrap_or_default();
                writeln!(
                    out,
                    "| {indent}_one of_ {}{aside} | | | |",
                    cell_code(label)
                )
            }
            None => writeln!(
                out,
                "| {indent}{} | {} | {} | {} |",
                cell_code(&row.path),
                cell_code(&row.ty),
                if row.required { "yes" } else { "" },
                notes(row).join("<br>")
            ),
        };
    }
    out.push('\n');
}

/// Returns what a row's last cell says: description, choices, bounds, default.
fn notes(row: &Param) -> Vec<String> {
    let mut notes = Vec::new();
    let described = row.description.as_deref();
    notes.extend(described.filter(|text| !text.trim().is_empty()).map(cell));
    let choices: Vec<String> = row
        .choices
        .iter()
        .map(|choice| cell_code(&choice.to_string()))
        .collect();
    match choices.as_slice() {
        [] => {}
        [only] => notes.push(format!("Always {only}")),
        many => notes.push(format!("One of {}", many.join(", "))),
    }
    for (label, value) in &row.limits {
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        notes.push(format!("{label} {}", cell_code(&text)));
    }
    if let Some(default) = row.default.as_ref().filter(|_| !defaults_to_null(row)) {
        notes.push(format!("Default {}", cell_code(&default.to_string())));
    }
    notes
}

/// Whether the default is the `null` that the type already names.
fn defaults_to_null(row: &Param) -> bool {
    let is_null = row.default.as_ref().is_some_and(Value::is_null);
    let mut type_words = row
        .ty
        .split(|character: char| !character.is_ascii_alphanumeric());
    is_null && type_words.any(|word| word == "null")
}
