//! What changed since the snapshot before, as the banner shows it.

use gpui_kit::Context;
use mcp_core::Snapshot;

use super::AppState;

/// How the last snapshot compares with the one before, and what is shown of it.
#[derive(Debug, Default)]
pub struct ChangeBanner {
    /// The comparison with the stored snapshot, made on connect.
    pub diff: Option<mcp_diff::SnapshotDiff>,
    /// Whether the banner was closed for this connection.
    pub is_dismissed: bool,
    /// Whether the banner lists every change.
    pub is_expanded: bool,
    /// The file the diff was measured against, when it was one.
    pub baseline: Option<String>,
}

impl AppState {
    /// Shows in the change banner how the selected server differs from a
    /// snapshot.
    ///
    /// `baseline` is that snapshot, read from the file `name`.
    pub fn compare_with_snapshot(
        &mut self,
        baseline: &Snapshot,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self
            .selected_server
            .and_then(|index| self.servers.get_mut(index))
        else {
            return;
        };
        let Some(diff) = entry
            .snapshot()
            .map(|current| mcp_diff::diff(Some(baseline), current))
        else {
            return;
        };
        entry.banner.diff = Some(diff);
        entry.banner.baseline = Some(name);
        entry.banner.is_dismissed = false;
        entry.banner.is_expanded = true;
        self.changed(cx);
    }

    /// Closes the change banner of the selected server.
    pub fn dismiss_diff(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_server {
            self.servers[index].banner.is_dismissed = true;
            self.changed(cx);
        }
    }

    /// Shows or hides the change list of the selected server.
    pub fn toggle_diff_details(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_server {
            self.servers[index].banner.is_expanded = !self.servers[index].banner.is_expanded;
            self.changed(cx);
        }
    }

    /// Returns the diff to show in the banner, if any.
    pub fn visible_diff(&self) -> Option<&mcp_diff::SnapshotDiff> {
        let server = self.server()?;
        if server.banner.is_dismissed {
            return None;
        }
        // A comparison with a file is shown whatever it found: it was asked for.
        server.banner.diff.as_ref().filter(|diff| {
            server.banner.baseline.is_some()
                || matches!(diff.outcome, mcp_diff::Outcome::Changed { .. })
        })
    }
}
