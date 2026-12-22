//! Counts the rules of `GUIDELINES.md` that clippy cannot check.
//!
//! Every Rust file and every page is read, and each rule marked *(limit)*
//! there gives one `rule<TAB>key<TAB>count` row per key. The rows must equal
//! `baseline.tsv`, beside this file, so a count only goes down. [`ratchet`]
//! says which rules are held at zero, and which rows are kept on purpose.
//!
//! Rewrite the baseline from the code with:
//!
//! ```bash
//! UPDATE_CODE_STANDARD=1 cargo test -p coco-repo-check --test code_standard
//! ```
//!
//! What each rule counts is the doc comment of the field that holds its
//! count, in [`items`], [`tokens`], [`comments`] and [`pages`]. The rules over
//! a whole package are in [`packages`].

#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a file the scan cannot read fails the test loudly"
)]

mod comments;
mod errors;
mod items;
mod packages;
mod pages;
#[cfg(test)]
mod planted;
mod prose;
mod ratchet;
mod sources;
mod tokens;

use std::fs;

use coco_repo_check::repository_root;
use comments::CommentCounts;
use items::{ItemFacts, VAGUE_MODULES, item_facts};
use pages::PageCounts;
use proc_macro2::TokenStream;
use ratchet::Rows;
use sources::{SourceFile, test_files, workspace_sources};
use tokens::TokenCounts;

/// The most lines a file may have, tests included.
const MAX_FILE_LINES: usize = 800;

/// The most lines a view may have before its first test item.
const MAX_VIEW_LINES: usize = 300;

/// The most child modules a module may have.
const MAX_CHILD_MODULES: usize = 20;

/// The folder of the views, whose files are shorter than others.
const VIEWS: &str = "apps/desktop/src/views/";

/// The baseline, from the repository's root.
const BASELINE: &str = "tools/repo-check/tests/code_standard/baseline.tsv";

/// Adds `count` to the row of `rule` and `key`, unless it is zero.
fn add(rows: &mut Rows, rule: &str, key: &str, count: usize) {
    if count > 0 {
        *rows.entry((rule.to_owned(), key.to_owned())).or_default() += count;
    }
}

