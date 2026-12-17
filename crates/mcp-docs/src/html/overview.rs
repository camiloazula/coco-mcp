//! The overview under the title: how many of each kind the page holds, each
//! a link to its part, and the capabilities the server declared, as one
//! compact row.

use super::*;

pub(super) fn overview(out: &mut String, snapshot: &Snapshot, sections: &Sections, parts: &[Part]) {
    out.push_str(
        "<section class=\"overview\" id=\"overview\" aria-labelledby=\"overview-title\">\
         <h2 class=\"label\" id=\"overview-title\">Overview</h2>\n<ul class=\"counts\">",
    );
    let mut any = false;
    for part in parts {
        let failed = snapshot
            .list_failures
            .iter()
            .any(|f| f.method == part.method);
        if part.entries.is_empty() && !failed {
            continue;
        }
        any = true;
        let n = part.entries.len();
        let noun = match (part.kind, n) {
            (ItemKind::Template, 1) => "template".to_owned(),
            (ItemKind::Template, _) => "templates".to_owned(),
            (kind, 1) => kind.noun().to_owned(),
            (kind, _) => format!("{}s", kind.noun()),
        };
        let note = if failed {
            " <span class=\"warn\">(list failed)</span>"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<li><a href=\"#{}\">{}<b>{n}</b> {noun}</a>{note}</li>",
            part.id,
            icons::kind(part.kind)
        );
    }
    if !any {
        out.push_str("<li class=\"none\">Nothing to document.</li>");
    }
    out.push_str("</ul>\n");
    if sections.capabilities {
        out.push_str(&capabilities(snapshot));
    }
    out.push_str("</section>\n");
}

/// What the server declared it can do, as a row of short chips.
fn capabilities(snapshot: &Snapshot) -> String {
    let mut chips = String::new();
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
                            "listChanged" => "list changes".to_owned(),
                            "subscribe" => "subscriptions".to_owned(),
                            other => other.to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let title = flags
                .iter()
                .map(|f| match f.as_str() {
                    "list changes" => "tells clients when the list changes",
                    "subscriptions" => "clients can subscribe to updates",
                    other => other,
                })
                .collect::<Vec<_>>()
                .join("; ");
            let _ = write!(chips, "<li title=\"{}\">{}", escape(&title), escape(name));
            if !flags.is_empty() {
                let _ = write!(
                    chips,
                    " <span class=\"flags\">{}</span>",
                    escape(&flags.join(", "))
                );
            }
            chips.push_str("</li>");
        }
    }
    if chips.is_empty() {
        chips.push_str("<li class=\"none\">None declared</li>");
    }
    format!(
        "<div class=\"caps\" id=\"capabilities\"><span class=\"caps-label\">Capabilities</span>\
         <ul>{chips}</ul></div>\n"
    )
}
