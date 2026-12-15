//! The page: a sidebar of everything the server offers with a filter, and
//! one article per tool, resource, template and prompt, each at a stable
//! anchor (`#tool/search_files`) so a link to one can be shared.

use std::fmt::Write as _;

use mcp_core::{Prompt, Resource, ResourceTemplate, Snapshot, Tool, list_method};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;

use crate::Sections;
use crate::schema::{Param, example_value, params};
use crate::text::{escape, json as json_html, markdown};

/// The page's styles, in Coco's colours.
const CSS: &str = include_str!("page.css");
/// The page's one script: the filter, the theme switch and the copy buttons.
/// Plain JavaScript with no library, and the page works without it.
const JS: &str = include_str!("page.js");
/// Nothing but what is inlined: no request leaves the page.
const CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; \
                   script-src 'unsafe-inline'; img-src data:";

/// A section of the page: its anchor, its heading and its entries.
struct Part {
    id: &'static str,
    title: &'static str,
    method: Option<&'static str>,
    entries: Vec<Entry>,
}

/// One item: where it is, what the sidebar shows, and its article.
struct Entry {
    anchor: String,
    label: String,
    search: String,
    article: String,
}

/// The whole document.
pub fn page(snapshot: &Snapshot, sections: &Sections) -> String {
    let name = snapshot.server_name().unwrap_or("MCP server");
    let title = snapshot
        .server_info
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && *t != name);
    let version = snapshot.server_version();
    let parts = parts(snapshot, sections);

    let mut out = String::with_capacity(64 * 1024);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(
        out,
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">"
    );
    let _ = writeln!(
        out,
        "<meta name=\"generator\" content=\"Coco MCP {}\">",
        env!("CARGO_PKG_VERSION")
    );
    let heading = match version {
        Some(v) => format!("{name} {v}"),
        None => name.to_owned(),
    };
    let _ = writeln!(out, "<title>{} · MCP docs</title>", escape(&heading));
    let _ = writeln!(out, "<style>\n{CSS}</style>\n</head>\n<body>");

    // Sidebar.
    out.push_str("<aside class=\"side\">\n<div class=\"brand\">");
    if let Some(icon) = icon(snapshot) {
        let _ = write!(
            out,
            "<img class=\"icon\" src=\"{}\" alt=\"\">",
            escape(icon)
        );
    }
    let _ = write!(
        out,
        "<a href=\"#top\" class=\"brand-name\">{}</a>",
        escape(name)
    );
    if let Some(v) = version {
        let _ = write!(out, "<span class=\"brand-version\">{}</span>", escape(v));
    }
    out.push_str("</div>\n");
    out.push_str(
        "<input id=\"filter\" type=\"search\" placeholder=\"Filter  /\" \
         aria-label=\"Filter the tools, resources and prompts\" autocomplete=\"off\">\n<nav>\n",
    );
    for part in parts.iter().filter(|p| !p.entries.is_empty()) {
        let _ = write!(
            out,
            "<div class=\"nav-group\" data-part=\"{}\"><a class=\"nav-title\" href=\"#{}\">{}<span class=\"count\">{}</span></a><ul>",
            part.id,
            part.id,
            part.title,
            part.entries.len()
        );
        for entry in &part.entries {
            let _ = write!(
                out,
                "<li data-search=\"{}\"><a href=\"#{}\">{}</a></li>",
                escape(&entry.search),
                escape(&entry.anchor),
                escape(&entry.label)
            );
        }
        out.push_str("</ul></div>\n");
    }
    if sections.capabilities {
        out.push_str(
            "<div class=\"nav-group unfiltered\"><a class=\"nav-title\" href=\"#capabilities\">Capabilities</a></div>\n",
        );
    }
    out.push_str("</nav>\n<div class=\"side-foot\">");
    out.push_str(
        "<button id=\"theme\" type=\"button\" aria-label=\"Switch between light and dark\">\
         <span class=\"when-dark\">Light</span><span class=\"when-light\">Dark</span></button>",
    );
    out.push_str("</div>\n</aside>\n");

    // Main column.
    out.push_str("<main id=\"top\">\n<header class=\"head\">\n");
    let _ = write!(out, "<h1>{}", escape(name));
    if let Some(v) = version {
        let _ = write!(out, " <span class=\"version\">{}</span>", escape(v));
    }
    out.push_str("</h1>\n");
    if let Some(title) = title {
        let _ = writeln!(out, "<p class=\"subtitle\">{}</p>", escape(title));
    }
    let _ = writeln!(
        out,
        "<p class=\"meta\">Protocol <code>{}</code> · Snapshot taken <time datetime=\"{}\">{}</time></p>",
        escape(&snapshot.protocol_version),
        snapshot.taken_at.format(&Rfc3339).unwrap_or_default(),
        escape(&taken(snapshot))
    );
    if let Some(description) = snapshot
        .server_info
        .get("description")
        .and_then(Value::as_str)
    {
        let _ = writeln!(
            out,
            "<div class=\"md lead\">{}</div>",
            markdown(description)
        );
    }
    if sections.instructions
        && let Some(instructions) = snapshot.instructions.as_deref()
        && !instructions.trim().is_empty()
    {
        let _ = writeln!(
            out,
            "<section class=\"instructions\"><h2 class=\"label\">Instructions</h2><div class=\"md\">{}</div></section>",
            markdown(instructions)
        );
    }
    out.push_str("</header>\n");

    for part in &parts {
        let failure = part
            .method
            .and_then(|method| snapshot.list_failures.iter().find(|f| f.method == method));
        if part.entries.is_empty() && failure.is_none() {
            continue;
        }
        let _ = write!(
            out,
            "<section class=\"part\" id=\"{}\" data-part=\"{}\">\n<h2>{}</h2>\n",
            part.id, part.id, part.title
        );
        if let Some(failure) = failure {
            let _ = writeln!(
                out,
                "<p class=\"warn\"><code>{}</code> failed when this snapshot was taken: {}</p>",
                escape(&failure.method),
                escape(&failure.error)
            );
        }
        for entry in &part.entries {
            let _ = writeln!(
                out,
                "<article class=\"item\" id=\"{}\" data-search=\"{}\">{}</article>",
                escape(&entry.anchor),
                escape(&entry.search),
                entry.article
            );
        }
        out.push_str("</section>\n");
    }
    if sections.capabilities {
        out.push_str(&capabilities(snapshot));
    }
    let _ = writeln!(
        out,
        "<p class=\"none hidden\" id=\"no-match\">Nothing matches the filter.</p>\n\
         <footer class=\"foot\">Generated by <a href=\"https://github.com/camiloazula/coco-mcp\">Coco MCP</a> {} from a snapshot taken {}.</footer>\n</main>",
        env!("CARGO_PKG_VERSION"),
        escape(&taken(snapshot))
    );
    let _ = write!(out, "<script>\n{JS}</script>\n</body>\n</html>\n");
    out
}

