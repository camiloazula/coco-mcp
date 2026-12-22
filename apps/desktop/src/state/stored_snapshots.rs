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
    /// The two compared.
    pub picked: Picked,
    /// Their diff, or why it could not be made.
    pub diff: Option<Result<mcp_diff::SnapshotDiff, String>>,
}

/// The ids of the two stored snapshots picked for comparison.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picked {
    older: Option<String>,
    newer: Option<String>,
}

/// One side of a comparison of two snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The one the changes start from.
    Older,
    /// The one the changes lead to.
    Newer,
}

impl Picked {
    /// Returns the id picked for `side`.
    pub fn id(&self, side: Side) -> Option<&str> {
        match side {
            Side::Older => self.older.as_deref(),
            Side::Newer => self.newer.as_deref(),
        }
    }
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
        let Some(entry) = self
            .selected_server
            .and_then(|index| self.servers.get_mut(index))
        else {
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
                    .map_err(|error| error.to_string())
            },
            move |state, listed, cx| {
                let Some(position) = state.server_index(&id) else {
                    return;
                };
                match listed.unwrap_or_else(|| Err("snapshot task failed".into())) {
                    Ok(listed) => {
                        let entry = &mut state.servers[position];
                        entry.stored_snapshots.picked = Picked {
                            older: listed.get(1).map(|stored| stored.id.clone()),
                            newer: listed.first().map(|stored| stored.id.clone()),
                        };
                        entry.stored_snapshots.listed = Some(listed);
                        state.diff_snapshots(position, cx);
                    }
                    Err(error) => {
                        let what = format!(
                            "snapshots of `{}` could not be read",
                            state.servers[position].record.name
                        );
                        state.note_failure(&what, error);
                    }
                }
                state.changed(cx);
            },
            cx,
        );
    }

    /// Picks stored snapshot `id` for `side`, and compares again.
    pub fn pick_snapshot(&mut self, side: Side, id: String, cx: &mut Context<Self>) {
        let Some(index) = self.selected_server else {
            return;
        };
        let Some(entry) = self.servers.get_mut(index) else {
            return;
        };
        let picked = &mut entry.stored_snapshots.picked;
        match side {
            Side::Older => picked.older = Some(id),
            Side::Newer => picked.newer = Some(id),
        }
        self.diff_snapshots(index, cx);
        self.changed(cx);
    }

    /// Diff server `index`'s two picked snapshots, read off the GPUI thread.
    fn diff_snapshots(&mut self, index: usize, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.servers.get_mut(index) else {
            return;
        };
        entry.stored_snapshots.diff = None;
        let picked = entry.stored_snapshots.picked.clone();
        let (Some(older), Some(newer), Some(store)) =
            (picked.older.clone(), picked.newer.clone(), store)
        else {
            return;
        };
        let id = entry.record.id.clone();
        self.in_background(
            move || -> Result<mcp_diff::SnapshotDiff, String> {
                let read = |id: &str| -> Result<mcp_store::SnapshotRecord, String> {
                    store
                        .get_snapshot(id)
                        .map_err(|error| error.to_string())?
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
                if entry.stored_snapshots.picked != picked {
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
