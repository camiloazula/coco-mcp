//! Why a command failed.
//!
//! The text of each failure is what the person reads.

use std::path::PathBuf;

use crate::source::SourceError;

/// Why a command stopped without doing what it was asked.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    /// The database of `--db` failed.
    #[error(transparent)]
    Store(#[from] mcp_store::Error),
    /// The server failed, or could not be reached.
    #[error(transparent)]
    Server(#[from] mcp_core::Error),
    /// The server could not be authorized with.
    #[error(transparent)]
    Authorization(#[from] mcp_auth::Error),
    /// A token of an imported server was not stored.
    #[error("keyring: {0}")]
    Keyring(#[from] mcp_auth::SecretError),
    /// A client's configuration names no servers.
    #[error(transparent)]
    Config(#[from] mcp_exchange::ConfigError),
    /// The source is not one.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// A value could not be written as JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// The help could not be printed.
    #[error(transparent)]
    Print(#[from] std::io::Error),
    /// The database of `--db` did not open.
    #[error("--db {}: {source}", path.display())]
    Database {
        /// Where it was looked for.
        path: PathBuf,
        /// What the store said.
        source: mcp_store::Error,
    },
    /// A file or a folder could not be read or written.
    #[error("{}: {source}", path.display())]
    File {
        /// Which one.
        path: PathBuf,
        /// What the system said.
        source: std::io::Error,
    },
    /// The file is something else than a snapshot.
    #[error("{}: not a snapshot: {source}", path.display())]
    NotASnapshot {
        /// Which file.
        path: PathBuf,
        /// Where the JSON stopped fitting.
        source: serde_json::Error,
    },
    /// The command works on a database and was given none.
    #[error("{command} needs --db <path>")]
    NoDatabase {
        /// The name of the command.
        command: &'static str,
    },
    /// The source is in a database and none was given.
    #[error("`saved:` sources need --db <path>")]
    SavedNeedsDatabase,
    /// No server is saved under the name.
    #[error("no server named `{0}`")]
    UnknownServer(String),
    /// The name is the command line of more than one server.
    #[error(
        "`{name}` is the command line of {count} saved servers ({names}); use one of their names"
    )]
    AmbiguousServer {
        /// What was typed.
        name: String,
        /// How many servers it fits.
        count: usize,
        /// Their names, each quoted, with commas between.
        names: String,
    },
    /// The server has fewer snapshots than were asked for.
    #[error("`{name}` has {stored} stored snapshot(s), none at offset ~{back}")]
    NoSuchSnapshot {
        /// The server.
        name: String,
        /// How many snapshots it has.
        stored: usize,
        /// How many before the latest were asked for.
        back: usize,
    },
    /// The snapshot was deleted between listing and reading it.
    #[error("snapshot {0} vanished")]
    SnapshotGone(String),
    /// The command asks a server and the source is a snapshot.
    #[error("this command needs a live server, not a snapshot")]
    NotLive,
    /// The value of `--args` is not JSON.
    #[error("--args: {0}")]
    ArgumentsNotJson(serde_json::Error),
    /// The value of `--args` is JSON, but no object.
    #[error("--args must be a JSON object")]
    ArgumentsNotAnObject,
    /// The value of `--protocol` is not a mode.
    #[error("--protocol: unknown mode `{0}`")]
    UnknownProtocol(String),
    /// The variable of `--bearer-env` is not set.
    #[error("--bearer-env: `{0}` is not set")]
    NoToken(String),
    /// The formats of `--format` write no file.
    #[error("--format names no file to write")]
    NoFormat,
    /// The request was sent and failed.
    #[error("{asked} `{name}`: {source}")]
    Request {
        /// What was asked for: `call`, `read` or `prompt`.
        asked: &'static str,
        /// The tool, resource or prompt.
        name: String,
        /// How it failed.
        source: Box<mcp_core::Error>,
    },
}
