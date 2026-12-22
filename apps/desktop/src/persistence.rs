//! Whether what the user changes reaches the database and the keyring.
//!
//! A failed write is never only a log line. The outcome lives on the model as
//! [`Persistence`] and the status bar shows it, so a server that looks saved is
//! saved.

use std::collections::HashSet;
use std::fmt::Display;

use futures::channel::oneshot;
use gpui_kit::Context;
use mcp_auth::SecretStore;
use mcp_core::{ServerRequestPolicy, ServerSpec, Snapshot};
use mcp_store::{CallRecord, ServerRecord, Store};

use crate::failure::Failure;
use crate::state::{AppState, MAX_HISTORY, demo_record, keyring_id};

/// Resolves once a server has been saved, or with the reason it was not.
pub type Saving = oneshot::Receiver<Result<(), Failure>>;

/// Returns a [`Saving`] that is already refused.
pub(crate) fn refused(reason: Failure) -> Saving {
    let (done, saving) = oneshot::channel();
    let _ = done.send(Err(reason));
    saving
}

/// Where the model's changes go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Persistence {
    /// Every write so far reached the database.
    Saved,
    /// No database on purpose (demo data, tests).
    ///
    /// Nothing to report.
    Memory,
    /// The app wanted a database and could not open one.
    ///
    /// Nothing is saved this session, so adding, editing and importing servers
    /// are refused.
    Unavailable(String),
    /// The database is open but a write failed.
    ///
    /// Kept for the session and naming the last failure; later writes still
    /// try.
    Failed(String),
}

impl Persistence {
    /// Status bar text, when there is something to report.
    pub fn note(&self) -> Option<String> {
        match self {
            Self::Unavailable(reason) => Some(format!("not saving · {reason}")),
            Self::Failed(reason) => Some(reason.clone()),
            Self::Saved | Self::Memory => None,
        }
    }
}

impl AppState {
    /// Passes `result` through, remembering a failure as
    /// [`Persistence::Failed`].
    ///
    /// `what` says what was lost, e.g. "call to `add` was not recorded".
    pub(crate) fn note_write<T, E: Display>(
        &mut self,
        what: &str,
        result: Result<T, E>,
    ) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.note_failure(what, error);
                None
            }
        }
    }

    /// Remembers a failed write.
    ///
    /// An unavailable database stays the headline: it already says that nothing
    /// is saved.
    pub(crate) fn note_failure(&mut self, what: &str, error: impl Display) {
        tracing::warn!("{what}: {error}");
        if !matches!(self.persistence, Persistence::Unavailable(_)) {
            self.persistence = Persistence::Failed(format!("{what}: {error}"));
        }
    }

    /// Returns the store a change must be written to before the model shows it.
    ///
    /// `Ok(None)` stands for a model kept in memory on purpose. An error means
    /// the database could not be opened, so nothing pretends to be saved.
    pub(crate) fn writable_store(&self) -> Result<Option<Store>, Failure> {
        match &self.persistence {
            Persistence::Unavailable(reason) => Err(Failure::NoDatabase(reason.clone())),
            Persistence::Memory => Ok(None),
            Persistence::Saved | Persistence::Failed(_) => Ok(self.store.clone()),
        }
    }

    /// Runs blocking database or keyring `work`, then hands its result to
    /// `done`.
    ///
    /// The work runs on the runtime's blocking pool, and `done` on the model. A
    /// model without a bridge (demos, tests) runs both in place. `done`
    /// receives `None` when the work panicked.
    pub(crate) fn in_background<R: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> R + Send + 'static,
        done: impl FnOnce(&mut Self, Option<R>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        match self.bridge.clone() {
            Some(bridge) => {
                let task = bridge.run_blocking(work);
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |state, cx| done(state, result, cx));
                })
                .detach();
            }
            None => done(self, Some(work()), cx),
        }
    }
}

/// Compares `snapshot` with the last one stored for `server_id`, and stores it.
///
/// It is stored when its content changed, so reconnects do not pile up
/// identical rows. A snapshot with a list that failed is compared but not
/// stored: [`Store::add_snapshot`] refuses it for the app and `coco --db`
/// alike. Blocking.
///
/// Returns the diff (`None` when the stored one could not be read) and the text
/// of the first error.
pub fn compare_and_store(
    store: &Store,
    server_id: &str,
    snapshot: &Snapshot,
) -> (Option<mcp_diff::SnapshotDiff>, Option<String>) {
    let previous = match store.latest_snapshot(server_id) {
        Ok(previous) => previous.map(|record| record.snapshot),
        Err(error) => return (None, Some(error.to_string())),
    };
    let diff = mcp_diff::diff(previous.as_ref(), snapshot);
    // Decided by content rather than by the diff, which skips a list that
    // failed on either side and so can say unchanged when the digests differ.
    let changed = previous
        .as_ref()
        .is_none_or(|previous| previous.digest() != snapshot.digest());
    let error = if changed {
        store.add_snapshot(server_id, snapshot).err()
    } else {
        None
    };
    (Some(diff), error.map(|error| error.to_string()))
}

