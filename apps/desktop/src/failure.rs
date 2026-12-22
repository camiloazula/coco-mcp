//! Why work the app does behind the window failed.

use std::path::PathBuf;

use crate::persistence::Unsaved;

/// Why work off the GPUI thread did not do what it was for.
///
/// The model shows its text: in the status bar, or beside what was asked.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    /// The database refused or failed.
    #[error(transparent)]
    Store(#[from] mcp_store::Error),
    /// The keyring refused or failed.
    #[error(transparent)]
    Secret(#[from] mcp_auth::SecretError),
    /// The stored credentials could not be reached.
    #[error(transparent)]
    Credentials(#[from] mcp_auth::Error),
    /// A server was not saved.
    #[error(transparent)]
    Server(#[from] Unsaved),
    /// The server is not listed any more.
    #[error("no such server")]
    NoServer,
    /// There is no database this session, for the reason given.
    #[error("not saved: {0}")]
    NoDatabase(String),
    /// A stored snapshot was deleted before it was read.
    #[error("snapshot {0} is no longer stored")]
    SnapshotGone(String),
    /// The named work stopped, as a panic does.
    #[error("{0} task failed")]
    Task(&'static str),
}

/// Why the app has no database.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NoDatabase {
    /// The file is there, or could be, and does not open.
    #[error("cannot open {}: {source}", path.display())]
    Unopened {
        /// Where the database belongs.
        path: PathBuf,
        /// What the store said.
        source: mcp_store::Error,
    },
    /// The system names no folder for the app's data.
    #[error("no data directory for this user")]
    NoDirectory,
}
