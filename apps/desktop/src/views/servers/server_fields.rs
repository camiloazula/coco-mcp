//! The server form's text and the values it stands for.
//!
//! They are the command line, the working directory, and `KEY=value` lines for
//! environment and headers. Plain functions, so the form's round trip is tested
//! without a window.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mcp_exchange::UnfinishedCommandLine;

/// Why the text of a field stands for no value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum FieldError {
    /// The command line has no words.
    #[error("Command is required")]
    NoCommand,
    /// The command line does not end.
    #[error(transparent)]
    CommandLine(#[from] UnfinishedCommandLine),
    /// A line of the environment or the headers has no separator.
    #[error("`{line}` must be `KEY{separator}value`")]
    Pair {
        /// The line as typed.
        line: String,
        /// What stands between a key and its value.
        separator: char,
    },
    /// The URL is empty.
    #[error("URL is required")]
    NoUrl,
    /// The token is empty.
    #[error("Token is required for bearer auth")]
    NoToken,
    /// The stored token is still on its way from the keyring.
    #[error("Reading the stored token…")]
    ReadingToken,
}

/// A stored value and the text a form field was prefilled with to show it.
///
/// Text cannot show every value as it is: an input rewrites some characters,
/// and the quoting a line is shown with need not be the one it was typed
/// with. A field the user did not touch therefore gives back the stored
/// value, so saving an unedited server changes nothing.
#[derive(Debug, Clone)]
pub(super) struct KeptText<T> {
    text: String,
    value: T,
}

impl<T: Clone> KeptText<T> {
    /// Returns `value`, shown in its field as `text`.
    ///
    /// `text` is read back from the input, so any rewrite the input made is
    /// part of it.
    pub(super) fn new(text: impl Into<String>, value: T) -> Self {
        Self {
            text: text.into(),
            value,
        }
    }
}

/// Returns the kept value while `current` is still the prefilled text.
///
/// Otherwise it returns what `parse` makes of `current`.
pub(super) fn resolve<T: Clone>(
    kept: Option<&KeptText<T>>,
    current: &str,
    parse: impl FnOnce(&str) -> Result<T, FieldError>,
) -> Result<T, FieldError> {
    match kept {
        Some(kept) if kept.text == current => Ok(kept.value.clone()),
        _ => parse(current),
    }
}

/// Returns the program and its arguments from a typed command line.
///
/// It is split the way a POSIX shell would split it.
pub(super) fn parse_command(text: &str) -> Result<(String, Vec<String>), FieldError> {
    let mut words = mcp_exchange::split_command_line(text)?.into_iter();
    let command = words.next().ok_or(FieldError::NoCommand)?;
    Ok((command, words.collect()))
}

/// Returns a typed working directory; empty means the app's own.
pub(super) fn parse_cwd(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// Returns one `KEY<sep> value` line per entry, as a stored map is shown.
///
/// Parsed back by [`parse_pairs`] only while no value holds a line break or
/// surrounding spaces, so an untouched field keeps its map through
/// [`KeptText`].
pub(super) fn join_pairs(map: &BTreeMap<String, String>, sep: char) -> String {
    map.iter()
        .map(|(key, value)| match sep {
            ':' => format!("{key}: {value}"),
            _ => format!("{key}{sep}{value}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns the pairs of typed `KEY<sep>value` lines.
///
/// The text is split by line and at each line's first separator. Blank lines
/// are skipped, and keys and values trimmed. A value with a line break or
/// surrounding spaces cannot be typed; a stored one survives only through
/// [`KeptText`].
pub(super) fn parse_pairs(text: &str, sep: char) -> Result<BTreeMap<String, String>, FieldError> {
    let mut map = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (key, value) = line.split_once(sep).ok_or_else(|| FieldError::Pair {
            line: line.to_owned(),
            separator: sep,
        })?;
        map.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    Ok(map)
}

#[cfg(test)]
mod tests;
