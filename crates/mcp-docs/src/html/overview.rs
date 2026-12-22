//! The overview under the title, as one compact row.
//!
//! It says how many of each kind the page holds, each a link to its part, and
//! the capabilities the server declared.

use std::fmt::Write as _;

use mcp_core::Snapshot;

use super::Part;
use crate::text::escape;
use crate::{ItemKind, Sections, icons};

pub(super) fn overview(out: &mut String, snapshot: &Snapshot, sections: Sections, parts: &[Part]) {
    out.push_str(
        "<section class=\"overview\" id=\"overview\" aria-labelledby=\"overview-title\">\
         <h2 class=\"label\" id=\"overview-title\">Overview</h2>\n<ul class=\"counts\">",
    );
    let mut any = false;
    for part in parts {
        let failed = snapshot
            .list_failures
            .iter()
            .any(|failure| failure.method == part.method);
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

/// Returns what the server declared it can do, as a row of short chips.
fn capabilities(snapshot: &Snapshot) -> String {
    let mut chips = String::new();
    for capability in crate::capabilities::capabilities(snapshot) {
        let title = capability
            .flags
            .iter()
            .map(|flag| crate::capabilities::flag_meaning(flag))
            .collect::<Vec<_>>()
            .join("; ");
        let _ = write!(
            chips,
            "<li title=\"{}\">{}",
            escape(&title),
            escape(&capability.name)
        );
        if !capability.flags.is_empty() {
            let _ = write!(
                chips,
                " <span class=\"flags\">{}</span>",
                escape(&capability.flags.join(", "))
            );
        }
        chips.push_str("</li>");
    }
    if chips.is_empty() {
        chips.push_str("<li class=\"none\">None declared</li>");
    }
    format!(
        "<div class=\"caps\" id=\"capabilities\"><span class=\"caps-label\">Capabilities</span>\
         <ul>{chips}</ul></div>\n"
    )
}
