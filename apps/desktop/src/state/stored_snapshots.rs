//! The stored snapshots of one server, and the two of them compared.

use gpui_kit::Context;

use super::AppState;
use super::mode::Mode;

/// Stored snapshots the Server view lists, newest first.
const MAX_SNAPSHOTS: usize = 50;

/// The snapshots stored for one server, as its Server view shows them.
#[derive(Debug, Default)]
pub struct StoredSnapshots {
    /// The snapshots, newest first, once read.
    pub listed: Option<Vec<mcp_store::SnapshotSummary>>,
    /// The two compared, by id: older, newer.
    pub pick: (Option<String>, Option<String>),
    /// Their diff, or why it could not be made.
    pub diff: Option<Result<mcp_diff::SnapshotDiff, String>>,
}

impl AppState {
    /// Start reading the selected server's stored snapshots when its Server
    /// view is on screen and they have not been read.
    pub(crate) fn show_snapshots(&mut self, cx: &mut Context<Self>) {
        if self.listing.mode == Mode::Server {
            self.read_snapshots(cx);
        }
    }

    /// Read the selected server's stored snapshots off the GPUI thread, once.
    /// The two newest start picked, so their diff shows without a click.
    fn read_snapshots(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.selected_server.and_then(|ix| self.servers.get_mut(ix)) else {
            return;
        };
        if entry.stored_snapshots.listed.is_some() {
            return;
        }
        entry.stored_snapshots.listed = Some(Vec::new());
        let Some(store) = store else {
            return;
        };
        let id = entry.record.id.clone();
        let row = id.clone();
        self.in_background(
            move || {
                store
                    .list_snapshots(&row, MAX_SNAPSHOTS)
                    .map_err(|e| e.to_string())
            },
            move |state, listed, cx| {
                let Some(pos) = state.server_index(&id) else {
                    return;
                };
                match listed.unwrap_or_else(|| Err("snapshot task failed".into())) {
                    Ok(listed) => {
                        let entry = &mut state.servers[pos];
                        entry.stored_snapshots.pick = (
                            listed.get(1).map(|s| s.id.clone()),
                            listed.first().map(|s| s.id.clone()),
                        );
                        entry.stored_snapshots.listed = Some(listed);
                        state.diff_snapshots(pos, cx);
                    }
                    Err(e) => {
                        let what = format!(
                            "snapshots of `{}` could not be read",
                            state.servers[pos].record.name
                        );
                        state.note_failure(&what, e);
                    }
                }
                state.changed(cx);
            },
            cx,
        );
    }

    /// Pick stored snapshot `id` as the newer side of the Server view's
    /// comparison, or the older one, and compare again.
    pub fn pick_snapshot(&mut self, id: String, newer: bool, cx: &mut Context<Self>) {
        let Some(ix) = self.selected_server else {
            return;
        };
        let Some(entry) = self.servers.get_mut(ix) else {
            return;
        };
        if newer {
            entry.stored_snapshots.pick.1 = Some(id);
        } else {
            entry.stored_snapshots.pick.0 = Some(id);
        }
        self.diff_snapshots(ix, cx);
        self.changed(cx);
    }

    /// Diff server `ix`'s two picked snapshots, read off the GPUI thread.
    fn diff_snapshots(&mut self, ix: usize, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.servers.get_mut(ix) else {
            return;
        };
        entry.stored_snapshots.diff = None;
        let (Some(older), Some(newer), Some(store)) = (
            entry.stored_snapshots.pick.0.clone(),
            entry.stored_snapshots.pick.1.clone(),
            store,
        ) else {
            return;
        };
        let id = entry.record.id.clone();
        let pick = entry.stored_snapshots.pick.clone();
        self.in_background(
            move || -> Result<mcp_diff::SnapshotDiff, String> {
                let read = |id: &str| -> Result<mcp_store::SnapshotRecord, String> {
                    store
                        .get_snapshot(id)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| format!("snapshot {id} is no longer stored"))
                };
                let (older, newer) = (read(&older)?, read(&newer)?);
                Ok(mcp_diff::diff(Some(&older.snapshot), &newer.snapshot))
            },
            move |state, diffed, cx| {
                let Some(entry) = state.server_by_id_mut(&id) else {
                    return;
                };
                // Picked again meanwhile: that comparison is the one to show.
                if entry.stored_snapshots.pick != pick {
                    return;
                }
                entry.stored_snapshots.diff =
                    Some(diffed.unwrap_or_else(|| Err("diff task failed".into())));
                state.changed(cx);
            },
            cx,
        );
    }
}
