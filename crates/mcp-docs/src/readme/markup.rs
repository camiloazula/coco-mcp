//! Text written so that Markdown shows it as it is.

/// Returns inline code that survives backticks in the text.
pub(super) fn code(text: &str) -> String {
    let text = text.replace('\n', " ");
    let fence = if text.contains('`') { "``" } else { "`" };
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// Returns inline code for a table cell.
///
/// GitHub ends the cell at any unescaped pipe, code or not.
pub(super) fn cell_code(text: &str) -> String {
    code(text).replace('|', "\\|")
}

/// Returns plain text on one line, with Markdown's own characters taken
/// literally.
pub(super) fn inline(text: &str) -> String {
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

/// Returns a server's own Markdown inside a table cell: one line, pipes escaped.
pub(super) fn cell(text: &str) -> String {
    text.trim()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

/// Returns a server's own Markdown as a block.
///
/// Its headings drop below the file's own, so a description cannot add a
/// section; raw HTML is shown as text.
pub(super) fn prose(text: &str) -> String {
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
            let level = trimmed
                .chars()
                .take_while(|character| *character == '#')
                .count();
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
