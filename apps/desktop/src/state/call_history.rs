//! The recorded calls of one server, and the text History is searched by.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use futures::channel::oneshot;
use gpui_kit::Context;
use mcp_store::CallRecord;

use super::listing::Item;
use super::mode::Mode;
use super::size_and_time::when_listed;
use super::{AppState, Gone};
use crate::failure::Failure;
use crate::persistence;

/// How far a server's stored history has been read.
///
/// It is read the first time its History is shown, not at startup: every
/// server's calls carry their full arguments and results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HistoryLoad {
    /// Not read yet.
    ///
    /// Calls recorded this session are listed already.
    Unread,
    /// Being read off the GPUI thread.
    Loading,
    /// Read, or there is nothing stored to read.
    #[default]
    Read,
}

/// History rows kept per server (the database keeps everything).
pub const MAX_HISTORY: usize = 500;

/// The recorded calls of one server.
#[derive(Debug, Default)]
pub struct CallHistory {
    /// The calls, newest first.
    ///
    /// Private so that every change bumps `rev`.
    calls: Vec<CallRecord>,
    /// Whether the stored calls are in `calls` yet.
    pub(super) load: HistoryLoad,
    /// The text the History filter matches, by call id.
    ///
    /// It is built once per call, when its row is first listed, and dropped
    /// with the call.
    pub(super) search_text: RefCell<HashMap<String, Rc<str>>>,
    /// Resolved once the stored calls are read, for an export waiting on them.
    waiters: Vec<oneshot::Sender<()>>,
    /// Bumped whenever `calls` changes.
    pub(super) rev: u64,
}

impl CallHistory {
    /// Returns whether the stored calls are listed yet.
    pub fn load(&self) -> HistoryLoad {
        self.load
    }

    /// Returns the recorded calls, newest first.
    pub fn calls(&self) -> &[CallRecord] {
        &self.calls
    }

    /// Returns the History rows, each carrying the text the filter matches.
    ///
    /// The text is built once per call and kept until the call leaves.
    pub(super) fn items(&self) -> Vec<Item> {
        let mut texts = self.search_text.borrow_mut();
        if texts.len() > self.calls.len() {
            let listed: HashSet<&str> = self.calls.iter().map(|call| call.id.as_str()).collect();
            texts.retain(|id, _| listed.contains(id.as_str()));
        }
        self.calls
            .iter()
            .map(|call| {
                let text = texts
                    .entry(call.id.clone())
                    .or_insert_with(|| Rc::from(search_text(call)))
                    .clone();
                history_item(call, text)
            })
            .collect()
    }

    /// Puts a recorded call at the top of the history, keeping [`MAX_HISTORY`]
    /// rows.
    ///
    /// A call already listed stays listed once: the stored history may have
    /// been read after the call was written.
    pub fn push(&mut self, record: CallRecord) {
        if self.calls.iter().any(|call| call.id == record.id) {
            return;
        }
        self.calls.insert(0, record);
        self.calls.truncate(MAX_HISTORY);
        self.rev += 1;
    }

    /// Replaces the recorded calls, newest first.
    pub(crate) fn set(&mut self, calls: Vec<CallRecord>) {
        self.calls = calls;
        self.rev += 1;
    }

    /// Returns the ids of the calls, newest first.
    pub(super) fn ids(&self) -> Vec<String> {
        self.calls.iter().map(|call| call.id.clone()).collect()
    }
}

impl AppState {
    /// Whether the History view of the selected server waits on its stored
    /// calls.
    pub fn history_reading(&self) -> bool {
        self.listing.mode == Mode::History
            && self
                .server()
                .is_some_and(|server| server.history.load != HistoryLoad::Read)
    }

    /// Starts reading the selected server's stored calls.
    ///
    /// It does so when the server's History is on screen and they have not been
    /// read.
    pub(crate) fn show_history(&mut self, cx: &mut Context<Self>) {
        if self.listing.mode == Mode::History
            && let Some(index) = self.selected_server
        {
            self.read_history(index, cx);
        }
    }

