//! Every relative link of a page lands on a file.
//!
//! Its anchor, if it has one, lands on a heading of that file. An item the
//! glossary names is declared in the file linked beside it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use coco_repo_check::{pages, repository_root};

/// The openings of a link that leaves the repository.
const OUTSIDE: [&str; 3] = ["http://", "https://", "mailto:"];

/// Returns the lines of `page` outside a fenced block.
fn prose_lines(page: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    page.lines().filter(move |line| {
        let fence = line.trim_start().starts_with("```");
        fenced ^= fence;
        !fenced && !fence
    })
}

/// Returns `line` with its code spans emptied.
fn without_code(line: &str) -> String {
    line.split('`').step_by(2).collect::<Vec<_>>().join("``")
}

/// Returns the targets `page` links to: `](target)`, `src="…"` and `href="…"`.
fn link_targets(page: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in prose_lines(page) {
        let line = without_code(line);
        for (opening, closing) in [
            ("](", ')'),
            ("src=\"", '"'),
            ("srcset=\"", '"'),
            ("href=\"", '"'),
        ] {
            let targets = line
                .split(opening)
                .skip(1)
                .filter_map(|rest| rest.split_once(closing));
            found.extend(targets.map(|(target, _)| target.to_owned()));
        }
    }
    found
}

/// Returns the anchors GitHub gives the headings of `page`.
///
/// A heading that repeats another gets `-1`, then `-2`.
fn anchors(page: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in prose_lines(page).filter(|line| line.starts_with('#')) {
        let heading = line.trim_start_matches('#').trim().to_lowercase();
        let anchor: String = heading
            .chars()
            .filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_'))
            .map(|letter| if letter == ' ' { '-' } else { letter })
            .collect();
        let mut unique = anchor.clone();
        for number in 1.. {
            if found.insert(unique) {
                break;
            }
            unique = format!("{anchor}-{number}");
        }
    }
    found
}

/// Returns what is wrong with the link to `target` from the page at `path`.
fn broken_link(root: &Path, path: &str, target: &str) -> Option<String> {
    if OUTSIDE.iter().any(|opening| target.starts_with(opening)) {
        return None;
    }
    let (file, anchor) = target.split_once('#').unwrap_or((target, ""));
    let linked = if file.is_empty() {
        root.join(path)
    } else {
        root.join(path).parent()?.join(file)
    };
    if !linked.exists() {
        return Some(format!("{path}: `{target}` names no file"));
    }
    if anchor.is_empty() {
        return None;
    }
    let text = fs::read_to_string(&linked).unwrap_or_default();
    let lands = anchors(&text).contains(anchor);
    (!lands).then(|| format!("{path}: `{target}` names no heading"))
}

/// Returns each item of a glossary, with the file linked beside it.
///
/// An entry gives them as `` `Item` ([file.rs](path/to/file.rs)) ``.
fn glossary_items(glossary: &str) -> Vec<(String, String)> {
    let text = glossary.split_whitespace().collect::<Vec<_>>().join(" ");
    text.split("` ([")
        .zip(text.split("` ([").skip(1))
        .filter_map(|(before, after)| {
            let item = before.rsplit('`').next()?;
            let file = after.split_once("](")?.1.split_once(')')?.0;
            Some((item.to_owned(), file.to_owned()))
        })
        .collect()
}

/// Whether `code` declares `item`, a type or `Type::function`.
fn declares(code: &str, item: &str) -> bool {
    let name = item.rsplit("::").next().unwrap_or(item);
    let words: Vec<&str> = code
        .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
        .filter(|word| !word.is_empty())
        .collect();
    words.windows(2).any(|pair| {
        matches!(pair[0], "struct" | "enum" | "trait" | "type" | "fn") && pair[1] == name
    })
}

#[test]
fn every_link_lands() {
    let root = repository_root();
    let pages = pages(&root).expect("the pages");
    let broken: Vec<String> = pages
        .iter()
        .flat_map(|(path, page)| {
            link_targets(page)
                .into_iter()
                .map(move |target| (path, target))
        })
        .filter_map(|(path, target)| broken_link(&root, path, &target))
        .collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn every_glossary_item_is_declared_where_it_links() {
    let docs = repository_root().join("docs");
    let glossary = fs::read_to_string(docs.join("glossary.md")).expect("the glossary");
    let items = glossary_items(&glossary);
    let missing: Vec<String> = items
        .iter()
        .filter(|(item, file)| {
            let code = fs::read_to_string(docs.join(file)).unwrap_or_default();
            !declares(&code, item)
        })
        .map(|(item, file)| format!("`{item}` is not declared in {file}"))
        .collect();
    assert!(!items.is_empty(), "the glossary names items");
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn a_glossary_item_is_read_with_its_file() {
    let glossary = "**a**: one, `A`\n([a.rs](x/a.rs)). Two: `B::c` ([b.rs](b.rs)).";
    let expected = [("A", "x/a.rs"), ("B::c", "b.rs")];
    let expected = expected.map(|(item, file)| (item.to_owned(), file.to_owned()));
    assert_eq!(glossary_items(glossary), expected);
    assert!(declares("pub struct A {}", "A"));
    assert!(declares("impl B { fn c() {} }", "B::c"));
    assert!(!declares("use other::A;", "A"));
}

#[test]
fn a_link_is_read_outside_code() {
    let page = "[a](b.md#c) and `[d](e)`\n```\n[f](g)\n```\n<img src=\"h.png\">\n";
    assert_eq!(link_targets(page), ["b.md#c", "h.png"]);
}

#[test]
fn a_link_that_lands_nowhere_is_broken() {
    let root = repository_root();
    let broken = |target| broken_link(&root, "docs/glossary.md", target).is_some();
    assert!(broken("missing.md"));
    assert!(broken("#missing"));
    assert!(broken("../GUIDELINES.md#missing"));
    assert!(!broken("../GUIDELINES.md#code-standard"));
    assert!(!broken("#glossary"));
    assert!(!broken("https://example.com/missing"));
}

#[test]
fn a_heading_gives_the_anchor_github_makes() {
    let page = "# The app\n## Ways out: `copy`\n## The app\n";
    let expected = ["the-app", "the-app-1", "ways-out-copy"];
    assert_eq!(anchors(page), BTreeSet::from(expected.map(String::from)));
}
