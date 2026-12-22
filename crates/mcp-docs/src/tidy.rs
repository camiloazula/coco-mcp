//! The HTML the `markdown` crate makes from a server's text, fitted to the
//! page.
//!
//! Hand-written: no crate rewrites HTML without a parser and its dependencies.
//! The input is the crate's own well-formed output, where text is escaped and
//! `<` only ever opens a tag.
//!
//! - A rustdoc shortcut link, ``[`MAX_PROSE_KB`]``, which Markdown leaves as
//!   brackets around code, becomes the code alone, or a link when the name is
//!   an item on the page.
//! - A link whose target was refused (`javascript:`, `data:`), or that points
//!   within the page at nothing there, is plain text. One written as
//!   `#tool/name` lands on that item.
//! - An image would be a request the page does not make: it becomes a link to
//!   the image, named by its alt text.
//! - A link to the web opens in a new tab and sends no referrer.
//! - Headings step down to `h4`-`h6`, under the page's own `h1`-`h3`.

use std::fmt::Write as _;

use crate::anchors::Anchors;

/// Returns `html` from the `markdown` crate, fitted to the page.
pub(crate) fn tidy(html: &str, anchors: &Anchors) -> String {
    tags(&shortcut_links(html, anchors), anchors)
}

/// Returns ``[<code>NAME</code>]`` as the code alone, or a link to the item called
/// `NAME`.
fn shortcut_links(html: &str, anchors: &Anchors) -> String {
    const OPEN: &str = "[<code>";
    const CLOSE: &str = "</code>]";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(OPEN) {
        let after = &rest[start + OPEN.len()..];
        let Some(end) = after.find(CLOSE) else {
            break;
        };
        let name = &after[..end];
        out.push_str(&rest[..start]);
        if name.contains('<') {
            // Not one code span: leave the bracket as it was.
            out.push('[');
            rest = &rest[start + 1..];
            continue;
        }
        match anchors.named(name) {
            Some(slug) => {
                let _ = write!(out, "<a href=\"#{slug}\"><code>{name}</code></a>");
            }
            None => {
                let _ = write!(out, "<code>{name}</code>");
            }
        }
        rest = &after[end + CLOSE.len()..];
    }
    out.push_str(rest);
    out
}

/// Returns the tag rewrites: refused links, links within the page, images, outside
/// links and headings.
fn tags(html: &str, anchors: &Anchors) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    // Whether an `<a>` is open, and whether its tag was dropped, so its
    // `</a>` goes too.
    let mut in_link = false;
    let mut dropped = false;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let tag = &rest[start..=start + len];
        rest = &rest[start + len + 1..];
        let name = tag_name(tag);
        match name {
            "a" => {
                in_link = true;
                let href = attribute(tag, "href").unwrap_or_default();
                let inside = href
                    .strip_prefix('#')
                    .map(|fragment| anchors.fragment(fragment));
                if href.is_empty() || inside == Some(None) {
                    dropped = true;
                } else if let Some(Some(id)) = inside {
                    out.push_str(&tag.replacen(
                        &format!("href=\"{href}\""),
                        &format!("href=\"#{id}\""),
                        1,
                    ));
                } else if is_web(href) {
                    out.push_str(&tag.replacen(
                        "<a ",
                        "<a target=\"_blank\" rel=\"noopener noreferrer\" ",
                        1,
                    ));
                } else {
                    out.push_str(tag);
                }
            }
            "/a" => {
                if !dropped {
                    out.push_str(tag);
                }
                in_link = false;
                dropped = false;
            }
            "img" => {
                let src = attribute(tag, "src").unwrap_or_default();
                let alt = attribute(tag, "alt").unwrap_or_default();
                let alt = if alt.trim().is_empty() { "image" } else { alt };
                if !in_link && is_web(src) {
                    let _ = write!(
                        out,
                        "<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"{src}\">{alt}</a>"
                    );
                } else {
                    out.push_str(alt);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "/h1" | "/h2" | "/h3" | "/h4" | "/h5"
            | "/h6" => {
                let close = name.starts_with('/');
                let level = name.trim_start_matches(['/', 'h']);
                let lower = match level {
                    "1" => "h4",
                    "2" => "h5",
                    _ => "h6",
                };
                out.push('<');
                if close {
                    out.push('/');
                }
                out.push_str(lower);
                out.push_str(&tag[1 + name.len()..]);
            }
            _ => out.push_str(tag),
        }
    }
    out.push_str(rest);
    out
}

