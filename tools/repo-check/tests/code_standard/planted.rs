//! One planted violation per rule: the scan counts it, and passes a near miss.

use crate::comments::CommentCounts;
use crate::pages::PageCounts;
use crate::ratchet::{Rows, differences, parse, refused, render};
use crate::sources::SourceFile;
use crate::{add, code_rows};

/// The path of a planted production file.
const PRODUCTION: &str = "crates/x/src/a.rs";

/// Returns the `(key, count)` rows `rule` has over the planted `files`.
fn found(rule: &str, files: &[(&str, &str)]) -> Vec<(String, usize)> {
    let files = files
        .iter()
        .map(|(path, text)| SourceFile::new(path, text))
        .collect();
    code_rows(files)
        .into_iter()
        .filter(|((name, _), _)| name == rule)
        .map(|((_, key), count)| (key, count))
        .collect()
}

/// Asserts that `rule` counts `count` in `text`, as a production file.
#[track_caller]
fn assert_counts(rule: &str, text: &str, count: usize) {
    let total: usize = found(rule, &[(PRODUCTION, text)])
        .into_iter()
        .map(|(_, count)| count)
        .sum();
    assert_eq!(total, count, "{rule} in {text}");
}

/// Returns `count` lines, each of a function of its own.
fn functions(count: usize) -> String {
    "fn f() {}\n".repeat(count)
}

#[test]
fn a_file_is_long_past_800_lines() {
    assert_counts("long-file", &functions(800), 0);
    assert_counts("long-file", &functions(801), 1);
}

#[test]
fn a_view_is_long_past_300_lines_before_its_tests() {
    let view = "apps/desktop/src/views/x.rs";
    let tested = format!("{}#[cfg(test)]\nmod tests {{}}\n", functions(300));
    assert!(found("long-view", &[(view, &tested)]).is_empty());
    let long = functions(301);
    assert_eq!(found("long-view", &[(view, &long)]).len(), 1);
    assert!(found("long-view", &[(PRODUCTION, &long)]).is_empty());
}

#[test]
fn an_inline_test_module_is_long_past_80_lines() {
    let module = |lines| format!("#[cfg(test)]\nmod tests {{\n{}}}\n", functions(lines));
    assert_counts("inline-tests", &module(78), 0);
    assert_counts("inline-tests", &module(79), 1);
    let test_file = module(200);
    assert!(found("inline-tests", &[("crates/x/tests/a.rs", &test_file)]).is_empty());
}

#[test]
fn a_root_file_declares_no_type() {
    let types = "struct A; enum B {} impl A {} mod inner { union C { a: u8 } }";
    let root = "crates/x/src/lib.rs";
    assert_eq!(found("root-type", &[(root, types)]), [(root.into(), 4)]);
    assert_counts("root-type", types, 0);
    let map = "mod a; pub use a::A; const N: u8 = 1; #[cfg(test)] mod tests { struct T; }";
    assert!(found("root-type", &[(root, map)]).is_empty());
}

#[test]
fn an_import_is_named_but_for_a_prelude() {
    assert_counts("glob-import", "use super::*; use a::{b::*, C};", 2);
    let named = "use super::a; use a::prelude::*; #[cfg(test)] mod tests { use super::*; }";
    assert_counts("glob-import", named, 0);
}

#[test]
fn a_struct_is_wide_past_20_named_fields() {
    let wide = |fields: usize| {
        let fields: Vec<String> = (0..fields).map(|n| format!("f{n}: u8")).collect();
        format!("struct Wide {{ {} }}", fields.join(", "))
    };
    assert_counts("wide-struct", &wide(20), 0);
    assert_counts("wide-struct", &wide(21), 21);
}

#[test]
fn a_module_is_wide_past_20_child_modules() {
    let modules = |count: usize| {
        let modules: Vec<String> = (0..count).map(|n| format!("mod m{n};")).collect();
        modules.concat()
    };
    let tested = format!("{}#[cfg(test)] mod tests;", modules(20));
    assert_counts("wide-module", &tested, 0);
    assert_counts("wide-module", &modules(21), 21);
}

#[test]
fn an_impl_lives_with_its_type_or_with_one_of_its_parts() {
    let whole = (
        "crates/x/src/whole.rs",
        "struct Whole { part: Arc<Mutex<Part>>, handle: Entity<Handle> } impl Whole {}",
    );
    let part = (
        "crates/x/src/part.rs",
        "struct Part { inner: HashMap<String, Inner> } impl Whole {}",
    );
    let inner = ("crates/x/src/inner.rs", "enum Inner { A } impl Whole {}");
    let of_a_trait = ("crates/x/src/shown.rs", "impl Display for Whole {}");
    let legal = [whole, part, inner, of_a_trait];
    assert!(found("foreign-impl", &legal).is_empty());

    let elsewhere = ("crates/x/src/elsewhere.rs", "impl Whole {}");
    let handle = (
        "crates/x/src/handle.rs",
        "struct Handle { a: u8 } impl Whole {}",
    );
    let foreign = found("foreign-impl", &[whole, elsewhere, handle]);
    assert_eq!(foreign, [("crates/x::Whole".into(), 2)]);
}

