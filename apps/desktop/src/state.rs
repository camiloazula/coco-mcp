//! `AppState`: the one entity every view reads.
//!
//! Sessions, selection, the log rows and the current screen live here; views
//! are thin renderers over it and mutate it through its methods.

mod call_history;
mod change_banner;
mod confirm;
mod connection;
mod incoming;
mod listing;
mod log_row;
mod log_view;
mod mode;
mod open_session;
mod preferences;
mod requests;
mod server_entry;
mod server_form;
mod server_log;
mod size_and_time;
mod stored_snapshots;
mod subscriptions;

use std::sync::Arc;

use gpui_kit::{Context, EventEmitter};
use mcp_core::Snapshot;
use mcp_store::{ServerRecord, Store};
use serde_json::Value;

use crate::bridge::Bridge;
use crate::calls::Responses;
use crate::features::Features;
use crate::persistence::Persistence;
use preferences::{DISPLAY_NAMES_SETTING, THEME_SETTING};

pub use call_history::{CallHistory, HistoryLoad, MAX_HISTORY, SEARCH_TEXT_LIMIT};
pub use change_banner::ChangeBanner;
pub use confirm::Confirm;
pub use connection::Connecting;
#[cfg(test)]
pub(crate) use incoming::log_row;
pub use incoming::{Incoming, incoming, server_request_payload};
pub use listing::{Item, Listing, SETTINGS_SECTION};
pub use log_row::{Dir, LOG_PAYLOAD_LIMIT, LogRow};
pub use log_view::{LogFilter, LogView};
pub use mode::Mode;
pub use preferences::Preferences;
pub use requests::PendingRequest;
pub use server_entry::{ServerEntry, Status, keyring_id};
pub(crate) use server_form::demo_record;
pub use server_form::{Imported, Screen, ServerForm, ServerSettings};
pub use server_log::{LOG_BYTE_BUDGET, ServerLog};
pub use size_and_time::size_label;
pub use stored_snapshots::{Picked, Side, StoredSnapshots};
pub use subscriptions::Subscriptions;

/// Emitted after every mutation.
#[derive(Debug, Clone, Copy)]
pub struct Changed;

/// What the views keep beside the model lost its subject.
///
/// Emitted so they can let go of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gone {
    /// Older rows of server `server_id`'s log have left it.
    ///
    /// They are every row with an id below `before`. The cap, the byte budget
    /// or Clear removed them.
    LogRows {
        /// The server whose log it was.
        server_id: String,
        /// The id of the oldest row that may still be logged.
        before: u64,
    },
    /// A server was deleted.
    Server {
        /// Its id, which every server-scoped key embeds.
        id: String,
        /// Ids of the recorded calls it listed, which history keys embed.
        calls: Vec<String>,
    },
    /// Recorded calls left a server's history: History was cleared.
    Calls {
        /// Their ids, which history keys embed.
        calls: Vec<String>,
    },
}

/// The application model.
pub struct AppState {
    pub(crate) bridge: Option<Bridge>,
    pub(crate) store: Option<Store>,
    /// Whether changes reach the database; the status bar shows a failure.
    pub persistence: Persistence,
    /// Where bearer tokens and OAuth credentials live.
    ///
    /// The keyring in the app, memory in tests and demos.
    pub secrets: Arc<dyn mcp_auth::SecretStore>,
    /// Servers in sidebar order.
    pub servers: Vec<ServerEntry>,
    /// Selected server index.
    pub selected_server: Option<usize>,
    /// The middle list: which one, its filter and its selection.
    pub listing: Listing,
    /// The log drawer.
    pub log_view: LogView,
    /// What the detail pane shows, and the server its form is for.
    pub form: ServerForm,
    /// How connections are opened and kept.
    pub connecting: Connecting,
    /// What the window remembers of the person's choices.
    pub preferences: Preferences,
    /// Whether the response panel shows its body under its header.
    ///
    /// Collapsed, the header stays and the input has the rest of the pane.
    pub response_open: bool,
    /// The gateway: its settings, whether it is up, who is connected.
    pub gateway: crate::gateway::GatewayState,
    /// Responses per selection.
    pub responses: Responses,
    /// Server-initiated requests waiting for an answer, oldest first.
    pub pending: Vec<PendingRequest>,
    /// The destructive action awaiting confirmation.
    pub confirm: Option<Confirm>,
}

impl EventEmitter<Changed> for AppState {}

