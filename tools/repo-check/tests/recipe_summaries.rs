//! Every recipe `just --list` shows has a one-line summary that reads well.
//!
//! just shows the comment line right above a recipe. So that line is a
//! sentence of its own, and the details go in the lines above it.

use std::fs;

use coco_repo_check::repository_root;

/// Returns the name of the recipe `line` starts, if it starts a public one.
fn recipe_name(line: &str) -> Option<&str> {
    let is_recipe = line.starts_with(|first: char| first.is_ascii_alphabetic())
        && line.contains(':')
        && !line.contains(":=");
    is_recipe.then(|| line.split([' ', ':']).next())?
}

/// Whether `line` is a comment that holds one whole sentence.
fn is_a_summary(line: &str) -> bool {
    line.strip_prefix("# ").is_some_and(|summary| {
        summary.starts_with(|first: char| first.is_ascii_uppercase()) && summary.ends_with('.')
    })
}

/// Returns the recipes of `justfile` with no summary on the line above them.
fn without_a_summary(justfile: &str) -> Vec<&str> {
    let lines: Vec<&str> = justfile.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| Some((index, recipe_name(line)?)))
        .filter(|(index, _)| {
            let above = |back: usize| index.checked_sub(back).map_or("", |at| lines[at]);
            // A sentence that began on the line before is cut in the list.
            let cut = above(2).starts_with('#') && !above(2).ends_with(['.', ':']);
            !is_a_summary(above(1)) || cut
        })
        .map(|(_, name)| name)
        .collect()
}

#[test]
fn every_recipe_has_a_summary() {
    let path = repository_root().join("justfile");
    let justfile = fs::read_to_string(path).expect("the justfile");
    assert!(justfile.lines().filter_map(recipe_name).count() > 10);
    let missing = without_a_summary(&justfile);
    assert!(
        missing.is_empty(),
        "the line above each of these recipes is not one whole sentence: {missing:?}"
    );
}

#[test]
fn a_summary_is_one_whole_line() {
    let justfile = "# Runs it.\none:\n\ntwo:\n\n# runs it\nthree a=\"b\":\n\n\
                    # Runs it, and\n# Then more.\nfour:\n\n# Details.\n# Runs it.\nfive:\n";
    assert_eq!(without_a_summary(justfile), ["two", "three", "four"]);
}