fn parts(snapshot: &Snapshot, sections: &Sections) -> Vec<Part> {
    let mut parts = Vec::new();
    if sections.tools {
        parts.push(Part {
            id: "tools",
            title: "Tools",
            method: Some(list_method::TOOLS),
            entries: snapshot.tools.iter().map(tool).collect(),
        });
    }
    if sections.resources {
        parts.push(Part {
            id: "resources",
            title: "Resources",
            method: Some(list_method::RESOURCES),
            entries: snapshot.resources.iter().map(resource).collect(),
        });
    }
    if sections.templates {
        parts.push(Part {
            id: "templates",
            title: "Resource templates",
            method: Some(list_method::RESOURCE_TEMPLATES),
            entries: snapshot.resource_templates.iter().map(template).collect(),
        });
    }
    if sections.prompts {
        parts.push(Part {
            id: "prompts",
            title: "Prompts",
            method: Some(list_method::PROMPTS),
            entries: snapshot.prompts.iter().map(prompt).collect(),
        });
    }
    parts
}

/// The server's icon, when it is inlined: an icon on the web would be a
/// request the page does not make.
fn icon(snapshot: &Snapshot) -> Option<&str> {
    snapshot
        .server_info
        .get("icons")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|icon| icon.get("src").and_then(Value::as_str))
        .find(|src| src.starts_with("data:image/"))
}

fn taken(snapshot: &Snapshot) -> String {
    let format = format_description!("[year]-[month]-[day] [hour]:[minute] UTC");
    snapshot
        .taken_at
        .to_offset(time::UtcOffset::UTC)
        .format(&format)
        .unwrap_or_default()
}

