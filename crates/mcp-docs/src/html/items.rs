//! The articles: one per tool, resource, template and prompt.
//!
//! Each has its parameter table and an example request.

use std::fmt::Write as _;

use mcp_core::Snapshot;
use mcp_exchange::{fill_template, template_variables};
use serde_json::{Value, json};

use super::{Entry, permalink};
use crate::anchors::Anchors;
use crate::schema::{Param, example_value, params};
use crate::text::{escape, json as json_html, markdown};
use crate::{ItemKind, icons};

/// The deepest indent a parameter row is drawn with; deeper rows share it.
const MAX_INDENT: usize = 8;

pub(super) fn tools(snapshot: &Snapshot, anchors: &Anchors) -> Vec<Entry> {
    snapshot
        .tools
        .iter()
        .enumerate()
        .map(|(i, tool)| {
            let slug = anchors.slug(ItemKind::Tool, i).to_owned();
            let display = tool.display_name();
            let badges = tool.annotations.as_ref().map(hints).unwrap_or_default();
            let mut article = head(&slug, display, &tool.name, &badges);
            article.push_str(&description(tool.description.as_deref(), anchors));
            let rows = params(&tool.input_schema);
            article.push_str("<h4>Parameters</h4>");
            article.push_str(&param_table(&rows, "No parameters.", anchors));
            if let Some(output) = &tool.output_schema {
                article.push_str("<h4>Returns <span class=\"aside\">structuredContent</span></h4>");
                article.push_str(&param_table(
                    &params(output),
                    "No declared fields.",
                    anchors,
                ));
            }
            let request = mcp_exchange::json_rpc(
                "tools/call",
                &json!({"name": tool.name, "arguments": example_value(&tool.input_schema)}),
            );
            article.push_str(&example("Example request", &request));
            let paths: Vec<&str> = rows.iter().map(|param| param.path.as_str()).collect();
            Entry {
                search: search(&[
                    &tool.name,
                    display,
                    tool.description.as_deref().unwrap_or(""),
                    &paths.join(" "),
                ]),
                tip: (display != tool.name).then(|| display.to_owned()),
                label: tool.name.clone(),
                name: tool.name.clone(),
                slug,
                article,
            }
        })
        .collect()
}

pub(super) fn resources(snapshot: &Snapshot, anchors: &Anchors) -> Vec<Entry> {
    snapshot
        .resources
        .iter()
        .enumerate()
        .map(|(i, resource)| {
            let slug = anchors.slug(ItemKind::Resource, i).to_owned();
            let display = resource.display_name();
            let mut article = head(&slug, display, &resource.name, "");
            let _ = write!(
                article,
                "<p class=\"uri\"><code>{}</code></p>",
                escape(&resource.uri)
            );
            let mut facts = Vec::new();
            if let Some(mime) = &resource.mime_type {
                facts.push(format!("<code>{}</code>", escape(mime)));
            }
            if let Some(size) = resource.size {
                facts.push(escape(&crate::capabilities::size_label(size)));
            }
            if !facts.is_empty() {
                let _ = write!(article, "<p class=\"facts\">{}</p>", facts.join(" · "));
            }
            article.push_str(&description(resource.description.as_deref(), anchors));
            let request = mcp_exchange::json_rpc("resources/read", &json!({"uri": resource.uri}));
            article.push_str(&example("Example request", &request));
            Entry {
                search: search(&[
                    &resource.name,
                    display,
                    &resource.uri,
                    resource.description.as_deref().unwrap_or(""),
                ]),
                tip: Some(resource.uri.clone()),
                label: resource.name.clone(),
                name: resource.uri.clone(),
                slug,
                article,
            }
        })
        .collect()
}

pub(super) fn templates(snapshot: &Snapshot, anchors: &Anchors) -> Vec<Entry> {
    snapshot
        .resource_templates
        .iter()
        .enumerate()
        .map(|(i, template)| {
            let slug = anchors.slug(ItemKind::Template, i).to_owned();
            let display = template.display_name();
            let mut article = head(&slug, display, &template.name, "");
            let _ = write!(
                article,
                "<p class=\"uri\"><code>{}</code></p>",
                escape(&template.uri_template)
            );
            if let Some(mime) = &template.mime_type {
                let _ = write!(
                    article,
                    "<p class=\"facts\"><code>{}</code></p>",
                    escape(mime)
                );
            }
            article.push_str(&description(template.description.as_deref(), anchors));
            let vars = template_variables(&template.uri_template);
            let rows: Vec<Param> = vars
                .iter()
                .map(|variable| Param {
                    path: variable.name.clone(),
                    name: variable.name.clone(),
                    ty: if variable.explode {
                        "string | array".into()
                    } else {
                        "string".into()
                    },
                    description: Some(variable.role.into()),
                    ..Param::default()
                })
                .collect();
            article.push_str("<h4>Variables</h4>");
            article.push_str(&param_table(&rows, "No variables.", anchors));
            let uri = fill_template(&template.uri_template, |name| Some(name.to_owned()));
            let request = mcp_exchange::json_rpc("resources/read", &json!({"uri": uri}));
            article.push_str(&example("Example request", &request));
            let names: Vec<&str> = vars.iter().map(|variable| variable.name.as_str()).collect();
            Entry {
                search: search(&[
                    &template.name,
                    display,
                    &template.uri_template,
                    template.description.as_deref().unwrap_or(""),
                    &names.join(" "),
                ]),
                tip: Some(template.uri_template.clone()),
                label: template.name.clone(),
                name: template.name.clone(),
                slug,
                article,
            }
        })
        .collect()
}

