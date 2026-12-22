//! Large answers: JSON, plain text and Markdown of any size asked for.

use std::fmt::Write as _;

use rmcp::model::{ContentBlock, ResourceContents};

use crate::args::{DEFAULT_PROSE_KB, MAX_PROSE_KB, ProseArgs};

/// URI prefix of the large resources.
///
/// `mock://big/rows.json`, `mock://big/prose.txt` and `mock://big/readme.md`
/// are at [`DEFAULT_PROSE_KB`]. The template `mock://big/{kind}/{kilobytes}`
/// gives any size of `json`, `text` or `markdown`.
pub const BIG_PREFIX: &str = "mock://big/";

/// The kinds a large answer comes in.
pub const BIG_KINDS: [&str; 3] = ["json", "text", "markdown"];

/// Returns the bytes `text` and `markdown` were asked for.
pub(crate) fn prose_bytes(args: &ProseArgs) -> usize {
    let kilobytes = args.kilobytes.unwrap_or(DEFAULT_PROSE_KB).min(MAX_PROSE_KB);
    usize::try_from(kilobytes)
        .unwrap_or(usize::MAX)
        .saturating_mul(1024)
}

/// Returns at least `bytes` of JSON: an object with a count and its records.
pub(crate) fn big_json(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 256);
    text.push_str("{\"records\":[");
    let mut id = 0;
    while text.len() < bytes {
        if id > 0 {
            text.push(',');
        }
        let _ = write!(
            text,
            "{{\"id\":{id},\"name\":\"record {id}\",\"tags\":[\"a\",\"b\"],\"score\":{}.5,\"ok\":true}}",
            id % 100
        );
        id += 1;
    }
    let _ = write!(text, "],\"count\":{id}}}");
    text
}

/// Returns about `bytes` of `kind` as a content block.
///
/// JSON and text are text blocks. Markdown is an embedded `text/markdown`
/// resource at `uri`.
pub(crate) fn big_block(kind: &str, bytes: usize, uri: &str) -> Option<ContentBlock> {
    Some(match kind {
        "json" => ContentBlock::text(big_json(bytes)),
        "text" => ContentBlock::text(prose(bytes)),
        "markdown" => ContentBlock::resource(ResourceContents::TextResourceContents {
            uri: uri.to_owned(),
            mime_type: Some("text/markdown".into()),
            text: markdown(bytes),
            meta: None,
        }),
        _ => return None,
    })
}

/// Returns the large resource `uri`, whose path under [`BIG_PREFIX`] is `rest`.
///
/// `rest` is one of the three listed at the default size, or
/// `{kind}/{kilobytes}`.
pub(crate) fn big_resource(uri: &str, rest: &str) -> Option<ResourceContents> {
    let (kind, kilobytes) = match rest {
        "rows.json" => ("json", None),
        "prose.txt" => ("text", None),
        "readme.md" => ("markdown", None),
        _ => {
            let (kind, kb) = rest.split_once('/')?;
            (kind, Some(kb.parse::<u32>().ok()?))
        }
    };
    let bytes = prose_bytes(&ProseArgs { kilobytes });
    let (mime, text) = match kind {
        "json" => ("application/json", big_json(bytes)),
        "text" => ("text/plain", prose(bytes)),
        "markdown" => ("text/markdown", markdown(bytes)),
        _ => return None,
    };
    Some(ResourceContents::TextResourceContents {
        uri: uri.to_owned(),
        mime_type: Some(mime.into()),
        text,
        meta: None,
    })
}

/// Returns at least `bytes` of numbered lines of plain text.
pub(crate) fn prose(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 128);
    let mut line = 1;
    while text.len() < bytes {
        let _ = writeln!(
            text,
            "Line {line}: the quick brown fox jumps over the lazy dog, \
             then reads the log, checks the schema and calls the tool again."
        );
        line += 1;
    }
    text
}

/// Returns at least `bytes` of Markdown.
///
/// It is numbered sections with a paragraph, a list, a code block and a table
/// each.
pub(crate) fn markdown(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 512);
    text.push_str("# A long document\n\n");
    let mut section = 1;
    while text.len() < bytes {
        let _ = write!(
            text,
            "## Section {section}\n\n\
             This is paragraph {section}, with **bold**, _italic_ and `code` in it, \
             long enough to wrap in a column of ordinary width.\n\n\
             - first point of section {section}\n\
             - second point\n\
             - third point, with a [link](https://example.com/{section})\n\n\
             ```json\n{{\"section\": {section}, \"ok\": true}}\n```\n\n\
             | key | value |\n|---|---|\n| section | {section} |\n| ok | true |\n\n"
        );
        section += 1;
    }
    text
}

#[cfg(test)]
mod tests;
