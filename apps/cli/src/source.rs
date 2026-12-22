//! Parsing of the `<source>` argument.
//!
//! * `stdio:<command> [args...]`, split the way a shell splits a command line,
//!   so the label `coco` prints for a stdio server reads back as the same
//!   server. Quotes group, a backslash escapes, and nothing is expanded
//!   (`mcp_core::split_command_line`).
//! * the bare word `stdio` with the command after `--`, whose words are taken
//!   as they are: `coco snapshot stdio -- some-server --verbose`
//! * `http://…` / `https://…`
//! * a path to a snapshot JSON file (produced by `coco snapshot --out`)
//! * `saved:<name>` — the latest snapshot stored for that server with `--db`;
//!   `saved:<name>~1` is the one before it, and so on

use std::collections::BTreeMap;
use std::path::PathBuf;

use mcp_core::{AuthRef, ServerSpec, Snapshot, UnfinishedCommandLine};

use crate::failure::Failure;

/// Where a command reads its data from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Source {
    /// A live server.
    Server(ServerSpec),
    /// A snapshot saved earlier.
    File(PathBuf),
    /// A snapshot stored in the database: `back` steps before the latest.
    Saved {
        /// Server name as saved.
        name: String,
        /// 0 = latest, 1 = the one before, …
        back: usize,
    },
}

/// Why the text of a source names none.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SourceError {
    /// The command after `stdio:` does not end.
    #[error("`{text}`: {reason}")]
    CommandLine {
        /// The whole source.
        text: String,
        /// What is wrong with the command line.
        reason: UnfinishedCommandLine,
    },
    /// The number after `~` is too large.
    #[error("`{text}`: bad offset: {reason}")]
    Offset {
        /// The whole source.
        text: String,
        /// What is wrong with the number.
        reason: std::num::ParseIntError,
    },
    /// Nothing follows `saved:`.
    #[error("`{0}`: saved source needs a server name")]
    NoServerName(String),
    /// A `--header` has no separator.
    #[error("header `{0}` must be `Name: value`")]
    Header(String),
    /// No command follows `stdio`.
    #[error("stdio source needs a command")]
    NoCommand,
    /// The text is no kind of source.
    #[error(
        "`{0}` is not a source: use `stdio:<command>`, `stdio -- <command> [args]`, an http(s) URL, a snapshot file, or `saved:<name>`"
    )]
    Unknown(String),
}

/// Parses `source`, with what else the command line said about it.
///
/// `trailing` (the words after `--`) is appended to a stdio command. `headers`
/// (`Name: value` or `Name=value`) go to an HTTP spec.
pub(crate) fn parse(
    source: &str,
    trailing: &[String],
    headers: &[String],
) -> Result<Source, SourceError> {
    if let Some(rest) = source.strip_prefix("stdio:") {
        let words =
            mcp_core::split_command_line(rest).map_err(|reason| SourceError::CommandLine {
                text: source.to_owned(),
                reason,
            })?;
        return stdio(words, trailing);
    }
    if source == "stdio" {
        return stdio(Vec::new(), trailing);
    }
    if let Some(rest) = source.strip_prefix("saved:") {
        let (name, back) = match rest.rsplit_once('~') {
            Some((name, n))
                if !n.is_empty() && n.chars().all(|character| character.is_ascii_digit()) =>
            {
                (
                    name,
                    n.parse::<usize>().map_err(|reason| SourceError::Offset {
                        text: source.to_owned(),
                        reason,
                    })?,
                )
            }
            _ => (rest, 0),
        };
        if name.is_empty() {
            return Err(SourceError::NoServerName(source.to_owned()));
        }
        return Ok(Source::Saved {
            name: name.to_owned(),
            back,
        });
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        let mut map = BTreeMap::new();
        for header in headers {
            let (name, value) = header
                .split_once(':')
                .or_else(|| header.split_once('='))
                .ok_or_else(|| SourceError::Header(header.clone()))?;
            map.insert(name.trim().to_owned(), value.trim().to_owned());
        }
        return Ok(Source::Server(ServerSpec::Http {
            url: source.to_owned(),
            headers: map,
            auth: AuthRef::None,
        }));
    }
    let path = PathBuf::from(source);
    if path.is_file() {
        return Ok(Source::File(path));
    }
    Err(SourceError::Unknown(source.to_owned()))
}

fn stdio(mut words: Vec<String>, trailing: &[String]) -> Result<Source, SourceError> {
    words.extend(trailing.iter().cloned());
    let mut iter = words.into_iter();
    let command = iter.next().ok_or(SourceError::NoCommand)?;
    Ok(Source::Server(ServerSpec::Stdio {
        command,
        args: iter.collect(),
        env: BTreeMap::new(),
        cwd: None,
    }))
}

/// Loads a snapshot file.
pub(crate) fn load_snapshot(path: &std::path::Path) -> Result<Snapshot, Failure> {
    let text = std::fs::read_to_string(path).map_err(|source| Failure::File {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|source| Failure::NotASnapshot {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests;
