//! Parsing of the `<source>` argument.
//!
//! * `stdio:<command> [args...]`, split the way a shell splits a command line
//!   (`mcp_core::split_command_line`: quotes group, a backslash escapes,
//!   nothing is expanded), so the label `coco` prints for a stdio server
//!   reads back as the same server
//! * the bare word `stdio` with the command after `--`, whose words are taken
//!   as they are: `coco snapshot stdio -- some-server --verbose`
//! * `http://…` / `https://…`
//! * a path to a snapshot JSON file (produced by `coco snapshot --out`)
//! * `saved:<name>` — the latest snapshot stored for that server with `--db`;
//!   `saved:<name>~1` is the one before it, and so on

use std::collections::BTreeMap;
use std::path::PathBuf;

use mcp_core::{AuthRef, ServerSpec, Snapshot};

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

/// Parse `source`, appending `trailing` (the words after `--`) to a stdio
/// command and `headers` (`Name: value` or `Name=value`) to an HTTP spec.
pub(crate) fn parse(
    source: &str,
    trailing: &[String],
    headers: &[String],
) -> Result<Source, String> {
    if let Some(rest) = source.strip_prefix("stdio:") {
        let words =
            mcp_core::split_command_line(rest).map_err(|error| format!("`{source}`: {error}"))?;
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
                    n.parse::<usize>()
                        .map_err(|error| format!("`{source}`: bad offset: {error}"))?,
                )
            }
            _ => (rest, 0),
        };
        if name.is_empty() {
            return Err(format!("`{source}`: saved source needs a server name"));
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
                .ok_or_else(|| format!("header `{header}` must be `Name: value`"))?;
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
    Err(format!(
        "`{source}` is not a source: use `stdio:<command>`, `stdio -- <command> [args]`, an http(s) URL, a snapshot file, or `saved:<name>`"
    ))
}

fn stdio(mut words: Vec<String>, trailing: &[String]) -> Result<Source, String> {
    words.extend(trailing.iter().cloned());
    let mut iter = words.into_iter();
    let command = iter
        .next()
        .ok_or_else(|| "stdio source needs a command".to_string())?;
    Ok(Source::Server(ServerSpec::Stdio {
        command,
        args: iter.collect(),
        env: BTreeMap::new(),
        cwd: None,
    }))
}

/// Load a snapshot file.
pub(crate) fn load_snapshot(path: &std::path::Path) -> Result<Snapshot, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text)
        .map_err(|error| format!("{}: not a snapshot: {error}", path.display()))
}

#[cfg(test)]
mod tests;