pub(super) fn prompts(snapshot: &Snapshot, anchors: &Anchors) -> Vec<Entry> {
    snapshot
        .prompts
        .iter()
        .enumerate()
        .map(|(i, prompt)| {
            let slug = anchors.slug(ItemKind::Prompt, i).to_owned();
            let display = prompt.display_name();
            let mut article = head(&slug, display, &prompt.name, "");
            article.push_str(&description(prompt.description.as_deref(), anchors));
            article.push_str("<h4>Arguments</h4>");
            let rows: Vec<Param> = prompt
                .arguments
                .iter()
                .map(|argument| Param {
                    path: argument.name.clone(),
                    name: argument.name.clone(),
                    ty: "string".into(),
                    required: argument.required == Some(true),
                    description: argument
                        .description
                        .clone()
                        .or_else(|| argument.title.clone()),
                    ..Param::default()
                })
                .collect();
            article.push_str(&param_table(&rows, "No arguments.", anchors));
            let arguments: serde_json::Map<String, Value> = prompt
                .arguments
                .iter()
                .filter(|argument| argument.required == Some(true))
                .map(|argument| (argument.name.clone(), Value::String("string".into())))
                .collect();
            let request = mcp_exchange::json_rpc(
                "prompts/get",
                &json!({"name": prompt.name, "arguments": arguments}),
            );
            article.push_str(&example("Example request", &request));
            let names: Vec<&str> = prompt
                .arguments
                .iter()
                .map(|argument| argument.name.as_str())
                .collect();
            Entry {
                search: search(&[
                    &prompt.name,
                    display,
                    prompt.description.as_deref().unwrap_or(""),
                    &names.join(" "),
                ]),
                tip: (display != prompt.name).then(|| display.to_owned()),
                label: prompt.name.clone(),
                name: prompt.name.clone(),
                slug,
                article,
            }
        })
        .collect()
}

/// Returns the text the filter matches: names, titles, descriptions and parameter
/// paths.
fn search(parts: &[&str]) -> String {
    parts.join(" ").to_lowercase()
}

/// Returns a tool's annotation hints, one rule for all four.
///
/// Each hint the server declared gets a badge saying what it declared. A hint
/// left out gets none, whatever the protocol's default for it.
/// `destructiveHint` means nothing for a read-only tool, so it is not shown
/// there.
fn hints(annotations: &Value) -> String {
    let mut out = String::new();
    for (key, value, text) in crate::capabilities::hints(annotations) {
        let class = match (key, value) {
            ("readOnlyHint", true) => "good",
            ("destructiveHint", true) => "bad",
            _ => "",
        };
        let _ = write!(
            out,
            "<span class=\"badge {class}\" title=\"The server declares {key}: {value}\">{text}</span>"
        );
    }
    if out.is_empty() {
        out
    } else {
        format!("<span class=\"hints\">{out}</span>")
    }
}

/// Returns the heading of an article.
///
/// It holds the display name, the identifier when that differs, the badges and
/// the permalink.
fn head(slug: &str, display: &str, ident: &str, badges: &str) -> String {
    let mut out = String::from("<div class=\"item-head\">");
    let _ = write!(out, "<h3>{}</h3>", escape(display));
    out.push_str(&permalink(slug, display));
    if display != ident {
        let _ = write!(out, "<code class=\"ident\">{}</code>", escape(ident));
    }
    out.push_str(badges);
    out.push_str("</div>");
    out
}

fn description(text: Option<&str>, anchors: &Anchors) -> String {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => format!("<div class=\"md\">{}</div>", markdown(text, anchors)),
        None => "<p class=\"none\">No description.</p>".into(),
    }
}

