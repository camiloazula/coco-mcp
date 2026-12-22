//! The rules read from a file's tokens.
//!
//! They count short names, bare `bool`s in a call, and the attributes that
//! silence a lint. The body of a macro is read too. The words of a string are not.

use std::collections::BTreeMap;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::ext::IdentExt as _;

/// The clippy lints that hold a limit of the code standard.
///
/// An `expect` or `allow` of one is a count of its own, so that no new one
/// silences a limit unseen.
pub(crate) const STANDARD_LINTS: [&str; 7] = [
    "too_many_lines",
    "too_many_arguments",
    "cognitive_complexity",
    "fn_params_excessive_bools",
    "min_ident_chars",
    "many_single_char_names",
    "wildcard_imports",
];

/// The keywords that a parenthesis can follow without making it a call.
const KEYWORDS: [&str; 18] = [
    "as", "await", "break", "else", "fn", "for", "if", "impl", "in", "let", "match", "move", "mut",
    "pub", "ref", "return", "while", "yield",
];

/// What one file's tokens count.
#[derive(Default)]
pub(crate) struct TokenCounts {
    /// The uses of a short form where the full word belongs.
    pub(crate) short_names: usize,
    /// The calls that pass two or more bare `true` or `false` arguments.
    pub(crate) bool_calls: usize,
    /// The inner `#![allow(..)]` attributes.
    pub(crate) inner_allows: usize,
    /// How often each lint of [`STANDARD_LINTS`] is silenced.
    pub(crate) silenced: BTreeMap<&'static str, usize>,
}

impl TokenCounts {
    /// Returns the counts of `stream`, where `short_forms` are the names not
    /// to use.
    pub(crate) fn of(stream: TokenStream, short_forms: &[String]) -> Self {
        let mut counts = Self::default();
        counts.read(stream, short_forms);
        counts
    }

    /// Adds the counts of `stream`, at every nesting level.
    fn read(&mut self, stream: TokenStream, short_forms: &[String]) {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (index, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Ident(ident) => {
                    let name = ident.unraw().to_string();
                    if short_forms.contains(&name) && !follows_a_path(&trees, index) {
                        self.short_names += 1;
                    }
                }
                TokenTree::Group(group) => {
                    let called = group.delimiter() == Delimiter::Parenthesis
                        && is_called(&trees, index)
                        && bare_bools(group.stream()) >= 2;
                    self.bool_calls += usize::from(called);
                    if group.delimiter() == Delimiter::Bracket {
                        self.read_attribute(&trees, index, group.stream());
                    }
                    self.read(group.stream(), short_forms);
                }
                _ => {}
            }
        }
    }

    /// Adds the counts of the attribute whose brackets are at `index`.
    ///
    /// It does nothing when those brackets are not an attribute's.
    fn read_attribute(&mut self, trees: &[TokenTree], index: usize, body: TokenStream) {
        let before = |back: usize| index.checked_sub(back).map(|at| &trees[at]);
        let inner = before(1).is_some_and(|tree| is_punct(tree, '!'))
            && before(2).is_some_and(|tree| is_punct(tree, '#'));
        if !inner && !before(1).is_some_and(|tree| is_punct(tree, '#')) {
            return;
        }
        let first = body.clone().into_iter().next();
        if inner && first.is_some_and(|tree| is_ident(&tree, "allow")) {
            self.inner_allows += 1;
        }
        self.read_silenced(body);
    }

    /// Adds the lints an `expect` or `allow` in `body` silences.
    fn read_silenced(&mut self, body: TokenStream) {
        let trees: Vec<TokenTree> = body.into_iter().collect();
        for (index, tree) in trees.iter().enumerate() {
            let TokenTree::Group(group) = tree else {
                continue;
            };
            let silences = index.checked_sub(1).is_some_and(|before| {
                is_ident(&trees[before], "expect") || is_ident(&trees[before], "allow")
            });
            if !silences {
                self.read_silenced(group.stream());
                continue;
            }
            for named in group.stream() {
                let lint = STANDARD_LINTS.iter().find(|lint| is_ident(&named, lint));
                if let Some(lint) = lint {
                    *self.silenced.entry(lint).or_default() += 1;
                }
            }
        }
    }
}

/// Whether the name at `index` comes after a `.` or a `::`.
///
/// Such a name is a field, a method or a path of something else, which this
/// file does not name.
fn follows_a_path(trees: &[TokenTree], index: usize) -> bool {
    let is_before = |back: usize, mark: char| {
        index
            .checked_sub(back)
            .is_some_and(|at| is_punct(&trees[at], mark))
    };
    // A range, `0..end`, has a dot before the name too.
    let after_dot = is_before(1, '.') && !is_before(2, '.');
    after_dot || (is_before(1, ':') && is_before(2, ':'))
}

/// Whether the parentheses at `index` hold the arguments of a call.
///
/// They follow a name that is no keyword, or a turbofish.
fn is_called(trees: &[TokenTree], index: usize) -> bool {
    let Some(before) = index.checked_sub(1) else {
        return false;
    };
    match &trees[before] {
        TokenTree::Ident(name) => !KEYWORDS.contains(&name.to_string().as_str()),
        tree if is_punct(tree, '>') => trees[..before].windows(3).rev().any(|marks| {
            is_punct(&marks[0], ':') && is_punct(&marks[1], ':') && is_punct(&marks[2], '<')
        }),
        _ => false,
    }
}

/// Returns how many of the `arguments` are a bare `true` or `false`.
fn bare_bools(arguments: TokenStream) -> usize {
    let trees: Vec<TokenTree> = arguments.into_iter().collect();
    trees
        .split(|tree| is_punct(tree, ','))
        .filter(|argument| {
            matches!(argument, [only] if is_ident(only, "true") || is_ident(only, "false"))
        })
        .count()
}

/// Whether `tree` is the name `name`.
fn is_ident(tree: &TokenTree, name: &str) -> bool {
    matches!(tree, TokenTree::Ident(ident) if ident == name)
}

/// Whether `tree` is the punctuation mark `mark`.
fn is_punct(tree: &TokenTree, mark: char) -> bool {
    matches!(tree, TokenTree::Punct(punct) if punct.as_char() == mark)
}