/// Returns a server's recorded calls once its stored history is read.
///
/// They are the calls recorded this session while it was being read, and the
/// stored ones, each once. They come newest first, as the store lists them, at
/// most [`MAX_HISTORY`].
pub fn merge_history(session: Vec<CallRecord>, stored: Vec<CallRecord>) -> Vec<CallRecord> {
    let mut seen = HashSet::new();
    let mut calls: Vec<_> = session
        .into_iter()
        .chain(stored)
        .filter(|call| seen.insert(call.id.clone()))
        .collect();
    calls.sort_by(|left, right| (right.at, &right.id).cmp(&(left.at, &left.id)));
    calls.truncate(MAX_HISTORY);
    calls
}

/// Why a server was not saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unsaved {
    /// The database turned the server down as described.
    ///
    /// Its name is taken or its spec holds a secret. Nothing was lost.
    #[error("{0}")]
    Refused(String),
    /// The write failed, or there is no database to write to.
    #[error("{0}")]
    Failed(String),
}

impl From<mcp_store::Error> for Unsaved {
    fn from(error: mcp_store::Error) -> Self {
        if error.is_refusal() {
            Self::Refused(error.to_string())
        } else {
            Self::Failed(error.to_string())
        }
    }
}

/// A server row the database accepted, and what the keyring did not.
///
/// Each entry says what was lost around the row and why. The row stays saved.
#[derive(Debug)]
pub struct SavedServer {
    /// The row as saved.
    pub record: ServerRecord,
    /// Keyring writes that failed, for `AppState::note_failure`.
    pub lost: Vec<(String, String)>,
}

/// Saves a new server, connected in `protocol`, then its `token`.
///
/// The token goes in the keyring entry the spec names. `store` is `None` for a
/// model kept in memory on purpose. Blocking.
///
/// The token goes in only once the row exists, so a server the database refuses
/// (a name already taken) leaves nothing behind in the keyring.
pub fn insert_server(
    store: Option<&Store>,
    secrets: &dyn SecretStore,
    name: &str,
    spec: ServerSpec,
    protocol: mcp_core::ProtocolMode,
    token: Option<&str>,
) -> Result<SavedServer, Unsaved> {
    let record = match store {
        Some(store) => {
            store.add_server_with(name, &spec, &ServerRequestPolicy::default(), protocol)?
        }
        None => ServerRecord {
            protocol,
            ..demo_record(name, spec)
        },
    };
    let lost = store_token(secrets, &record, token).into_iter().collect();
    Ok(SavedServer { record, lost })
}

/// Saves `record` over its row, then brings the keyring up to date.
///
/// It writes `token`, and removes the entry `previous` named when the new spec
/// no longer uses it. Blocking.
///
/// Both keyring writes wait for the row, so an edit the database refuses leaves
/// the server with the token it had.
pub fn replace_server(
    store: Option<&Store>,
    secrets: &dyn SecretStore,
    record: ServerRecord,
    previous: &ServerSpec,
    token: Option<&str>,
) -> Result<SavedServer, Failure> {
    if let Some(store) = store {
        store.update_server(&record)?;
    }
    let mut lost: Vec<_> = store_token(secrets, &record, token).into_iter().collect();
    let current = keyring_id(&record.spec);
    if let Some(unused) = keyring_id(previous).filter(|old| current.as_ref() != Some(old))
        && let Err(error) = secrets.delete(&unused)
    {
        let what = format!(
            "old token of `{}` was not removed from the keyring",
            record.name
        );
        lost.push((what, error.to_string()));
    }
    Ok(SavedServer { record, lost })
}

/// Writes `token` to the keyring entry `record` names.
///
/// Returns what was lost when the keyring refused it.
fn store_token(
    secrets: &dyn SecretStore,
    record: &ServerRecord,
    token: Option<&str>,
) -> Option<(String, String)> {
    let key = keyring_id(&record.spec)?;
    let error = secrets.set(&key, token?).err()?;
    let what = format!("token of `{}` was not stored in the keyring", record.name);
    Some((what, error.to_string()))
}

#[cfg(test)]
mod tests;