fn param_table(rows: &[Param], empty: &str, anchors: &Anchors) -> String {
    if rows.is_empty() {
        return format!("<p class=\"none\">{empty}</p>");
    }
    let mut out = String::from(
        "<div class=\"table\"><table class=\"params\"><thead><tr><th scope=\"col\">Name</th>\
         <th scope=\"col\">Description</th></tr></thead><tbody>",
    );
    for row in rows {
        let depth = row.depth.min(MAX_INDENT);
        if let Some(label) = &row.variant {
            let _ = write!(
                out,
                "<tr class=\"variant\"><td colspan=\"2\" class=\"d{depth}\">\
                 <span class=\"one-of\">One of</span> <code>{}</code>",
                escape(label)
            );
            if let Some(description) = &row.description {
                let _ = write!(out, " <span class=\"aside\">{}</span>", escape(description));
            }
            out.push_str("</td></tr>");
            continue;
        }
        let parent = row.path.strip_suffix(&row.name).unwrap_or("");
        let _ = write!(
            out,
            "<tr><td class=\"name d{depth}\" title=\"{}\"><code class=\"ident\">",
            escape(&row.path)
        );
        if !parent.is_empty() {
            let _ = write!(out, "<span class=\"parent\">{}</span>", escape(parent));
        }
        let _ = write!(
            out,
            "{}</code><span class=\"tags\"><span class=\"tag type\">{}</span>",
            escape(&row.name),
            escape(&row.ty)
        );
        if row.required {
            out.push_str("<span class=\"tag req\">required</span>");
        }
        out.push_str("</span></td><td class=\"desc\">");
        if let Some(description) = &row.description {
            out.push_str(&markdown(description, anchors));
        }
        let facts = facts(row);
        if !facts.is_empty() {
            let _ = write!(out, "<p class=\"tags facts\">{}</p>", facts.concat());
        }
        out.push_str("</td></tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

/// Returns the badges under a parameter's description.
///
/// They are its choices, bounds and default, each a label and its value.
fn facts(row: &Param) -> Vec<String> {
    let tag = |label: &str, values: &[String]| {
        let values: Vec<String> = values
            .iter()
            .map(|value| format!("<code>{}</code>", escape(value)))
            .collect();
        format!(
            "<span class=\"tag fact\"><span class=\"k\">{label}</span>{}</span>",
            values.concat()
        )
    };
    let mut out = Vec::new();
    match row.choices.as_slice() {
        [] => {}
        [only] => out.push(tag("Always", &[only.to_string()])),
        many => out.push(tag(
            "One of",
            &many.iter().map(Value::to_string).collect::<Vec<_>>(),
        )),
    }
    for (label, value) in &row.limits {
        let value = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        out.push(tag(label, &[value]));
    }
    // A null default says nothing a type that admits null has not.
    let null_default = row.default.as_ref().is_some_and(Value::is_null)
        && row
            .ty
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|name| name == "null");
    if let Some(default) = row.default.as_ref().filter(|_| !null_default) {
        out.push(tag("Default", &[default.to_string()]));
    }
    out
}

fn example(label: &str, value: &Value) -> String {
    format!(
        "<details class=\"example\"><summary>{}{}</summary><div class=\"code\">\
         <button type=\"button\" class=\"copy\" aria-label=\"Copy the request\">{}<span>Copy</span></button>\
         <pre><code>{}</code></pre></div></details>",
        icons::chevron(),
        escape(label),
        icons::copy(),
        json_html(value)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_a_person_would() {
        assert_eq!(crate::capabilities::size_label(12), "12 B");
        assert_eq!(crate::capabilities::size_label(2048), "2.0 KB");
        assert_eq!(crate::capabilities::size_label(3 * 1024 * 1024), "3.0 MB");
    }

    #[test]
    fn hints_show_what_the_server_declared() {
        let badges =
            hints(&json!({"readOnlyHint": true, "destructiveHint": true, "openWorldHint": false}));
        assert!(badges.contains(">read-only<"));
        assert!(!badges.contains("destructive"), "{badges}");
        assert!(badges.contains(">closed world<"));
        assert!(!badges.contains("idempotent"));
        assert_eq!(hints(&json!({"title": "x"})), "");
    }

    #[test]
    fn a_null_default_is_left_to_the_type() {
        let row = |ty: &str| Param {
            path: "n".into(),
            name: "n".into(),
            ty: ty.into(),
            default: Some(Value::Null),
            ..Param::default()
        };
        let anchors = Anchors::default();
        assert!(!param_table(&[row("integer | null")], "", &anchors).contains("Default"));
        assert!(!param_table(&[row("integer | null (uint32)")], "", &anchors).contains("Default"));
        assert!(
            param_table(&[row("integer")], "", &anchors)
                .contains("Default</span><code>null</code>")
        );
    }
}
