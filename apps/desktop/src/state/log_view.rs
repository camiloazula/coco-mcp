//! The log drawer: whether it is open, and which rows it shows.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};

use gpui_kit::Context;
use mcp_core::ServerSpec;
use serde_json::Value;

use super::log_row::{Dir, LogRow};
use super::server_entry::ServerEntry;
use super::{AppState, Gone};
use crate::features::Feature;

/// Which rows of a log the drawer's text filter matches.
///
/// They are found once per row rather than on every frame. The header counts
/// the rows that pass and the drawer lists them, each on every render.
#[derive(Debug, Default)]
pub(super) struct LogHits {
    /// The server whose log this is of.
    server: Option<String>,
    /// The filter the rows were matched against, lowercase.
    needle: String,
    /// Id of the row `hits[0]` is of.
    first: u64,
    /// Whether each row matched, in log order from `first`.
    pub(super) hits: VecDeque<bool>,
}

impl LogHits {
    /// Brings the hits in step with `entry`'s log under `needle`.
    ///
    /// It forgets the rows that left the log and matches the ones added since.
    /// Another server or another filter starts over.
    fn sync(&mut self, entry: &ServerEntry, needle: &str) {
        if self.server.as_deref() != Some(entry.record.id.as_str()) || self.needle != needle {
            *self = Self {
                server: Some(entry.record.id.clone()),
                needle: needle.to_owned(),
                first: entry.log.first_id(),
                hits: VecDeque::new(),
            };
        }
        // Rows leave a log from the front only, and ids are never reused.
        let first = entry.log.first_id();
        let gone = usize::try_from(first.saturating_sub(self.first)).unwrap_or(usize::MAX);
        self.hits.drain(..gone.min(self.hits.len()));
        self.first = first;
        let known = self.hits.len().min(entry.log.rows().len());
        self.hits.extend(
            entry.log.rows()[known..]
                .iter()
                .map(|row| row.matches(needle)),
        );
    }

    /// Whether the row with id `id` matched, for this server and filter.
    ///
    /// `None` when the row was not there at the last [`Self::sync`] for them.
    pub(super) fn get(&self, server: &str, needle: &str, id: u64) -> Option<bool> {
        if self.server.as_deref() != Some(server) || self.needle != needle {
            return None;
        }
        let index = usize::try_from(id.checked_sub(self.first)?).ok()?;
        self.hits.get(index).copied()
    }
}

/// Log drawer filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LogFilter {
    /// Everything.
    #[default]
    All,
    /// Outbound requests and their responses.
    Requests,
    /// Notifications in either direction.
    Notifications,
    /// JSON-RPC errors and failures.
    Errors,
    /// The server process's stderr.
    Stderr,
}

impl LogFilter {
    /// All filters in header order.
    pub const ALL: [LogFilter; 5] = [
        LogFilter::All,
        LogFilter::Requests,
        LogFilter::Notifications,
        LogFilter::Errors,
        LogFilter::Stderr,
    ];

    /// Returns the header label.
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Requests => "requests",
            Self::Notifications => "notifications",
            Self::Errors => "errors",
            Self::Stderr => "stderr",
        }
    }

    /// Whether `row` passes the filter.
    ///
    /// A session separator passes every filter, so the boundary between two
    /// connections is never hidden.
    pub fn accepts(self, row: &LogRow) -> bool {
        row.session_break
            || match self {
                Self::All => true,
                Self::Requests => row.dir != Dir::Note,
                Self::Notifications => row.dir == Dir::Note && row.method != "stderr",
                Self::Errors => row.is_error,
                Self::Stderr => row.method == "stderr",
            }
    }
}

/// How the log drawer is shown, and which rows it shows.
#[derive(Debug, Default)]
pub struct LogView {
    /// Whether the log drawer is expanded.
    pub is_open: bool,
    /// Whether the open drawer covers the columns, for reading the log alone.
    pub is_zoomed: bool,
    /// Ids of the open rows of the selected server's log.
    ///
    /// Rows open and close independently of each other.
    pub expanded: BTreeSet<u64>,
    /// Which kind of rows are shown.
    pub filter: LogFilter,
    /// Lowest server log level shown; `None` shows every level.
    pub min_level: Option<&'static str>,
    /// The text filter as typed; empty shows every row.
    query: String,
    /// `query` lowercased, which rows are matched against.
    needle: String,
    /// The rows of the selected server's log that `needle` matches.
    pub(super) hits: RefCell<LogHits>,
}

