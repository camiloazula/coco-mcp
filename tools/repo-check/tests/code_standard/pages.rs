//! The rules read from a Markdown page (`GUIDELINES.md`, "Comments").

use crate::prose::{
    cut_before_links, history_words, is_compressed, is_long, sentences, starts_a_case,
};

/// The most words a table cell may have.
const MAX_CELL_WORDS: usize = 60;

/// What one page counts.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PageCounts {
    /// The sentences over 30 words.
    pub(crate) long_sentences: usize,
    /// The sentences that are compressed past easy reading.
    pub(crate) compressed_sentences: usize,
    /// The table cells over 60 words.
    pub(crate) long_cells: usize,
    /// The words that name a past review.
    pub(crate) history_words: usize,
}

impl PageCounts {
    /// Returns the counts of `page`.
    pub(crate) fn of(page: &str) -> Self {
        let mut counts = Self {
            long_cells: long_cells(page),
            ..Self::default()
        };
        for run in prose_runs(page) {
            counts.history_words += history_words(&run);
            for sentence in sentences(&run) {
                counts.long_sentences += usize::from(is_long(sentence));
                counts.compressed_sentences += cut_before_links(sentence)
                    .into_iter()
                    .filter(|part| is_compressed(part))
                    .count();
            }
        }
        counts
    }
}

/// Returns the text of each run of prose lines in `page`.
///
/// A blank line ends a run, a list item starts one, and a heading is one. A
/// fenced block, a table row and an HTML line are not prose.
fn prose_runs(page: &str) -> Vec<String> {
    let mut runs = vec![String::new()];
    let mut fenced = false;
    for line in page.lines().map(str::trim) {
        if line.starts_with("```") {
            fenced = !fenced;
            runs.push(String::new());
            continue;
        }
        let is_prose = !fenced && !line.starts_with('|') && !line.starts_with('<');
        if line.is_empty() || !is_prose {
            runs.push(String::new());
            continue;
        }
        let is_heading = line.starts_with('#');
        if is_heading || starts_a_case(line) {
            runs.push(String::new());
        }
        if let Some(run) = runs.last_mut() {
            if !run.is_empty() {
                run.push(' ');
            }
            run.push_str(line);
        }
        if is_heading {
            runs.push(String::new());
        }
    }
    runs.retain(|run| !run.is_empty());
    runs
}

/// Returns how many table cells of `page` are over [`MAX_CELL_WORDS`] words.
///
/// An escaped bar, `\|`, does not end a cell.
fn long_cells(page: &str) -> usize {
    page.lines()
        .map(str::trim)
        .filter(|line| line.starts_with('|'))
        .map(|row| {
            row.replace("\\|", "")
                .split('|')
                .filter(|cell| cell.split_whitespace().count() > MAX_CELL_WORDS)
                .count()
        })
        .sum()
}
