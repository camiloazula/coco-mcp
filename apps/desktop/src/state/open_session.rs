//! Opening a session with a server, away from the GPUI thread.

use std::time::Duration;

use mcp_auth::{OAuthOptions, SecretStore};
use mcp_core::transport::TransportOptions;
use mcp_core::{EventSink, Root, ServerSpec, Session, SessionOptions, Snapshot};
use mcp_store::{ServerRecord, Store};

use super::requests::roots_setting;
use crate::persistence::compare_and_store;

/// What a session is opened with.
pub(super) struct Opening {
    pub(super) record: ServerRecord,
    pub(super) sink: EventSink,
    pub(super) keepalive: Option<Duration>,
    pub(super) oauth: OAuthOptions,
    pub(super) secrets: std::sync::Arc<dyn SecretStore>,
    pub(super) store: Option<Store>,
}

/// A session just opened, with what the server declared.
pub(super) struct Opened {
    pub(super) session: Session,
    pub(super) snapshot: Snapshot,
    /// What the database made of it; `None` without a database.
    pub(super) stored: Option<Stored>,
}

/// Why the roots offered last time were not read.
#[derive(Debug, thiserror::Error)]
pub(super) enum RootsUnread {
    /// The database failed.
    #[error(transparent)]
    Store(#[from] mcp_store::Error),
    /// The work on the database stopped.
    #[error("connect task: {0}")]
    Stopped(tokio::task::JoinError),
}

/// What the database made of a connection.
pub(super) struct Stored {
    /// What changed since the snapshot stored last.
    pub(super) diff: Option<mcp_diff::SnapshotDiff>,
    /// Why the new snapshot was not stored, when it was not.
    pub(super) snapshot_error: Option<String>,
    /// The roots offered to the server last time.
    pub(super) roots: Result<Option<Vec<Root>>, RootsUnread>,
}

/// Opens the session, reads what the server declares, and stores it.
pub(super) async fn open_session(opening: Opening) -> Result<Opened, mcp_core::Error> {
    let record = opening.record;
    let transport = match &record.spec {
        // What fails here is getting the credentials, before the
        // server is asked: not a server that could not be reached.
        ServerSpec::Http { url, auth, .. } => {
            mcp_auth::resolve(auth, url, opening.secrets, &opening.oauth)
                .await
                .map_err(|error| mcp_core::Error::Credentials(error.to_string()))?
        }
        ServerSpec::Stdio { .. } => TransportOptions::default(),
    };
    let options = SessionOptions {
        policy: record.policy,
        protocol: record.protocol,
        sink: Some(opening.sink),
        transport,
        keepalive: opening.keepalive,
        ..SessionOptions::default()
    };
    let session = Session::connect(record.spec, options).await?;
    let snapshot = session.snapshot().await?;
    let stored = match opening.store {
        Some(store) => Some(store_connection(store, record.id, snapshot.clone()).await),
        None => None,
    };
    Ok(Opened {
        session,
        snapshot,
        stored,
    })
}

/// Compares `snapshot` with the stored one, stores it, and reads the roots.
///
/// This is blocking database work. It finishes before the server shows as
/// connected.
async fn store_connection(store: Store, server_id: String, snapshot: Snapshot) -> Stored {
    let stored = tokio::task::spawn_blocking(move || {
        let (diff, snapshot_error) = compare_and_store(&store, &server_id, &snapshot);
        Stored {
            diff,
            snapshot_error,
            roots: store
                .get_setting::<Vec<Root>>(&roots_setting(&server_id))
                .map_err(RootsUnread::from),
        }
    })
    .await;
    stored.unwrap_or_else(|error| {
        let failure = RootsUnread::Stopped(error);
        Stored {
            diff: None,
            snapshot_error: Some(failure.to_string()),
            roots: Err(failure),
        }
    })
}