/// The text the filter matches: the name, the title and the description.
fn search(parts: &[&str]) -> String {
    parts.join(" ").to_lowercase()
}

/// The heading of an article: its display name, and its identifier when that
/// differs.
fn head(display: &str, ident: &str, badges: &str) -> String {
    let mut out = String::from("<div class=\"item-head\">");
    let _ = write!(out, "<h3>{}</h3>", escape(display));
    if display != ident {
        let _ = write!(out, "<code class=\"ident\">{}</code>", escape(ident));
    }
    out.push_str(badges);
    out.push_str("</div>");
    out
}

fn description(text: Option<&str>) -> String {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => format!("<div class=\"md\">{}</div>", markdown(text)),
        None => "<p class=\"none\">No description.</p>".into(),
    }
}

fn tool(tool: &Tool) -> Entry {
    let display = tool.display_name();
    let mut badges = String::new();
    if let Some(annotations) = &tool.annotations {
        let hint = |key: &str| annotations.get(key).and_then(Value::as_bool);
        if hint("readOnlyHint") == Some(true) {
            badges.push_str("<span class=\"badge good\">read-only</span>");
        }
        if hint("destructiveHint") == Some(true) && hint("readOnlyHint") != Some(true) {
            badges.push_str("<span class=\"badge bad\">destructive</span>");
        }
        if hint("idempotentHint") == Some(true) {
            badges.push_str("<span class=\"badge\">idempotent</span>");
        }
        if hint("openWorldHint") == Some(true) {
            badges.push_str("<span class=\"badge\">open world</span>");
        }
    }
    let mut article = head(display, &tool.name, &badges);
    article.push_str(&description(tool.description.as_deref()));
    article.push_str("<h4>Parameters</h4>");
    article.push_str(&param_table(&params(&tool.input_schema), "No parameters."));
    if let Some(output) = &tool.output_schema {
        article.push_str("<h4>Returns <span class=\"aside\">structuredContent</span></h4>");
        article.push_str(&param_table(&params(output), "No declared fields."));
    }
    let request = mcp_exchange::json_rpc(
        "tools/call",
        &json!({"name": tool.name, "arguments": example_value(&tool.input_schema)}),
    );
    article.push_str(&example("Example request", &request));
    Entry {
        anchor: format!("tool/{}", tool.name),
        label: display.to_owned(),
        search: search(&[
            &tool.name,
            display,
            tool.description.as_deref().unwrap_or(""),
        ]),
        article,
    }
}

fn resource(resource: &Resource) -> Entry {
    let display = resource.display_name();
    let mut article = head(display, &resource.name, "");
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
        facts.push(escape(&size_label(size)));
    }
    if !facts.is_empty() {
        let _ = write!(article, "<p class=\"facts\">{}</p>", facts.join(" · "));
    }
    article.push_str(&description(resource.description.as_deref()));
    let request = mcp_exchange::json_rpc("resources/read", &json!({"uri": resource.uri}));
    article.push_str(&example("Example request", &request));
    Entry {
        anchor: format!("resource/{}", resource.uri),
        label: display.to_owned(),
        search: search(&[
            &resource.name,
            display,
            &resource.uri,
            resource.description.as_deref().unwrap_or(""),
        ]),
        article,
    }
}

fn template(template: &ResourceTemplate) -> Entry {
    let display = template.display_name();
    let mut article = head(display, &template.name, "");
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
    article.push_str(&description(template.description.as_deref()));
    Entry {
        anchor: format!("template/{}", template.name),
        label: display.to_owned(),
        search: search(&[
            &template.name,
            display,
            &template.uri_template,
            template.description.as_deref().unwrap_or(""),
        ]),
        article,
    }
}

fn prompt(prompt: &Prompt) -> Entry {
    let display = prompt.display_name();
    let mut article = head(display, &prompt.name, "");
    article.push_str(&description(prompt.description.as_deref()));
    article.push_str("<h4>Arguments</h4>");
    let rows: Vec<Param> = prompt
        .arguments
        .iter()
        .map(|a| Param {
            path: a.name.clone(),
            name: a.name.clone(),
            depth: 0,
            ty: "string".into(),
            required: a.required == Some(true),
            description: a.description.clone().or_else(|| a.title.clone()),
            default: None,
            choices: Vec::new(),
        })
        .collect();
    article.push_str(&param_table(&rows, "No arguments."));
    let arguments: serde_json::Map<String, Value> = prompt
        .arguments
        .iter()
        .filter(|a| a.required == Some(true))
        .map(|a| (a.name.clone(), Value::String("string".into())))
        .collect();
    let request = mcp_exchange::json_rpc(
        "prompts/get",
        &json!({"name": prompt.name, "arguments": arguments}),
    );
    article.push_str(&example("Example request", &request));
    Entry {
        anchor: format!("prompt/{}", prompt.name),
        label: display.to_owned(),
        search: search(&[
            &prompt.name,
            display,
            prompt.description.as_deref().unwrap_or(""),
        ]),
        article,
    }
}

