//! The same documentation as the page, as one GitHub-flavoured Markdown file:
//! for a repository, a wiki or anywhere a page of HTML is not welcome.

use std::fmt::Write as _;

use mcp_core::Snapshot;
use mcp_exchange::{fill_template, template_variables};
use serde_json::{Value, json};

use crate::caps::{capabilities, hints, size_label};
use crate::schema::{Param, example_value, params};
use crate::{SPEC_FILE, Sections, readiness};

/// The whole file. `spec` links `spec.json`, written beside it.
pub(crate) fn document(snapshot: &Snapshot, sections: Sections, spec: bool) -> String {
    let mut out = String::new();
    let name = snapshot.server_name().unwrap_or("MCP server");
    let _ = write!(out, "# {}", inline(name));
    if let Some(v) = snapshot.server_version() {
        let _ = write!(out, " {}", code(v));
    }
    out.push_str("\n\n");
    let info = &snapshot.server_info;
    if let Some(title) = info
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && *t != name)
    {
        let _ = writeln!(out, "_{}_\n", inline(title));
    }
    let mut meta = vec![
        format!("Protocol {}", code(&snapshot.protocol_version)),
        format!("snapshot taken {}", crate::html::taken(snapshot)),
    ];
    if let Some(site) = info
        .get("websiteUrl")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
    {
        meta.push(format!("<{site}>"));
    }
    if spec {
        meta.push(format!("[{SPEC_FILE}]({SPEC_FILE})"));
    }
    let _ = writeln!(out, "{}\n", meta.join(" · "));
    if let Some(description) = info.get("description").and_then(Value::as_str) {
        let _ = writeln!(out, "{}\n", prose(description));
    }
    let _ = writeln!(out, "**{}**\n", readiness(snapshot, sections).summary());
    if sections.capabilities {
        let caps = capabilities(snapshot);
        if caps.is_empty() {
            out.push_str("Capabilities: none declared.\n\n");
        } else {
            let shown: Vec<String> = caps
                .iter()
                .map(|c| {
                    if c.flags.is_empty() {
                        c.name.clone()
                    } else {
                        format!("{} ({})", c.name, c.flags.join(", "))
                    }
                })
                .collect();
            let _ = writeln!(out, "Capabilities: {}.\n", shown.join(" · "));
        }
    }
    if sections.instructions
        && let Some(instructions) = snapshot.instructions.as_deref()
        && !instructions.trim().is_empty()
    {
        let _ = writeln!(out, "## Instructions\n\n{}\n", prose(instructions));
    }
    if sections.tools && !snapshot.tools.is_empty() {
        out.push_str("## Tools\n\n");
        for tool in &snapshot.tools {
            item_head(&mut out, &tool.name, tool.display_name());
            let words: Vec<String> = tool
                .annotations
                .as_ref()
                .map(hints)
                .unwrap_or_default()
                .into_iter()
                .map(|(_, _, word)| format!("`{word}`"))
                .collect();
            if !words.is_empty() {
                let _ = writeln!(out, "{}\n", words.join(" "));
            }
            description(&mut out, tool.description.as_deref());
            out.push_str("**Parameters**\n\n");
            table(&mut out, &params(&tool.input_schema), "No parameters.");
            if let Some(output) = &tool.output_schema {
                out.push_str("**Returns** `structuredContent`\n\n");
                table(&mut out, &params(output), "No declared fields.");
            }
            example(
                &mut out,
                "tools/call",
                &json!({"name": tool.name, "arguments": example_value(&tool.input_schema)}),
            );
        }
    }
    if sections.resources && !snapshot.resources.is_empty() {
        out.push_str("## Resources\n\n");
        for resource in &snapshot.resources {
            item_head(&mut out, &resource.name, resource.display_name());
            let mut facts = vec![code(&resource.uri)];
            if let Some(mime) = &resource.mime_type {
                facts.push(code(mime));
            }
            if let Some(size) = resource.size {
                facts.push(size_label(size));
            }
            let _ = writeln!(out, "{}\n", facts.join(" · "));
            description(&mut out, resource.description.as_deref());
            example(&mut out, "resources/read", &json!({"uri": resource.uri}));
        }
    }
    if sections.templates && !snapshot.resource_templates.is_empty() {
        out.push_str("## Resource templates\n\n");
        for template in &snapshot.resource_templates {
            item_head(&mut out, &template.name, template.display_name());
            let mut facts = vec![code(&template.uri_template)];
            if let Some(mime) = &template.mime_type {
                facts.push(code(mime));
            }
            let _ = writeln!(out, "{}\n", facts.join(" · "));
            description(&mut out, template.description.as_deref());
            let rows: Vec<Param> = template_variables(&template.uri_template)
                .iter()
                .map(|v| Param {
                    path: v.name.clone(),
                    name: v.name.clone(),
                    ty: if v.explode {
                        "string | array"
                    } else {
                        "string"
                    }
                    .into(),
                    description: Some(v.role.into()),
                    ..Param::default()
                })
                .collect();
            out.push_str("**Variables**\n\n");
            table(&mut out, &rows, "No variables.");
            let uri = fill_template(&template.uri_template, |name| Some(name.to_owned()));
            example(&mut out, "resources/read", &json!({"uri": uri}));
        }
    }
    if sections.prompts && !snapshot.prompts.is_empty() {
        out.push_str("## Prompts\n\n");
        for prompt in &snapshot.prompts {
            item_head(&mut out, &prompt.name, prompt.display_name());
            description(&mut out, prompt.description.as_deref());
            let rows: Vec<Param> = prompt
                .arguments
                .iter()
                .map(|a| Param {
                    path: a.name.clone(),
                    name: a.name.clone(),
                    ty: "string".into(),
                    required: a.required.unwrap_or(false),
                    description: a.description.clone(),
                    ..Param::default()
                })
                .collect();
            out.push_str("**Arguments**\n\n");
            table(&mut out, &rows, "No arguments.");
            let arguments: serde_json::Map<String, Value> = prompt
                .arguments
                .iter()
                .map(|a| (a.name.clone(), Value::String(a.name.clone())))
                .collect();
            example(
                &mut out,
                "prompts/get",
                &json!({"name": prompt.name, "arguments": arguments}),
            );
        }
    }
    out.push_str("---\n\nGenerated by Coco MCP.\n");
    out
}

