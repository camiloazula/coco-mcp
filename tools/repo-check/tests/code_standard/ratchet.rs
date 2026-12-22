//! The baseline: one `rule<TAB>key<TAB>count` row per key, sorted.
//!
//! It also says what to tell a contributor when the code no longer matches.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The counts, by rule and key.
pub(crate) type Rows = BTreeMap<(String, String), usize>;

/// The environment variable that, set to `1`, rewrites the baseline.
pub(crate) const BLESS: &str = "UPDATE_CODE_STANDARD";

/// The rules whose rows must equal the baseline, so that they only go down.
///
/// Every rule is a limit today. A new rule that the code does not meet yet
/// starts here, and the pull request that empties its rows moves it to
/// [`LIMITS`].
pub(crate) const RATCHETS: &[&str] = &[];

/// The rules held at zero, but for the rows [`KEPT`] names.
pub(crate) const LIMITS: &[&str] = &[
    "bool-literals",
    "compressed-sentence",
    "duplicate-file-name",
    "duplicate-type-name",
    "expect-cognitive_complexity",
    "expect-fn_params_excessive_bools",
    "expect-many_single_char_names",
    "expect-min_ident_chars",
    "expect-too_many_arguments",
    "expect-too_many_lines",
    "expect-wildcard_imports",
    "foreign-impl",
    "glob-import",
    "history-word",
    "inline-tests",
    "inner-allow",
    "long-cell",
    "long-file",
    "long-page-sentence",
    "long-sentence",
    "long-summary",
    "long-view",
    "root-type",
    "run-on-summary",
    "short-name",
    "string-error",
    "stringified-error",
    "summary-verb",
    "ticket-number",
    "vague-name",
    "wide-module",
    "wide-struct",
];

/// The rows of a limit kept on purpose: the rule, the key and the count.
///
/// The comment beside a row says why it stays. It cannot grow.
pub(crate) const KEPT: &[(&str, &str, usize)] = &[
    // The contribution clause of the two licences, in its standard words.
    ("long-page-sentence", "README.md", 1),
    // `PackageManager` is what npm, pnpm, Yarn and Bun are called.
    ("vague-name", "crates/coco-update/src/channel.rs", 1),
    // `ClientInfo` is the MCP protocol's name for that object, `clientInfo`.
    ("vague-name", "crates/mcp-gateway/src/observe.rs", 1),
];

/// Whether [`KEPT`] names the row at exactly `count`.
fn is_kept(rule: &str, key: &str, count: usize) -> bool {
    KEPT.contains(&(rule, key, count))
}

/// Returns the rows of `text`, or the line that is not a row.
pub(crate) fn parse(text: &str) -> Result<Rows, &str> {
    text.lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let row = (fields.next(), fields.next(), fields.next(), fields.next());
            let (Some(rule), Some(key), Some(count), None) = row else {
                return Err(line);
            };
            let count = count.parse().map_err(|_| line)?;
            Ok(((rule.to_owned(), key.to_owned()), count))
        })
        .collect()
}

/// Returns the baseline file for `rows`.
pub(crate) fn render(rows: &Rows) -> String {
    let mut text = String::new();
    for ((rule, key), count) in rows {
        let _ = writeln!(text, "{rule}\t{key}\t{count}");
    }
    text
}

/// Returns the rows that no baseline may hold, each with what is wrong.
///
/// They are the rows of a rule no list names, and those of a limit that
/// [`KEPT`] does not keep at their count.
pub(crate) fn refused(rows: &Rows) -> Vec<String> {
    rows.iter()
        .filter_map(|((rule, key), count)| {
            if LIMITS.contains(&rule.as_str()) {
                let kept = is_kept(rule, key, *count);
                (!kept).then(|| format!("{rule}\t{key}\t{count}: this rule is a limit, held at 0"))
            } else if RATCHETS.contains(&rule.as_str()) {
                None
            } else {
                Some(format!(
                    "{rule}\t{key}\t{count}: no list of ratchet.rs names this rule"
                ))
            }
        })
        .collect()
}

/// Returns the rows of [`KEPT`] that `rows` does not hold at their count.
pub(crate) fn stale_kept(rows: &Rows) -> Vec<String> {
    KEPT.iter()
        .filter(|(rule, key, count)| {
            rows.get(&((*rule).to_owned(), (*key).to_owned())) != Some(count)
        })
        .map(|(rule, key, count)| format!("{rule}\t{key}\t{count}"))
        .collect()
}

/// Returns each row on which `baseline` and the `observed` counts differ.
pub(crate) fn differences(baseline: &Rows, observed: &Rows) -> Vec<String> {
    let mut keys: Vec<_> = baseline.keys().chain(observed.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|row| {
            let was = baseline.get(row).copied().unwrap_or(0);
            let now = observed.get(row).copied().unwrap_or(0);
            let advice = match now.cmp(&was) {
                std::cmp::Ordering::Equal => return None,
                std::cmp::Ordering::Greater => "grew: fix the code",
                std::cmp::Ordering::Less => "shrank: lower the row",
            };
            Some(format!("{}\t{}\t{was} to {now}, {advice}", row.0, row.1))
        })
        .collect()
}