fn param_table(rows: &[Param], empty: &str) -> String {
    if rows.is_empty() {
        return format!("<p class=\"none\">{empty}</p>");
    }
    let mut out = String::from(
        "<div class=\"table\"><table class=\"params\"><thead><tr><th>Name</th><th>Type</th><th>Description</th></tr></thead><tbody>",
    );
    for row in rows {
        let parent = row.path.strip_suffix(&row.name).unwrap_or("");
        let _ = write!(
            out,
            "<tr><td class=\"name\" style=\"padding-left:{}px\" title=\"{}\"><code>",
            12 + row.depth * 16,
            escape(&row.path)
        );
        if !parent.is_empty() {
            let _ = write!(out, "<span class=\"parent\">{}</span>", escape(parent));
        }
        let _ = write!(out, "{}</code>", escape(&row.name));
        if row.required {
            out.push_str("<span class=\"req\" title=\"required\">required</span>");
        }
        let _ = write!(
            out,
            "</td><td class=\"type\"><code>{}</code></td><td>",
            escape(&row.ty)
        );
        if let Some(description) = &row.description {
            out.push_str(&markdown(description));
        }
        if !row.choices.is_empty() {
            out.push_str("<p class=\"choices\">One of ");
            let shown: Vec<String> = row
                .choices
                .iter()
                .map(|c| format!("<code>{}</code>", escape(&c.to_string())))
                .collect();
            out.push_str(&shown.join(" "));
            out.push_str("</p>");
        }
        if let Some(default) = &row.default {
            let _ = write!(
                out,
                "<p class=\"default\">Default <code>{}</code></p>",
                escape(&default.to_string())
            );
        }
        out.push_str("</td></tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

fn example(label: &str, value: &Value) -> String {
    format!(
        "<details class=\"example\"><summary>{}</summary><div class=\"code\">\
         <button type=\"button\" class=\"copy\">Copy</button><pre><code>{}</code></pre></div></details>",
        escape(label),
        json_html(value)
    )
}

fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.1} MB", b / KB / KB)
    }
}

/// What the server declared it can do, in words.
fn capabilities(snapshot: &Snapshot) -> String {
    let mut rows = String::new();
    if let Some(caps) = snapshot.capabilities.as_object() {
        for (key, value) in caps {
            if value.is_null() {
                continue;
            }
            let name = match key.as_str() {
                "tools" => "Tools",
                "resources" => "Resources",
                "prompts" => "Prompts",
                "logging" => "Logging",
                "completions" => "Argument completions",
                "experimental" => "Experimental",
                other => other,
            };
            let flags: Vec<String> = value
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(_, v)| !matches!(v, Value::Bool(false) | Value::Null))
                        .map(|(flag, _)| match flag.as_str() {
                            "listChanged" => "tells clients when the list changes".to_owned(),
                            "subscribe" => "subscriptions to updates".to_owned(),
                            other => other.to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let _ = write!(
                rows,
                "<tr><th>{}</th><td>{}</td></tr>",
                escape(name),
                if flags.is_empty() {
                    "Supported".to_owned()
                } else {
                    escape(&flags.join(", "))
                }
            );
        }
    }
    if rows.is_empty() {
        rows.push_str("<tr><td>The server declared none.</td></tr>");
    }
    format!(
        "<section class=\"part unfiltered\" id=\"capabilities\"><h2>Capabilities</h2>\
         <div class=\"table\"><table class=\"caps\"><tbody>{rows}</tbody></table></div></section>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_a_person_would() {
        assert_eq!(size_label(12), "12 B");
        assert_eq!(size_label(2048), "2.0 KB");
        assert_eq!(size_label(3 * 1024 * 1024), "3.0 MB");
    }
}