fn item_head(out: &mut String, ident: &str, display: &str) {
    let _ = writeln!(out, "### {}\n", code(ident));
    if display != ident {
        let _ = writeln!(out, "_{}_\n", inline(display));
    }
}

fn description(out: &mut String, text: Option<&str>) {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => {
            let _ = writeln!(out, "{}\n", prose(text));
        }
        None => out.push_str("_No description._\n\n"),
    }
}

/// A parameter table: name, type, whether it is required, and a description
/// that carries its choices, bounds and default.
fn table(out: &mut String, rows: &[Param], empty: &str) {
    if rows.is_empty() {
        let _ = writeln!(out, "_{empty}_\n");
        return;
    }
    out.push_str("| Name | Type | Required | Description |\n| --- | --- | --- | --- |\n");
    for row in rows {
        let indent = "&nbsp;&nbsp;".repeat(row.depth);
        if let Some(label) = &row.variant {
            let aside = row
                .description
                .as_deref()
                .map(|d| format!(" {}", cell(d)))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "| {indent}_one of_ {}{aside} | | | |",
                cell_code(label)
            );
            continue;
        }
        let mut notes = Vec::new();
        if let Some(d) = row.description.as_deref().filter(|d| !d.trim().is_empty()) {
            notes.push(cell(d));
        }
        match row.choices.as_slice() {
            [] => {}
            [only] => notes.push(format!("Always {}", cell_code(&only.to_string()))),
            many => notes.push(format!(
                "One of {}",
                many.iter()
                    .map(|c| cell_code(&c.to_string()))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
        for (label, value) in &row.limits {
            let value = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            notes.push(format!("{label} {}", cell_code(&value)));
        }
        let null_default = row.default.as_ref().is_some_and(Value::is_null)
            && row
                .ty
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|t| t == "null");
        if let Some(default) = row.default.as_ref().filter(|_| !null_default) {
            notes.push(format!("Default {}", cell_code(&default.to_string())));
        }
        let _ = writeln!(
            out,
            "| {indent}{} | {} | {} | {} |",
            cell_code(&row.path),
            cell_code(&row.ty),
            if row.required { "yes" } else { "" },
            notes.join("<br>")
        );
    }
    out.push('\n');
}

fn example(out: &mut String, method: &str, params: &Value) {
    let request = mcp_exchange::json_rpc(method, params);
    let body = serde_json::to_string_pretty(&request).unwrap_or_default();
    let _ = writeln!(
        out,
        "<details><summary>Example request</summary>\n\n```json\n{body}\n```\n\n</details>\n"
    );
}

/// Inline code that survives backticks in the text.
fn code(text: &str) -> String {
    let text = text.replace('\n', " ");
    let fence = if text.contains('`') { "``" } else { "`" };
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// Inline code inside a table cell, where GitHub ends the cell at any
/// unescaped pipe, code or not.
fn cell_code(text: &str) -> String {
    code(text).replace('|', "\\|")
}

/// Plain text on one line, with Markdown's own characters taken literally.
fn inline(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// A server's own Markdown inside a table cell: one line, pipes escaped.
fn cell(text: &str) -> String {
    text.trim()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

/// A server's own Markdown as a block. Its headings drop below the file's
/// own, so a description cannot add a section; raw HTML is shown as text.
fn prose(text: &str) -> String {
    let mut fenced = false;
    let mut out = Vec::new();
    for line in text.trim().lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            out.push(line.to_owned());
        } else if fenced {
            out.push(line.to_owned());
        } else if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|c| *c == '#').count();
            let rest = &trimmed[level..];
            out.push(format!("{}{rest}", "#".repeat((level + 3).min(6))));
        } else {
            out.push(line.replace('<', "&lt;"));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_spans_survive_backticks() {
        assert_eq!(code("a"), "`a`");
        assert_eq!(code("a`b"), "``a`b``");
        assert_eq!(code("`a"), "`` `a ``");
        assert_eq!(cell_code("a | b"), "`a \\| b`");
    }

    #[test]
    fn server_text_cannot_add_sections_or_markup() {
        assert_eq!(prose("# Top\ntext <b>"), "#### Top\ntext &lt;b>");
        assert_eq!(prose("```\n# kept\n```"), "```\n# kept\n```");
        assert_eq!(inline("a_b|c"), "a\\_b\\|c");
        assert_eq!(cell("one\n\ntwo | three"), "one two \\| three");
    }
}