impl EventEmitter<Gone> for AppState {}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("servers", &self.servers.len())
            .field("selected_server", &self.selected_server)
            .field("mode", &self.listing.mode)
            .field("selected_item", &self.listing.selected)
            .field("screen", &self.form.screen)
            .field("persistence", &self.persistence)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// Loads saved servers from `store`.
    ///
    /// Pass `None`s for a demo/test model, which keeps everything in memory on
    /// purpose.
    pub fn new(bridge: Option<Bridge>, store: Option<Store>) -> Self {
        let mut state = Self {
            bridge,
            store: store.clone(),
            persistence: if store.is_some() {
                Persistence::Saved
            } else {
                Persistence::Memory
            },
            secrets: Arc::new(mcp_auth::MemoryStore::new()),
            servers: Vec::new(),
            selected_server: None,
            listing: Listing::default(),
            log_view: LogView::default(),
            form: ServerForm::default(),
            connecting: Connecting::default(),
            preferences: Preferences::default(),
            response_open: true,
            gateway: crate::gateway::GatewayState::default(),
            responses: Responses::default(),
            pending: Vec::new(),
            confirm: None,
        };
        if let Some(store) = store {
            state.load(&store);
        }
        state
    }

    /// Returns a model for an app whose database could not be opened.
    ///
    /// It runs, shows `reason` and refuses every change it could not keep.
    pub fn without_database(bridge: Option<Bridge>, reason: String) -> Self {
        let mut state = Self::new(bridge, None);
        state.persistence = Persistence::Unavailable(reason);
        state
    }

    /// Reads the saved servers, the theme and the choice of list names.
    ///
    /// Both are read here, on the thread that builds the model, because the
    /// first frame draws the sidebar in that theme; they are a few small
    /// rows. A server's recorded calls are not: they are read the first time
    /// its History is shown ([`Self::show_history`]), off the GPUI thread.
    fn load(&mut self, store: &Store) {
        let records = self
            .note_write("saved servers could not be read", store.list_servers())
            .unwrap_or_default();
        for record in records {
            let mut entry = ServerEntry::new(record);
            entry.history.load = HistoryLoad::Unread;
            self.servers.push(entry);
        }
        self.selected_server = (!self.servers.is_empty()).then_some(0);
        let dark = store.get_setting::<bool>(THEME_SETTING);
        self.preferences.dark = self
            .note_write("theme could not be read", dark)
            .flatten()
            .unwrap_or(true);
        self.load_gateway(store);
        let display_names = store.get_setting::<bool>(DISPLAY_NAMES_SETTING);
        self.preferences.display_names = self
            .note_write("list names could not be read", display_names)
            .flatten()
            .unwrap_or(false);
    }

    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(Changed);
        cx.notify();
    }

    /// Returns the selected server, if any.
    pub fn server(&self) -> Option<&ServerEntry> {
        self.selected_server.and_then(|i| self.servers.get(i))
    }

    /// Returns what is saved of each server, in sidebar order.
    pub fn server_records(&self) -> Vec<ServerRecord> {
        self.servers
            .iter()
            .map(|server| server.record.clone())
            .collect()
    }

    /// Returns where the server `id` is in the sidebar, unless it was deleted.
    pub fn server_index(&self, id: &str) -> Option<usize> {
        self.servers
            .iter()
            .position(|server| server.record.id == id)
    }

    /// Returns the server `id`, unless it was deleted.
    pub fn server_by_id(&self, id: &str) -> Option<&ServerEntry> {
        self.servers.iter().find(|server| server.record.id == id)
    }

    /// Returns the server `id` to change it, unless it was deleted.
    pub(crate) fn server_by_id_mut(&mut self, id: &str) -> Option<&mut ServerEntry> {
        self.servers
            .iter_mut()
            .find(|server| server.record.id == id)
    }

    /// Returns the snapshot of the selected server.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.server().and_then(ServerEntry::snapshot)
    }

    /// Status bar text: what the rest of the window does not say already.
    ///
    /// The counts are the sidebar's. `failure_shown` says the selected server's
    /// failure is on screen, under its settings: then it is not written twice.
    /// Only the view knows (the form may be showing its own error instead, or
    /// the zoomed log cover it), so it tells.
    pub fn status_text(&self, failure_shown: bool) -> String {
        let Some(server) = self.server() else {
            return "No server".into();
        };
        let name = &server.record.name;
        match &server.status {
            Status::Off => format!("{name} · Disconnected"),
            Status::Connecting => format!("{name} · Connecting…"),
            Status::Error(_) if failure_shown => format!("{name} · Error"),
            Status::Error(error) => format!("{name} · Error · {error}"),
            Status::Connected => {
                let mut parts = vec![name.clone(), "Connected".to_string()];
                if let Some(snap) = &server.snapshot {
                    parts.extend(
                        snap.list_failures
                            .iter()
                            .map(|failure| format!("{} failed", failure.method)),
                    );
                }
                if let Some(ms) = server.last_call_ms {
                    parts.push(format!("Last call {}", crate::clock::millis(ms)));
                }
                parts.join(" · ")
            }
        }
    }

    /// Selects a server and shows its detail.
    pub fn select_server(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.servers.len() {
            // Row ids are per server: another server's row may share the id.
            if self.selected_server != Some(index) {
                self.log_view.expanded.clear();
            }
            self.selected_server = Some(index);
            self.listing.selected = None;
            self.listing.filter.clear();
            self.form.screen = Screen::Detail;
            self.show_history(cx);
            self.show_snapshots(cx);
            self.changed(cx);
        }
    }

    /// Moves the server selection by `delta`, clamped.
    pub fn move_server(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.servers.len();
        if len == 0 {
            return;
        }
        let next = match self.selected_server {
            None => 0,
            Some(i) => i.saturating_add_signed(delta).min(len - 1),
        };
        self.select_server(next, cx);
    }

    /// Shows the response panel's body, or collapses it to its header.
    pub fn toggle_response(&mut self, cx: &mut Context<Self>) {
        self.response_open = !self.response_open;
        self.changed(cx);
    }

    /// Returns the feature table of the selected server; see [`Features`].
    ///
    /// With no server selected, nothing is available.
    pub fn features(&self) -> Features {
        match self.server() {
            Some(server) => server.features(),
            None => Features::of(&Status::Off, None, &Value::Null),
        }
    }
}

#[cfg(test)]
mod tests;