    /// Resolves once server `index`'s stored calls are listed, reading them
    /// when no one has yet.
    ///
    /// Dropped unresolved when the server is deleted first.
    pub fn history_ready(&mut self, index: usize, cx: &mut Context<Self>) -> oneshot::Receiver<()> {
        let (done, ready) = oneshot::channel();
        if let Some(entry) = self.servers.get_mut(index) {
            if entry.history.load == HistoryLoad::Read {
                let _ = done.send(());
            } else {
                entry.history.waiters.push(done);
                self.read_history(index, cx);
            }
        }
        ready
    }

    /// Reads server `index`'s stored calls on the blocking pool, once.
    fn read_history(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get_mut(index) else {
            return;
        };
        if entry.history.load != HistoryLoad::Unread {
            return;
        }
        entry.history.load = HistoryLoad::Loading;
        let id = entry.record.id.clone();
        let Some(store) = self.store.clone() else {
            self.finish_history_load(&id, Ok(Vec::new()));
            return;
        };
        let server = id.clone();
        self.in_background(
            move || Ok(store.list_calls(Some(&server), MAX_HISTORY)?),
            move |state, stored, cx| {
                let stored = stored.unwrap_or_else(|| Err(Failure::Task("history")));
                state.finish_history_load(&id, stored);
                state.changed(cx);
            },
            cx,
        );
    }

    /// Lists the stored calls of server `id` beside the calls recorded while
    /// they were read.
    ///
    /// A failed read is reported and not tried again.
    pub(super) fn finish_history_load(
        &mut self,
        id: &str,
        stored: Result<Vec<CallRecord>, Failure>,
    ) {
        // The server may have been deleted while its calls were read.
        let Some(position) = self.server_index(id) else {
            return;
        };
        let selected = (self.listing.mode == Mode::History
            && self.selected_server == Some(position))
        .then(|| self.selected_name())
        .flatten();
        let entry = &mut self.servers[position];
        entry.history.load = HistoryLoad::Read;
        let waiters = std::mem::take(&mut entry.history.waiters);
        match stored {
            Ok(stored) => {
                let session = std::mem::take(&mut entry.history.calls);
                entry
                    .history
                    .set(persistence::merge_history(session, stored));
            }
            Err(error) => {
                let what = format!("history of `{}` could not be read", entry.record.name);
                self.note_failure(&what, error);
            }
        }
        // The rows shift under a selected call; it stays selected.
        if let Some(name) = selected {
            self.listing.selected = self.items().iter().position(|i| i.name == name);
        }
        for waiter in waiters {
            let _ = waiter.send(());
        }
    }

    /// Remembers a recorded call at the top of the server's history.
    ///
    /// The selected history row stays selected even though the rows shift.
    pub(crate) fn push_history(&mut self, record: CallRecord) {
        let selected = (self.listing.mode == Mode::History)
            .then(|| self.selected_name())
            .flatten();
        if let Some(entry) = self.server_by_id_mut(&record.server_id) {
            entry.history.push(record);
        }
        if let Some(id) = selected {
            self.listing.selected = self.items().iter().position(|i| i.name == id);
        }
    }

    /// Returns the selected history row.
    pub fn selected_call(&self) -> Option<&CallRecord> {
        let id = self.selected_name()?;
        self.server()?
            .history
            .calls()
            .iter()
            .find(|call| call.id == id)
    }

    /// Deletes the selected call of the History on screen.
    ///
    /// One record is small and the row names it, so no confirmation, unlike
    /// clearing all.
    pub fn delete_selected_call(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = self.selected_call().map(|call| call.id.clone()) {
            self.delete_call(call, cx);
        }
    }

