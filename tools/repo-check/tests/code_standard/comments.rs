//! The rules read from a file's comments (`GUIDELINES.md`, "Comments").
//!
//! The prose rules read whole-line comments, line by line. A comment after
//! code on the same line is read for ticket numbers only.

use proc_macro2::{Span, TokenStream, TokenTree};

use crate::prose::{
    cut_before_links, history_words, is_compressed, is_long, sentences, starts_a_case,
};

/// The most words the summary of a doc comment may have.
const MAX_SUMMARY_WORDS: usize = 15;

/// The capitalised words that end in "s" and are not a verb.
const NOT_VERBS: [&str; 22] = [
    "Always",
    "Arguments",
    "Bytes",
    "Calls",
    "Columns",
    "Fields",
    "Its",
    "Keys",
    "Lines",
    "Members",
    "Names",
    "Parts",
    "Pixels",
    "Rows",
    "Servers",
    "Settings",
    "Spans",
    "This",
    "Tools",
    "Unless",
    "Windows",
    "Words",
];

/// What one file's comments count.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct CommentCounts {
    /// The sentences over 30 words.
    pub(crate) long_sentences: usize,
    /// The sentences that are compressed past easy reading.
    pub(crate) compressed_sentences: usize,
    /// The words that name a past review.
    pub(crate) history_words: usize,
    /// The doc comments with a missing summary, or one over 15 words.
    pub(crate) long_summaries: usize,
    /// The doc comments whose summary runs into a second sentence.
    pub(crate) run_on_summaries: usize,
    /// The functions whose summary does not open with a verb.
    pub(crate) verbless_summaries: usize,
}

impl CommentCounts {
    /// Returns the counts of the whole-line comments of `source`.
    pub(crate) fn of(source: &str) -> Self {
        let mut counts = Self::default();
        for run in comment_runs(source) {
            counts.history_words += history_words(&run);
            for sentence in sentences(&run) {
                counts.long_sentences += usize::from(is_long(sentence));
                counts.compressed_sentences += cut_before_links(sentence)
                    .into_iter()
                    .filter(|part| is_compressed(part))
                    .count();
            }
        }
        for doc in doc_comments(source) {
            counts.read_summary(&doc);
        }
        counts
    }

    /// Adds the counts of one doc comment's summary.
    fn read_summary(&mut self, doc: &DocComment<'_>) {
        let paragraph = first_paragraph(&doc.lines).unwrap_or_default();
        let parts: Vec<&str> = sentences(&paragraph)
            .into_iter()
            .flat_map(cut_before_links)
            .collect();
        let summary = parts.first().copied().unwrap_or_default();
        let words = summary.split_whitespace().count();
        self.long_summaries += usize::from(words == 0 || words > MAX_SUMMARY_WORDS);
        self.run_on_summaries += usize::from(parts.len() > 1);
        let verbless = declares_a_function(doc.item) && !opens_with_a_verb(summary);
        self.verbless_summaries += usize::from(verbless);
    }
}

/// A doc comment: the text of its lines, and the item it documents.
struct DocComment<'a> {
    /// The lines, each without its marker and the space around it.
    lines: Vec<&'a str>,
    /// The first line of code after a `///` comment, past attributes.
    ///
    /// It is empty for a `//!` comment.
    item: &'a str,
}

/// Returns the marker of a doc comment's line: `///`, `//!` or none.
///
/// Four slashes make a plain comment.
fn doc_marker(line: &str) -> Option<&'static str> {
    ["///", "//!"]
        .into_iter()
        .find(|marker| line.starts_with(marker) && !line.starts_with("////"))
}

/// Returns the doc comments of `source`: each run of lines with one marker.
fn doc_comments(source: &str) -> Vec<DocComment<'_>> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let mut found = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let Some(marker) = doc_marker(lines[start]) else {
            start += 1;
            continue;
        };
        let length = lines[start..]
            .iter()
            .take_while(|line| doc_marker(line) == Some(marker))
            .count();
        let end = start + length;
        let item = if marker == "///" {
            item_after(&lines[end..])
        } else {
            ""
        };
        found.push(DocComment {
            lines: lines[start..end]
                .iter()
                .map(|line| line[marker.len()..].trim())
                .collect(),
            item,
        });
        start = end;
    }
    found
}

/// Returns the first line of `lines` that is code, past attributes.
///
/// An attribute may run over several lines.
fn item_after<'a>(lines: &[&'a str]) -> &'a str {
    let mut in_attribute = false;
    for line in lines {
        if in_attribute || line.starts_with("#[") {
            in_attribute = !line.ends_with(']');
        } else if !line.is_empty() {
            return line;
        }
    }
    ""
}

