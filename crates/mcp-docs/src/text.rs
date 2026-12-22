//! Text going into the page: escaping, Markdown, and coloured JSON.

use std::fmt::Write as _;

use markdown::{CompileOptions, Options, ParseOptions};
use serde_json::Value;

use crate::anchors::Anchors;
use crate::tidy::tidy;

/// Returns `text` with the five characters HTML gives meaning to escaped.
///
/// The result is safe in element content and in a quoted attribute alike.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders GitHub-flavoured Markdown as HTML, fitted to the page (see
/// [`tidy`]).
///
/// Raw HTML in the text is shown as text and `javascript:` links are dropped:
/// the text is the server's, not ours.
pub(crate) fn markdown(text: &str, anchors: &Anchors) -> String {
    let options = Options {
        parse: ParseOptions::gfm(),
        compile: CompileOptions {
            allow_dangerous_html: false,
            allow_dangerous_protocol: false,
            ..CompileOptions::gfm()
        },
    };
    match markdown::to_html_with_options(text, &options) {
        Ok(html) => tidy(&html, anchors),
        Err(_) => format!("<p>{}</p>", escape(text)),
    }
}

/// Returns `value` as indented JSON, escaped.
///
/// Keys, strings, numbers and literals are in spans the page colours.
pub(crate) fn json(value: &Value) -> String {
    highlight(&mcp_exchange::pretty(value))
}

/// Colours JSON text that is already well formed.
///
/// A string followed by `:` is a key.
fn highlight(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            let literal: String = chars[start..i].iter().collect();
            let mut next = i;
            while next < chars.len() && chars[next].is_whitespace() {
                next += 1;
            }
            let class = if chars.get(next) == Some(&':') {
                "k"
            } else {
                "s"
            };
            let _ = write!(out, "<span class=\"{class}\">{}</span>", escape(&literal));
        } else if ch == '-' || ch.is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_digit() || matches!(chars[i], '-' | '+' | '.' | 'e' | 'E'))
            {
                i += 1;
            }
            let literal: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"n\">{literal}</span>");
        } else if ch.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let literal: String = chars[start..i].iter().collect();
            let _ = write!(out, "<span class=\"b\">{}</span>", escape(&literal));
        } else {
            out.push_str(&escape(&ch.to_string()));
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn escapes_markup() {
        assert_eq!(
            escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn markdown_refuses_raw_html_and_script_links() {
        let html = markdown(
            "**bold** <script>alert(1)</script> [x](javascript:alert(1))",
            &Anchors::default(),
        );
        assert!(html.contains("<strong>bold</strong>"));
        assert!(!html.contains("<script>"));
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn markdown_keeps_tables() {
        let html = markdown("| a | b |\n| - | - |\n| 1 | 2 |", &Anchors::default());
        assert!(html.contains("<table>"));
    }

    #[test]
    fn json_colours_keys_strings_numbers_and_literals() {
        let html = json(&json!({"name": "a\"<b>", "n": -1.5e3, "ok": true}));
        assert!(html.contains(r#"<span class="k">&quot;name&quot;</span>"#));
        assert!(html.contains(r#"<span class="s">&quot;a\&quot;&lt;b&gt;&quot;</span>"#));
        assert!(html.contains(r#"<span class="n">-1500.0</span>"#));
        assert!(html.contains(r#"<span class="b">true</span>"#));
    }
}