/// Returns the names of `disallowed-names` in the repository's `clippy.toml`.
///
/// Clippy reads the same list for a binding, so there is one list.
fn short_forms() -> Vec<String> {
    let path = repository_root().join("clippy.toml");
    let config: toml::Table = fs::read_to_string(path)
        .expect("clippy.toml")
        .parse()
        .expect("clippy.toml is TOML");
    config["disallowed-names"]
        .as_array()
        .expect("disallowed-names is a list")
        .iter()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

/// Returns the rows of every rule over the Rust `files`.
fn code_rows(files: Vec<SourceFile>) -> Rows {
    let short_forms = short_forms();
    let parsed: Vec<(SourceFile, syn::File)> = files
        .into_iter()
        .map(|file| {
            let syntax = syn::parse_file(&file.text)
                .unwrap_or_else(|error| panic!("syn cannot parse {}: {error}", file.path));
            (file, syntax)
        })
        .collect();
    let tests = test_files(&parsed);
    let mut rows = Rows::new();
    let mut production = Vec::new();
    for (file, syntax) in &parsed {
        add_file_rows(file, &short_forms, &mut rows);
        if !tests.contains(&file.path) {
            let facts = item_facts(syntax);
            add_production_rows(file, &facts, &mut rows);
            production.push((file, facts));
        }
    }
    packages::add_package_rows(&production, &mut rows);
    rows
}

/// Adds the rows of the rules that read test code too.
fn add_file_rows(file: &SourceFile, short_forms: &[String], rows: &mut Rows) {
    let stream: TokenStream = file.text.parse().expect("the file's tokens");
    let lines = file.text.lines().count();
    let tokens = TokenCounts::of(stream.clone(), short_forms);
    let comments = CommentCounts::of(&file.text);
    let mut add_for_file = |rule: &str, count: usize| add(rows, rule, &file.path, count);
    // Whether a file is too long, not by how much, so that an edit to a long
    // file changes no row.
    add_for_file("long-file", usize::from(lines > MAX_FILE_LINES));
    add_for_file("short-name", tokens.short_names);
    add_for_file("bool-literals", tokens.bool_calls);
    add_for_file("inner-allow", tokens.inner_allows);
    add_for_file("history-word", comments.history_words);
    let tickets = comments::ticket_numbers(&file.text, stream);
    add_for_file("ticket-number", tickets);
    for (lint, count) in tokens.silenced {
        add_for_file(&format!("expect-{lint}"), count);
    }
    let folder = file.comment_folder();
    add(rows, "long-sentence", &folder, comments.long_sentences);
    add(
        rows,
        "compressed-sentence",
        &folder,
        comments.compressed_sentences,
    );
    add(rows, "long-summary", &folder, comments.long_summaries);
    add(rows, "run-on-summary", &folder, comments.run_on_summaries);
    add(rows, "summary-verb", &folder, comments.verbless_summaries);
}

/// Adds the rows of the rules that read production code only.
fn add_production_rows(file: &SourceFile, facts: &ItemFacts, rows: &mut Rows) {
    let path = &file.path;
    let lines = facts
        .first_test_line
        .map_or(file.text.lines().count(), |line| line - 1);
    let is_long_view = path.starts_with(VIEWS) && lines > MAX_VIEW_LINES;
    add(rows, "long-view", path, usize::from(is_long_view));
    add(rows, "inline-tests", path, facts.long_test_modules);
    add(rows, "glob-import", path, facts.glob_imports);
    let is_root = ["src/lib.rs", "src/main.rs"]
        .iter()
        .any(|root| *path == format!("{}/{root}", file.package));
    if is_root {
        add(rows, "root-type", path, facts.type_items);
    }
    for (name, fields) in &facts.wide_structs {
        add(rows, "wide-struct", &format!("{path}:{name}"), *fields);
    }
    if facts.child_modules > MAX_CHILD_MODULES {
        add(rows, "wide-module", path, facts.child_modules);
    }
    let module = file.name().trim_end_matches(".rs");
    let vague_names = facts.vague_names + usize::from(VAGUE_MODULES.contains(&module));
    add(rows, "vague-name", path, vague_names);
    add(rows, "string-error", path, facts.string_errors);
    add(rows, "stringified-error", path, facts.stringified_errors);
}

/// Returns the rows of every rule over `pages`, each a path and its text.
fn page_rows(pages: &[(String, String)]) -> Rows {
    let mut rows = Rows::new();
    for (path, text) in pages {
        let counts = PageCounts::of(text);
        add(&mut rows, "long-page-sentence", path, counts.long_sentences);
        add(
            &mut rows,
            "compressed-sentence",
            path,
            counts.compressed_sentences,
        );
        add(&mut rows, "long-cell", path, counts.long_cells);
        add(&mut rows, "history-word", path, counts.history_words);
    }
    rows
}

#[test]
fn the_code_keeps_to_its_baseline() {
    let root = repository_root();
    let files = workspace_sources(&root);
    assert!(files.len() > 100, "the scan finds the workspace's files");
    let mut observed = code_rows(files);
    let pages = coco_repo_check::pages(&root).expect("the pages");
    observed.extend(page_rows(&pages));

    let refused = ratchet::refused(&observed);
    assert!(refused.is_empty(), "GUIDELINES.md:\n{}", refused.join("\n"));
    let path = root.join(BASELINE);
    if std::env::var(ratchet::BLESS).is_ok_and(|value| value == "1") {
        fs::write(&path, ratchet::render(&observed)).expect("the baseline is written");
    }
    let text = fs::read_to_string(&path).expect("the baseline");
    let baseline = ratchet::parse(&text).expect("a baseline of three columns");
    let differences = ratchet::differences(&baseline, &observed);
    assert!(
        differences.is_empty(),
        "the code no longer matches {BASELINE}. Fix what grew, and lower what shrank with \
         `{}=1 cargo test -p coco-repo-check --test code_standard`:\n{}",
        ratchet::BLESS,
        differences.join("\n")
    );
    assert_eq!(ratchet::render(&baseline), text, "{BASELINE} is sorted");
    let stale = ratchet::stale_kept(&baseline);
    assert!(
        stale.is_empty(),
        "`ratchet::KEPT` keeps a row the code no longer has:\n{}",
        stale.join("\n")
    );
}