#[test]
fn file_and_type_names_are_unique_in_a_package() {
    let files = [
        ("crates/x/src/a/row.rs", "struct Row;"),
        ("crates/x/src/b/row.rs", "enum Row {}"),
        ("crates/x/src/a/mod.rs", ""),
        ("crates/x/src/b/mod.rs", "#[cfg(test)] struct Row;"),
        ("crates/y/src/row.rs", "struct Row;"),
    ];
    let names = found("duplicate-file-name", &files);
    assert_eq!(names, [("crates/x::row.rs".into(), 2)]);
    let types = found("duplicate-type-name", &files);
    assert_eq!(types, [("crates/x::Row".into(), 2)]);
}

#[test]
fn a_name_says_what_the_thing_is_or_does() {
    let vague = "struct JobInfo; trait Base {} mod utils {} fn handle() {} \
                 impl A { fn do_it() {} fn load_inner() {} }";
    assert_counts("vague-name", vague, 6);
    assert_eq!(
        found("vague-name", &[("crates/x/src/helpers.rs", "")]).len(),
        1
    );
    assert_counts(
        "vague-name",
        "struct Information; fn handled() {} fn redo() {}",
        0,
    );
    assert_counts("vague-name", "#[cfg(test)] mod tests { fn handle() {} }", 0);
}

#[test]
fn a_name_is_written_in_full() {
    assert_counts("short-name", "fn f(ws: u8) { g!(ws); }", 2);
    assert_counts("short-name", "fn f(r#res: u8) { 0..res; }", 2);
    assert_counts("short-name", "fn f() { a.res; b::res; \"ws\"; }", 0);
    let test = [("crates/x/tests/a.rs", "fn f(ws: u8) {}")];
    assert_eq!(found("short-name", &test).len(), 1);
}

#[test]
fn a_call_passes_one_bare_bool() {
    assert_counts(
        "bool-literals",
        "fn f() { g(true, 1, false); a.h::<u8>(true, true); }",
        2,
    );
    assert_counts(
        "bool-literals",
        "fn f() { g(true, 1); (true, false); h!(true, true); }",
        0,
    );
}

#[test]
fn an_error_is_not_text() {
    let text = "fn f() -> Result<u8, String> { Ok::<_, &str>(1); } \
                type Shown = Result<(), Box<str>>; struct A { a: Result<u8, Cow<'static, str>> }";
    assert_counts("string-error", text, 4);
    assert_counts("string-error", "fn f() -> Result<String, Error> {}", 0);
}

#[test]
fn an_error_is_not_made_text_on_its_way_up() {
    let text = "fn f() { a.map_err(|e| e.to_string()); a.map_err(|e| format!(\"{e}\")); \
                a.map_err(ToString::to_string); a.map_err(|e| { format!(\"{e}\") }); }";
    assert_counts("stringified-error", text, 4);
    let typed = "fn f() { a.map_err(Error::Io); a.map_err(|e| Error::Named(e.to_string())); }";
    assert_counts("stringified-error", typed, 0);
}

#[test]
fn a_silenced_limit_is_counted() {
    assert_counts("inner-allow", "#![allow(dead_code)]", 1);
    assert_counts(
        "inner-allow",
        "#![expect(dead_code)] #[allow(unused)] fn f() {}",
        0,
    );
    let expected = "#[expect(clippy::too_many_lines, reason = \"\")] fn f() {}";
    assert_counts("expect-too_many_lines", expected, 1);
    let nested = "#[cfg_attr(test, allow(clippy::wildcard_imports))] fn f() {}";
    assert_counts("expect-wildcard_imports", nested, 1);
    let other = "#[expect(clippy::panic, reason = \"too_many_lines\")] fn f() {}";
    assert_counts("expect-too_many_lines", other, 0);
}

#[test]
fn a_comment_names_no_ticket() {
    assert_counts("ticket-number", "/// Guards #388.\nfn f() {} // and #12", 2);
    assert_counts("ticket-number", "/* #45 */ fn f() {}", 1);
    let quoted = "/// The colour `#388`, and #12345.\nfn f() { \"#388\"; }";
    assert_counts("ticket-number", quoted, 0);
}

#[test]
fn a_comment_or_a_page_names_no_past_review() {
    assert_counts("history-word", "// The reviewer asked for it.", 1);
    assert_counts(
        "history-word",
        "// The diff is read in review: a preview.",
        0,
    );
    assert_eq!(PageCounts::of("What the review found.\n").history_words, 1);
}