    /// Deletes one recorded call of the selected server.
    ///
    /// The database row goes first, off the GPUI thread. Then the row on screen
    /// goes, and what was kept for it.
    pub fn delete_call(&mut self, call_id: String, cx: &mut Context<Self>) {
        let Some(entry) = self
            .selected_server
            .and_then(|index| self.servers.get(index))
        else {
            return;
        };
        let id = entry.record.id.clone();
        let store = self.store.clone();
        let row = call_id.clone();
        self.in_background(
            move || store.map(|store| store.delete_call(&row)),
            move |state, deleted, cx| {
                let Some(position) = state.server_index(&id) else {
                    return;
                };
                let failure = match deleted {
                    Some(Some(Err(error))) => Some(Failure::from(error)),
                    None => Some(Failure::Task("delete")),
                    Some(None | Some(Ok(_))) => None,
                };
                if let Some(error) = failure {
                    state.note_failure("the call was not deleted", error);
                    state.changed(cx);
                    return;
                }
                let was_selected = state.selected_server == Some(position)
                    && state.listing.mode == Mode::History
                    && state.selected_call().is_some_and(|call| call.id == call_id);
                let entry = &mut state.servers[position];
                let kept = entry
                    .history
                    .calls()
                    .iter()
                    .filter(|call| call.id != call_id)
                    .cloned()
                    .collect();
                entry.history.set(kept);
                state.responses.forget_call(&id, &call_id);
                if was_selected {
                    state.listing.selected = None;
                }
                cx.emit(Gone::Calls {
                    calls: vec![call_id],
                });
                state.changed(cx);
            },
            cx,
        );
    }

    /// Deletes server `index`'s recorded calls.
    ///
    /// The rows go first, off the GPUI thread, and the History list once they
    /// are gone. A clear the database refused then does not look done.
    pub fn clear_history(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.get(index) else {
            return;
        };
        let id = entry.record.id.clone();
        let store = self.store.clone();
        let row = id.clone();
        self.in_background(
            move || store.map(|store| store.clear_calls(Some(&row))),
            move |state, cleared, cx| {
                let Some(position) = state.server_index(&id) else {
                    return;
                };
                let failure = match cleared {
                    Some(Some(Err(error))) => Some(Failure::from(error)),
                    None => Some(Failure::Task("clear")),
                    Some(None | Some(Ok(_))) => None,
                };
                if let Some(error) = failure {
                    let what = format!(
                        "history of `{}` was not cleared",
                        state.servers[position].record.name
                    );
                    state.note_failure(&what, error);
                    state.changed(cx);
                    return;
                }
                let entry = &mut state.servers[position];
                let calls = entry.history.ids();
                entry.history.set(Vec::new());
                entry.history.load = HistoryLoad::Read;
                for waiter in std::mem::take(&mut entry.history.waiters) {
                    let _ = waiter.send(());
                }
                state.responses.forget_mode(&id, Mode::History);
                if state.selected_server == Some(position) && state.listing.mode == Mode::History {
                    state.listing.selected = None;
                }
                cx.emit(Gone::Calls { calls });
                state.changed(cx);
            },
            cx,
        );
    }
}

pub(super) fn history_item(call: &CallRecord, text: Rc<str>) -> Item {
    Item {
        name: call.id.clone(),
        label: call.name.clone(),
        meta: Some(when_listed(call.at, time::OffsetDateTime::now_utc())),
        failed: call.status != mcp_store::CallStatus::Ok,
        changed: false,
        watched: false,
        text: Some(text),
        agent: call.agent.clone(),
    }
}

/// Bytes of a call's searchable text kept.
///
/// A result of many megabytes is matched on its head, so a long history costs a
/// bounded amount to filter.
pub const SEARCH_TEXT_LIMIT: usize = 256 * 1024;

/// Returns everything of a call the History filter matches, lowercased.
///
/// In order: its kind, name, outcome, error, arguments and result. What is cut
/// at [`SEARCH_TEXT_LIMIT`] is therefore the tail of the result.
pub(super) fn search_text(call: &CallRecord) -> String {
    let mut text = String::new();
    let mut push = |piece: &str| {
        if text.len() >= SEARCH_TEXT_LIMIT {
            return;
        }
        let room = SEARCH_TEXT_LIMIT - text.len();
        let piece = if piece.len() > room {
            let mut end = room;
            while !piece.is_char_boundary(end) {
                end -= 1;
            }
            &piece[..end]
        } else {
            piece
        };
        text.push_str(piece);
        text.push('\n');
    };
    push(&format!("{:?}", call.kind));
    push(&call.name);
    if let Some(agent) = &call.agent {
        push(agent);
    }
    push(&format!("{:?}", call.status));
    if let Some(error) = &call.error {
        push(error);
    }
    push(&call.args.to_string());
    if let Some(result) = &call.result {
        push(&result.to_string());
    }
    crate::find::lower(&text)
}