/// Returns the name in `tag`, without its attributes.
///
/// `<a href="x">` gives `a`, `</a>` gives `/a`, and `<br />` gives `br`.
fn tag_name(tag: &str) -> &str {
    let inner = &tag[1..tag.len() - 1];
    let end = inner
        .find(|character: char| {
            character.is_whitespace()
                || character == '>'
                || (character == '/' && !inner.starts_with('/'))
        })
        .unwrap_or(inner.len());
    &inner[..end]
}

/// Returns the value of `name="…"` in `tag`, as written (still escaped).
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

/// Returns a link that leaves the page for the web.
fn is_web(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::markdown;
    use mcp_core::Snapshot;
    use serde_json::json;

    fn anchors() -> Anchors {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "serverInfo": {"name": "s"},
            "capabilities": {},
            "tools": [{"name": "add", "inputSchema": {"type": "object"}}],
            "takenAt": "2026-09-11T12:00:00Z"
        }))
        .unwrap();
        Anchors::of(&snapshot)
    }

    fn md(text: &str) -> String {
        markdown(text, &anchors())
    }

    #[test]
    fn shortcut_links_are_code_or_a_link_to_the_item() {
        assert_eq!(
            md("at most [`MAX_PROSE_KB`]."),
            "<p>at most <code>MAX_PROSE_KB</code>.</p>"
        );
        assert_eq!(
            md("see [`add`]"),
            "<p>see <a href=\"#tool-add\"><code>add</code></a></p>"
        );
        // A real link around code stays a link; code in a block is left as is.
        assert!(md("[`x`](https://e.com)").contains("href=\"https://e.com\""));
        assert!(md("```\n[`x`]\n```").contains("[`x`]"));
    }

    #[test]
    fn refused_links_are_text_and_web_links_open_apart() {
        let html = md(
            "[js](javascript:alert(1)) [data](data:text/html,x) [w](https://e.com) \
             [in](#tool-add) [old](#tool/add) [gone](#tool/gone) [top](#tools)",
        );
        assert!(!html.contains("href=\"\""), "{html}");
        assert!(html.contains("js "), "{html}");
        assert!(html.contains(
            "<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"https://e.com\">w</a>"
        ));
        assert!(html.contains("<a href=\"#tool-add\">in</a>"));
        assert!(html.contains("<a href=\"#tool-add\">old</a>"));
        assert!(html.contains(" gone "), "{html}");
        assert!(html.contains("<a href=\"#tools\">top</a>"));
    }

    #[test]
    fn images_become_links_named_by_their_alt_text() {
        let html = md(
            "![a chart](https://e.com/x.png) ![](https://e.com/y.png) ![x](data:image/png;base64,AA)",
        );
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("href=\"https://e.com/x.png\">a chart</a>"));
        assert!(html.contains("href=\"https://e.com/y.png\">image</a>"));
        // A linked image is the link's text.
        let html = md("[![logo](https://e.com/l.png)](https://e.com)");
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
        assert!(html.contains(">logo</a>"));
    }

    #[test]
    fn headings_step_down_under_the_page() {
        let html = md("# One\n\n## Two\n\n### Three");
        assert_eq!(html, "<h4>One</h4>\n<h5>Two</h5>\n<h6>Three</h6>");
    }
}
