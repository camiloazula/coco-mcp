//! How a text is cut into sentences, and which sentences are hard to read.
//!
//! Comments and pages are cut the same way, by [`comments`](crate::comments)
//! and [`pages`](crate::pages).

/// The most words a sentence may have.
pub(crate) const MAX_SENTENCE_WORDS: usize = 30;

/// The most words of a sentence that opens with a link and says too little.
const MAX_LINK_SENTENCE_WORDS: usize = 6;

/// The words that name a review, which a comment or a page never does.
const REVIEW_WORDS: [&str; 5] = ["review", "reviews", "reviewed", "reviewer", "reviewers"];

/// The phrases that name reviewing as a process, and not a past review.
const PROCESS_PHRASES: [&str; 11] = [
    "read in review",
    "review holds",
    "design review",
    "is review's",
    "an issue or a review",
    "a ticket, a review",
    "no ticket, no review",
    "ticket, review or issue number",
    "a past review",
    "names a review",
    "name a review",
];

/// Whether a line starts a case: a list item (`- `, `* `, `1. `).
pub(crate) fn starts_a_case(line: &str) -> bool {
    let numbered = line.split_once(". ").is_some_and(|(number, _)| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    });
    numbered || ["- ", "* "].iter().any(|mark| line.starts_with(mark))
}

/// Returns the sentences of `text`.
///
/// A sentence ends at `.`, `?` or `!` when a space and a capital letter follow.
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = 0;
    for (index, mark) in text.char_indices() {
        let ends = matches!(mark, '.' | '?' | '!');
        let next = text[index + mark.len_utf8()..].strip_prefix(' ');
        if ends && next.is_some_and(|rest| rest.starts_with(char::is_uppercase)) {
            found.push(&text[start..=index]);
            start = index + 2;
        }
    }
    found.push(&text[start..]);
    found
}

/// Returns the parts of `sentence`, cut before each link after a full stop.
///
/// [`sentences`] cuts only before a capital letter, so a sentence that opens
/// with a link is still joined to the one before it.
pub(crate) fn cut_before_links(sentence: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = sentence;
    while let Some(end) = rest.find(". [") {
        parts.push(&rest[..=end]);
        rest = &rest[end + 2..];
    }
    parts.push(rest);
    parts
}

/// Whether `sentence` has more than [`MAX_SENTENCE_WORDS`] words.
pub(crate) fn is_long(sentence: &str) -> bool {
    sentence.split_whitespace().count() > MAX_SENTENCE_WORDS
}

/// Whether `sentence` is compressed past easy reading.
///
/// It is, in these cases:
/// - it opens with a link to code and at most five words follow;
/// - it holds "is that one", but not between quotes;
/// - it opens with "That is" or "It is when", which name no subject.
///
/// A link's definition, `[name]: target`, is no sentence.
pub(crate) fn is_compressed(sentence: &str) -> bool {
    let text = sentence.trim_start();
    let text = ["- ", "* "]
        .iter()
        .find_map(|mark| text.strip_prefix(mark))
        .unwrap_or(text);
    let is_definition = text
        .split_once(']')
        .is_some_and(|(_, rest)| rest.starts_with(':'));
    let short_link = text.starts_with("[`")
        && !is_definition
        && text.split_whitespace().count() <= MAX_LINK_SENTENCE_WORDS;
    let lower = text.to_lowercase();
    let points_back = lower.contains("is that one") && !lower.contains("\"is that one\"");
    let no_subject = ["That is ", "That is,", "It is when "]
        .iter()
        .any(|opening| text.starts_with(opening));
    short_link || points_back || no_subject
}

/// Returns how many words of `run` name a past review.
pub(crate) fn history_words(run: &str) -> usize {
    let mut text = run.to_lowercase();
    for phrase in PROCESS_PHRASES {
        text = text.replace(phrase, "");
    }
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| REVIEW_WORDS.contains(word))
        .count()
}
