//! Scroll state of the log drawer's row list.
//!
//! It is kept on the workspace so it survives re-renders. gpui's `uniform_list`
//! sizes every row from the first one, which made an expanded payload paint
//! over the rows below it. The `list` used here measures each row, so the
//! expanded one pushes the rest down.
//!
//! The row cap drops rows from the front of a log and shifts every index. Rows
//! are therefore named here, and in the drawer's fold keys, by id
//! (`LogRow::row_id`). Which rows pass the filter is worked out once per frame
//! and kept here as log indices. Drawing a row then borrows it from the model
//! rather than copying the log to find it.

use std::collections::BTreeSet;

use gpui_kit::{FollowMode, ListAlignment, ListOffset, ListState, px};

use crate::state::{AppState, LogFilter};

/// Returns the tree prefix of the payload of row `id` of server `server`'s log.
///
/// Keyed by the row's id, so a fold stays on its row when older rows leave.
pub fn fold_prefix(server: &str, id: u64) -> String {
    format!("log:{server}:{id}")
}

/// Returns the server and row id a payload tree's key was built from.
///
/// It is the inverse of [`fold_prefix`]; `None` for a key of any other tree.
pub(crate) fn fold_row(key: &str) -> Option<(&str, u64)> {
    // A tree's keys continue its prefix with `$`, which neither part holds.
    let (prefix, _) = key.split_once('$')?;
    let (server, id) = prefix.strip_prefix("log:")?.rsplit_once(':')?;
    Some((server, id.parse().ok()?))
}

/// The list state and what it was last sized for.
///
/// Appends and the rows the cap drops then splice, instead of resetting and
/// losing the scroll position.
#[derive(Debug)]
pub struct LogList {
    state: ListState,
    server: Option<String>,
    /// Log index of each row the state holds, in list order.
    rows: Vec<usize>,
    /// Id one past the newest row the state holds.
    end: u64,
    filter: LogFilter,
    min_level: Option<&'static str>,
    /// The text filter the rows passed, lowercase.
    needle: String,
    /// Ids of the open rows.
    expanded: BTreeSet<u64>,
    collapse_rev: u64,
}

impl Default for LogList {
    fn default() -> Self {
        // Scrolled to the bottom, the drawer follows new messages; scrolled
        // up, it stays where it was.
        let state = ListState::new(0, ListAlignment::Top, px(240.));
        state.set_follow_mode(FollowMode::Tail);
        Self {
            state,
            server: None,
            rows: Vec::new(),
            end: 0,
            filter: LogFilter::All,
            min_level: None,
            needle: String::new(),
            expanded: BTreeSet::new(),
            collapse_rev: 0,
        }
    }
}

/// The selected server's log as the drawer draws it.
#[derive(Debug)]
pub(crate) struct LogRows {
    server: Option<String>,
    /// Id of the first log row.
    ///
    /// The row at index `index` has id `first + index`.
    first: u64,
    /// Id the next row logged will get.
    next: u64,
    /// Log indices of the rows that pass the filter, ascending.
    visible: Vec<usize>,
    filter: LogFilter,
    /// Lowest server log level shown, when the level filter is on.
    min_level: Option<&'static str>,
    /// The text filter, lowercase; empty when it is off.
    needle: String,
    /// Ids of the open rows.
    expanded: BTreeSet<u64>,
}

impl LogRows {
    /// Returns what `state` shows of the selected server's log.
    pub(crate) fn of(state: &AppState) -> Self {
        let server = state.server();
        Self {
            server: server.map(|server| server.record.id.clone()),
            first: server.map_or(0, |entry| entry.log.first_id()),
            next: server.map_or(0, |entry| entry.log.next_id()),
            visible: state.visible_log(),
            filter: state.log_view.filter,
            min_level: state.log_view.min_level,
            needle: state.log_needle().to_owned(),
            expanded: state.log_view.expanded.clone(),
        }
    }
}

impl LogList {
    /// Returns the list state to render with.
    pub(crate) fn state(&self) -> ListState {
        self.state.clone()
    }

    /// Whether no row passed the filter at the last sync.
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Returns the log index of the row at `position` of the list.
    ///
    /// It is the one of the last sync.
    pub(crate) fn row_at(&self, position: usize) -> Option<usize> {
        self.rows.get(position).copied()
    }

    /// Brings the list state in step with the rows about to be rendered.
    pub(crate) fn sync(&mut self, log: LogRows, collapse_rev: u64) {
        let count = log.visible.len();
        let id = |index: usize| log.first + index as u64;
        // Rows with ids before the old end were already in the state; the
        // ones missing from its front left the log (the cap, Clear).
        let kept = log.visible.partition_point(|&index| id(index) < self.end);
        if log.server != self.server
            || log.filter != self.filter
            || log.min_level != self.min_level
            || log.needle != self.needle
            || kept == 0
        {
            // Another server or filter, or nothing left in common: start over.
            self.state.reset(count);
        } else {
            let dropped = self.rows.len().saturating_sub(kept);
            if dropped > 0 {
                self.state.splice(0..dropped, 0);
            }
            if count > kept {
                self.state.splice(kept..kept, count - kept);
            }
        }
        // A toggled row changes height, and so does folding a node inside an
        // open one: re-measure the toggled rows, and on a fold every open row.
        let position = |target: u64| {
            target
                .checked_sub(log.first)
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| log.visible.binary_search(&index).ok())
        };
        let toggled: Vec<u64> = self
            .expanded
            .symmetric_difference(&log.expanded)
            .copied()
            .collect();
        let remeasured: Vec<u64> = if collapse_rev == self.collapse_rev {
            toggled.clone()
        } else {
            self.expanded.union(&log.expanded).copied().collect()
        };
        for row in remeasured.into_iter().filter_map(position) {
            self.state.splice(row..row + 1, 1);
        }
        // The row a click toggled starts at the top of the drawer, opened or
        // closed. A payload of many lines reads from its first. Closing one
        // leaves the eye on the row it was reading, not on whatever the rows
        // below happen to have moved up to.
        //
        // One row at a time: several closing at once is Clear or the cap, not a
        // click. Only within the same log: another server's list has nothing to
        // do with the id.
        if log.server == self.server
            && let [id] = toggled[..]
            && let Some(position) = position(id)
        {
            self.state.scroll_to(ListOffset {
                item_ix: position,
                offset_in_item: px(0.),
            });
        }
        self.server = log.server;
        self.rows = log.visible;
        self.end = log.next;
        self.filter = log.filter;
        self.min_level = log.min_level;
        self.needle = log.needle;
        self.expanded = log.expanded;
        self.collapse_rev = collapse_rev;
    }
}

#[cfg(test)]
mod tests;