impl AppState {
    /// Logs indices of the selected server's rows that pass the filter.
    ///
    /// The drawer takes them once per frame and borrows each row it draws.
    pub fn visible_log(&self) -> Vec<usize> {
        self.sync_log_hits();
        self.server()
            .map(|server| {
                server
                    .log
                    .rows()
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| self.log_row_passes(row))
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns row `id` of server `server_id`'s log, and that server's spec.
    ///
    /// `id` is a [`LogRow::row_id`]. `None` once the row is no longer kept.
    pub fn log_row_by_id(&self, server_id: &str, id: u64) -> Option<(&LogRow, &ServerSpec)> {
        let entry = self.server_by_id(server_id)?;
        let index = entry
            .log
            .rows()
            .binary_search_by_key(&id, |row| row.row_id)
            .ok()?;
        Some((&entry.log.rows()[index], &entry.record.spec))
    }

    /// Changes the log filter.
    pub fn set_log_filter(&mut self, filter: LogFilter, cx: &mut Context<Self>) {
        self.log_view.filter = filter;
        self.log_view.expanded.clear();
        self.changed(cx);
    }

    /// Hides server log messages below `level` in the drawer; `None` shows
    /// every level.
    ///
    /// Nothing is asked of the server.
    pub fn set_log_min_level(&mut self, level: Option<&'static str>, cx: &mut Context<Self>) {
        self.log_view.min_level = level;
        self.log_view.expanded.clear();
        self.changed(cx);
    }

    /// Sets the drawer's level, which hides log messages below `level`.
    ///
    /// A server that accepts `logging/setLevel` is asked to send from that
    /// level. `None` shows every level, and asks for `debug` once a level was
    /// asked for.
    pub fn choose_log_level(&mut self, level: Option<&'static str>, cx: &mut Context<Self>) {
        self.set_log_min_level(level, cx);
        if !self.features().get(Feature::LogLevel).is_available() {
            return;
        }
        let asked = self.server().and_then(|server| server.log_level.clone());
        let wanted = level.unwrap_or("debug");
        if (level.is_some() || asked.is_some()) && asked.as_deref() != Some(wanted) {
            self.set_log_level(wanted, cx);
        }
    }

    /// Returns the drawer's text filter as typed.
    pub fn log_query(&self) -> &str {
        &self.log_view.query
    }

    /// Returns the drawer's text filter as rows are matched against it.
    ///
    /// It is lowercase, and empty when every row passes.
    pub fn log_needle(&self) -> &str {
        &self.log_view.needle
    }

    /// Shows only the log rows with `text` in them, whatever the case.
    ///
    /// It is looked for in their method, their agent's name and their payload.
    /// An empty text shows every row.
    pub fn set_log_query(&mut self, text: String, cx: &mut Context<Self>) {
        if self.query_log(text) {
            self.changed(cx);
        }
    }

    /// Sets the text filter without the notice [`Self::set_log_query`] gives.
    ///
    /// Returns whether the text changed.
    pub(super) fn query_log(&mut self, text: String) -> bool {
        if self.log_view.query == text {
            return false;
        }
        self.log_view.needle = crate::find::lower(&text);
        self.log_view.query = text;
        self.log_view.expanded.clear();
        true
    }

    /// Whether any of the drawer's three filters hides rows.
    pub fn log_is_filtered(&self) -> bool {
        self.log_view.filter != LogFilter::All
            || self.log_view.min_level.is_some()
            || !self.log_view.needle.is_empty()
    }

    /// Returns how many of the log's messages pass the drawer's filters, of how
    /// many.
    ///
    /// The log is the selected server's. It counts messages, not rows: a
    /// reconnect's separator was never on the wire.
    pub fn log_counts(&self) -> (usize, usize) {
        self.sync_log_hits();
        self.server().map_or((0, 0), |server| {
            server
                .log
                .rows()
                .iter()
                .filter(|row| !row.session_break)
                .fold((0, 0), |(shown, total), row| {
                    (shown + usize::from(self.log_row_passes(row)), total + 1)
                })
        })
    }

    /// Matches the rows logged since the last frame against the text filter.
    ///
    /// The rows are the selected server's. This runs before a pass over its log
    /// reads them.
    fn sync_log_hits(&self) {
        if let Some(entry) = self.server().filter(|_| !self.log_view.needle.is_empty()) {
            self.log_view
                .hits
                .borrow_mut()
                .sync(entry, &self.log_view.needle);
        }
    }

    /// Whether `row`, of the selected server's log, passes the drawer's
    /// filters.
    ///
    /// They are the kind filter, the level filter and the text filter. A
    /// session separator passes all three.
    pub fn log_row_passes(&self, row: &LogRow) -> bool {
        self.log_view.filter.accepts(row)
            && level_passes(self.log_view.min_level, row)
            && self.log_text_passes(row)
    }

    /// Whether `row` has the text filter in it.
    ///
    /// This is read from the hits kept for the selected server's log, and
    /// worked out for a row they do not hold.
    fn log_text_passes(&self, row: &LogRow) -> bool {
        let needle = self.log_view.needle.as_str();
        if needle.is_empty() || row.session_break {
            return true;
        }
        self.server()
            .and_then(|server| {
                self.log_view
                    .hits
                    .borrow()
                    .get(&server.record.id, needle, row.row_id)
            })
            .unwrap_or_else(|| row.matches(needle))
    }

    /// Expands or collapse the log drawer.
    ///
    /// Collapsing drops the zoom, so the next expansion is the drawer at its
    /// height, not the whole window.
    pub fn toggle_drawer(&mut self, cx: &mut Context<Self>) {
        self.log_view.is_open = !self.log_view.is_open;
        if !self.log_view.is_open {
            self.log_view.is_zoomed = false;
        }
        self.changed(cx);
    }

    /// Zooms the log drawer over the columns, or restores them.
    ///
    /// A collapsed drawer is expanded and zoomed in one step.
    pub fn toggle_drawer_zoom(&mut self, cx: &mut Context<Self>) {
        if self.log_view.is_open {
            self.log_view.is_zoomed = !self.log_view.is_zoomed;
        } else {
            self.log_view.is_open = true;
            self.log_view.is_zoomed = true;
        }
        self.changed(cx);
    }

    /// Opens the log row with id `id`, or closes it when open.
    ///
    /// The other open rows stay as they are: a request reads beside its
    /// response.
    pub fn toggle_log_row(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.log_view.expanded.remove(&id) {
            self.log_view.expanded.insert(id);
        }
        self.changed(cx);
    }

    /// Clears the selected server's log.
    pub fn clear_log(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self
            .selected_server
            .and_then(|index| self.servers.get_mut(index))
        {
            entry.log.clear();
            let gone = Gone::LogRows {
                server_id: entry.record.id.clone(),
                before: entry.log.first_id(),
            };
            self.log_view.expanded.clear();
            cx.emit(gone);
            self.changed(cx);
        }
    }

    /// Appends a row to server `index`'s log.
    ///
    /// When the cap or the byte budget dropped rows, returns the id every row
    /// below has left the log with.
    pub(crate) fn append_log(&mut self, index: usize, row: LogRow) -> Option<u64> {
        let entry = self.servers.get_mut(index)?;
        if entry.log.push(row) == 0 {
            return None;
        }
        let before = entry.log.first_id();
        self.log_rows_left(index, before);
        Some(before)
    }

    /// Follows the rows with ids below `before` leaving server `index`'s log.
    ///
    /// An open row stays on its row, and is forgotten when it was one of them.
    pub(super) fn log_rows_left(&mut self, index: usize, before: u64) {
        if self.selected_server == Some(index) {
            self.log_view.expanded.retain(|&id| id >= before);
        }
    }

    /// Asks the selected server to send log messages at `level` and above.
    ///
    /// The choice is kept, and sent again when the server reconnects.
    pub fn set_log_level(&mut self, level: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_server {
            self.send_log_level(index, level.to_owned(), cx);
        }
    }

    pub(super) fn send_log_level(&mut self, index: usize, level: String, cx: &mut Context<Self>) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let Some(entry) = self.servers.get(index) else {
            return;
        };
        let Some(session) = entry.session.clone() else {
            return;
        };
        let id = entry.record.id.clone();
        let generation = entry.generation;
        let sent = level.clone();
        let run = bridge.run(async move { session.set_log_level(&sent).await });
        cx.spawn(async move |this, cx| {
            let result = run.await;
            let _ =
                this.update(cx, |state, cx| {
                    let Some(position) = state.servers.iter().position(|server| {
                        server.record.id == id && server.generation == generation
                    }) else {
                        return;
                    };
                    let failure = match result {
                        Some(Ok(())) => {
                            state.servers[position].log_level = Some(level.clone());
                            None
                        }
                        Some(Err(error)) => Some(error.to_string()),
                        None => Some("log level task failed".to_owned()),
                    };
                    if let Some(error) = failure {
                        let row = LogRow::new(
                            time::OffsetDateTime::now_utc(),
                            Dir::Note,
                            "logging/setLevel".into(),
                            Value::String(format!("log level `{level}` was not set: {error}")),
                            true,
                        );
                        if let Some(before) = state.append_log(position, row) {
                            cx.emit(Gone::LogRows {
                                server_id: id.clone(),
                                before,
                            });
                        }
                    }
                    state.changed(cx);
                });
        })
        .detach();
    }
}

/// Whether `row` is at `min` or above.
///
/// A row without a level (a request, stderr), a level the protocol does not
/// name, and a session separator always pass.
fn level_passes(min: Option<&str>, row: &LogRow) -> bool {
    let rank = |level: &str| {
        mcp_core::LOG_LEVELS
            .iter()
            .position(|known| *known == level)
    };
    match (min.and_then(rank), row.level.as_deref().and_then(rank)) {
        (Some(min), Some(level)) => row.session_break || level >= min,
        _ => true,
    }
}