/// Returns `count` words and a full stop.
fn words(count: usize) -> String {
    format!("{}.", vec!["Word"; count].join(" "))
}

#[test]
fn a_sentence_is_long_past_30_words() {
    let long_sentences = |text: &str| CommentCounts::of(text).long_sentences;
    assert_eq!(
        long_sentences(&format!("// {}\n// {}", words(30), words(30))),
        0
    );
    assert_eq!(long_sentences(&format!("// {}", words(31))), 1);
    let half = "word ".repeat(16);
    assert_eq!(long_sentences(&format!("// {half}\n// {half}")), 1);
    assert_eq!(long_sentences(&format!("// - {half}\n// - {half}")), 0);
    assert_eq!(long_sentences(&format!("// {half}\n//\n// {half}")), 0);
    assert_eq!(
        long_sentences(&format!("// ```\n// {}\n// ```", words(31))),
        0
    );
    assert_eq!(long_sentences(&format!("let x = 1; // {}", words(31))), 0);
}

#[test]
fn a_page_is_cut_into_sentences_and_cells() {
    let page = format!("# Title\n{}\n\n| {} |\n", words(31), words(61));
    let counts = PageCounts::of(&page);
    assert_eq!((counts.long_sentences, counts.long_cells), (1, 1));
    let fits = format!(
        "```\n{}\n```\n<p {}\n| {} |\n",
        words(31),
        words(31),
        words(60)
    );
    assert_eq!(PageCounts::of(&fits), PageCounts::default());
}

#[test]
fn a_summary_is_one_sentence_of_15_words() {
    let counts = |text: &str| {
        let counts = CommentCounts::of(text);
        (counts.long_summaries, counts.run_on_summaries)
    };
    assert_eq!(counts(&format!("/// {}\nstruct A;", words(15))), (0, 0));
    assert_eq!(counts(&format!("/// {}\nstruct A;", words(16))), (1, 0));
    assert_eq!(counts("/// One. Two.\nstruct A;"), (0, 1));
    assert_eq!(
        counts("/// One.\n/// [`Two`] is a link.\nstruct A;"),
        (0, 1)
    );
    assert_eq!(counts("/// One.\n///\n/// Two. Three.\nstruct A;"), (0, 0));
    assert_eq!(counts("/// - a case\nstruct A;"), (1, 0));
    assert_eq!(counts("//! # Heading\n"), (1, 0));
}

#[test]
fn a_function_summary_opens_with_a_verb() {
    let verbless = |text: &str| CommentCounts::of(text).verbless_summaries;
    for summary in [
        "Return it.",
        "The word.",
        "`text` quoted.",
        "Words of it.",
        "Pass it.",
    ] {
        assert_eq!(
            verbless(&format!("/// {summary}\npub(crate) fn f() {{}}")),
            1
        );
    }
    for summary in ["Returns it.", "Whether it runs.", "Draws, then waits."] {
        assert_eq!(
            verbless(&format!("/// {summary}\n#[inline]\nfn f() {{}}")),
            0
        );
    }
    assert_eq!(verbless("/// The word.\nstruct A;"), 0);
    assert_eq!(verbless("/// The check.\ntype Check = fn() -> bool;"), 0);
}

#[test]
fn a_sentence_names_its_subject() {
    let compressed = |text: &str| CommentCounts::of(text).compressed_sentences;
    assert_eq!(compressed("// That is the folder."), 1);
    assert_eq!(compressed("// - It is when the path goes up."), 1);
    assert_eq!(compressed("// Splits it. [`split`] a host."), 1);
    assert_eq!(compressed("// The same finding is that one."), 1);
    assert_eq!(
        compressed("// [`split`] cuts a line for a host with no drives."),
        0
    );
    assert_eq!(compressed("// [`split`]: crate::split"), 0);
    assert_eq!(compressed("// That folder is the one it starts in."), 0);
}

#[test]
fn a_baseline_is_read_back_and_its_differences_named() {
    let mut baseline = Rows::new();
    add(&mut baseline, "rule", "a", 2);
    add(&mut baseline, "rule", "b", 1);
    let text = render(&baseline);
    assert_eq!(text, "rule\ta\t2\nrule\tb\t1\n");
    assert_eq!(parse(&text), Ok(baseline.clone()));
    assert_eq!(parse("rule\ta"), Err("rule\ta"));
    assert!(differences(&baseline, &baseline).is_empty());

    let mut observed = Rows::new();
    add(&mut observed, "rule", "a", 3);
    add(&mut observed, "rule", "none", 0);
    let named = differences(&baseline, &observed);
    assert_eq!(named.len(), 2);
    assert!(named[0].contains("grew") && named[1].contains("shrank"));
    assert_eq!(refused(&observed).len(), 1, "no list names the rule");
}
