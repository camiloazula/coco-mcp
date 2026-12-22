//! The four lists of the file: tools, resources, templates and prompts.

use std::fmt::Write as _;

use mcp_core::{Prompt, Resource, ResourceTemplate, Tool};
use mcp_exchange::{fill_template, template_variables};
use serde_json::{Map, Value, json};

use super::field_table::table;
use super::markup::{code, inline, prose};
use crate::capabilities::{hints, size_label};
use crate::schema::{Param, example_value, params};

/// Writes one tool: its hints, its parameters, its result, and a call.
pub(super) fn tool(out: &mut String, tool: &Tool) {
    item_head(out, &tool.name, tool.display_name());
    let hints = tool.annotations.as_ref().map(hints).unwrap_or_default();
    let words: Vec<String> = hints
        .into_iter()
        .map(|(_, _, word)| format!("`{word}`"))
        .collect();
    if !words.is_empty() {
        let _ = writeln!(out, "{}\n", words.join(" "));
    }
    description(out, tool.description.as_deref());
    out.push_str("**Parameters**\n\n");
    table(out, &params(&tool.input_schema), "No parameters.");
    if let Some(output) = &tool.output_schema {
        out.push_str("**Returns** `structuredContent`\n\n");
        table(out, &params(output), "No declared fields.");
    }
    let arguments = example_value(&tool.input_schema);
    let call = json!({"name": tool.name, "arguments": arguments});
    example(out, "tools/call", &call);
}

/// Writes one resource: its URI, type and size, and a read.
pub(super) fn resource(out: &mut String, resource: &Resource) {
    item_head(out, &resource.name, resource.display_name());
    let mut facts = vec![code(&resource.uri)];
    facts.extend(resource.mime_type.as_deref().map(code));
    facts.extend(resource.size.map(size_label));
    let _ = writeln!(out, "{}\n", facts.join(" · "));
    description(out, resource.description.as_deref());
    example(out, "resources/read", &json!({"uri": resource.uri}));
}

/// Writes one resource template: its variables, and a read of one URI.
pub(super) fn template(out: &mut String, template: &ResourceTemplate) {
    item_head(out, &template.name, template.display_name());
    let mut facts = vec![code(&template.uri_template)];
    facts.extend(template.mime_type.as_deref().map(code));
    let _ = writeln!(out, "{}\n", facts.join(" · "));
    description(out, template.description.as_deref());
    let rows: Vec<Param> = template_variables(&template.uri_template)
        .into_iter()
        .map(|variable| Param {
            path: variable.name.clone(),
            name: variable.name,
            ty: if variable.explode {
                "string | array"
            } else {
                "string"
            }
            .into(),
            description: Some(variable.role.into()),
            ..Param::default()
        })
        .collect();
    out.push_str("**Variables**\n\n");
    table(out, &rows, "No variables.");
    let uri = fill_template(&template.uri_template, |name| Some(name.to_owned()));
    example(out, "resources/read", &json!({"uri": uri}));
}

/// Writes one prompt: its arguments, and a request for it.
pub(super) fn prompt(out: &mut String, prompt: &Prompt) {
    item_head(out, &prompt.name, prompt.display_name());
    description(out, prompt.description.as_deref());
    let rows: Vec<Param> = prompt
        .arguments
        .iter()
        .map(|argument| Param {
            path: argument.name.clone(),
            name: argument.name.clone(),
            ty: "string".into(),
            required: argument.required.unwrap_or(false),
            description: argument.description.clone(),
            ..Param::default()
        })
        .collect();
    out.push_str("**Arguments**\n\n");
    table(out, &rows, "No arguments.");
    let arguments: Map<String, Value> = prompt
        .arguments
        .iter()
        .map(|argument| (argument.name.clone(), Value::String(argument.name.clone())))
        .collect();
    let request = json!({"name": prompt.name, "arguments": arguments});
    example(out, "prompts/get", &request);
}

/// Writes an item's heading, and the name it is shown by where it has one.
fn item_head(out: &mut String, name: &str, display_name: &str) {
    let _ = writeln!(out, "### {}\n", code(name));
    if display_name != name {
        let _ = writeln!(out, "_{}_\n", inline(display_name));
    }
}

fn description(out: &mut String, text: Option<&str>) {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => {
            let _ = writeln!(out, "{}\n", prose(text));
        }
        None => out.push_str("_No description._\n\n"),
    }
}

/// Writes the JSON-RPC request for `method`, folded.
fn example(out: &mut String, method: &str, params: &Value) {
    let request = mcp_exchange::json_rpc(method, params);
    let body = serde_json::to_string_pretty(&request).unwrap_or_default();
    let _ = writeln!(
        out,
        "<details><summary>Example request</summary>\n\n```json\n{body}\n```\n\n</details>\n"
    );
}