/// Returns the first paragraph of a doc comment, or none if it opens without
/// prose.
///
/// The paragraph ends at a blank line, a list item, a table row or a fenced
/// block.
fn first_paragraph(lines: &[&str]) -> Option<String> {
    let is_prose = |line: &str| {
        !line.is_empty()
            && !line.starts_with("```")
            && !line.starts_with("| ")
            && !starts_a_case(line)
    };
    let paragraph: Vec<&str> = lines
        .iter()
        .copied()
        .take_while(|line| is_prose(line))
        .collect();
    let opens_with_a_heading = lines.first().is_some_and(|line| line.starts_with('#'));
    (!paragraph.is_empty() && !opens_with_a_heading).then(|| paragraph.join(" "))
}

/// Whether `item`, a line of code, declares a function.
///
/// The word `fn` comes before any `=`, so the alias of a function pointer
/// declares none.
fn declares_a_function(item: &str) -> bool {
    let code = item.split_once("//").map_or(item, |(code, _)| code);
    let declared = code.split_once('=').map_or(code, |(before, _)| before);
    declared
        .split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .any(|word| word == "fn")
}

/// Whether `summary` opens with "Whether" or a verb in the third person.
///
/// Such a verb is a capitalised word that ends in "s" but not "ss", and is
/// not one of [`NOT_VERBS`].
fn opens_with_a_verb(summary: &str) -> bool {
    let word = summary
        .split(|letter: char| letter.is_whitespace() || matches!(letter, ',' | '.'))
        .next()
        .unwrap_or_default();
    let capitalised = word.starts_with(|letter: char| letter.is_ascii_uppercase())
        && word
            .chars()
            .skip(1)
            .all(|letter| letter.is_ascii_lowercase());
    let third_person = word.ends_with('s') && !word.ends_with("ss") && !NOT_VERBS.contains(&word);
    word == "Whether" || (capitalised && third_person)
}

/// Returns the text of each run of whole-line comments in `source`.
///
/// A blank comment line ends a run. A list item or a table row starts one. The
/// lines of a fenced block are left out.
fn comment_runs(source: &str) -> Vec<String> {
    let mut runs = vec![String::new()];
    let mut fenced = false;
    for line in source.lines().map(str::trim) {
        let body = ["///", "//!", "//"]
            .iter()
            .find_map(|marker| line.strip_prefix(marker))
            .map(str::trim);
        let Some(body) = body else {
            runs.push(String::new());
            fenced = false;
            continue;
        };
        if body.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if body.is_empty() || starts_a_case(body) || body.starts_with("| ") {
            runs.push(String::new());
        }
        if !fenced && let Some(run) = runs.last_mut() {
            if !run.is_empty() {
                run.push(' ');
            }
            run.push_str(body);
        }
    }
    runs.retain(|run| !run.is_empty());
    runs
}

/// Returns how many ticket numbers the comments of `source` name.
///
/// `stream` is the tokens of `source`. What lies between two tokens is a
/// comment or white space, and a doc comment is a token of its own.
pub(crate) fn ticket_numbers(source: &str, stream: TokenStream) -> usize {
    let mut spans = Vec::new();
    collect_spans(stream, &mut spans);
    let mut end = 0;
    let mut count = 0;
    for span in spans {
        let range = span.byte_range();
        if range.start < end {
            continue;
        }
        count += tickets_in(&source[end..range.start]);
        let token = &source[range.clone()];
        if token.starts_with("//") || token.starts_with("/*") {
            count += tickets_in(token);
        }
        end = range.end;
    }
    count + tickets_in(&source[end..])
}

/// Adds the span of every token of `stream`, in the order of the source.
fn collect_spans(stream: TokenStream, spans: &mut Vec<Span>) {
    for tree in stream {
        if let TokenTree::Group(group) = &tree {
            spans.push(group.span_open());
            collect_spans(group.stream(), spans);
            spans.push(group.span_close());
        } else {
            spans.push(tree.span());
        }
    }
}

/// Returns how many times `comment` holds `#` and two to four digits.
///
/// A number inside a code span is not counted, since it quotes something.
fn tickets_in(comment: &str) -> usize {
    comment
        .lines()
        .flat_map(|line| line.split('`').step_by(2))
        .flat_map(|prose| prose.split('#').skip(1))
        .filter(|rest| {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let ends = !rest[digits..].starts_with(|letter: char| letter.is_alphanumeric());
            (2..=4).contains(&digits) && ends
        })
        .count()
}
