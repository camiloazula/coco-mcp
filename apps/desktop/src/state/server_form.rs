//! The form that adds and edits servers, and what it saves.

use futures::channel::oneshot;
use gpui_kit::Context;
use mcp_core::{ProtocolMode, ServerSpec};
use mcp_store::ServerRecord;

use super::AppState;
use super::mode::Mode;
use super::server_entry::{ServerEntry, Status, keyring_id};
use crate::failure::Failure;
use crate::persistence;
use crate::persistence::{SavedServer, Saving, Unsaved, refused};

/// What the detail pane shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Screen {
    /// Selected item (or an empty state).
    #[default]
    Detail,
    /// The add-server form.
    AddServer,
}

/// Outcome of reading a client configuration into the sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// Servers added.
    pub added: usize,
    /// Entries that were left out.
    ///
    /// The file did not describe them, their names are already in the sidebar,
    /// or the database turned them down (a secret in the spec).
    pub skipped: usize,
    /// Servers the database failed to write.
    ///
    /// It is every server when there is no database; [`AppState::persistence`]
    /// says why.
    pub not_saved: usize,
    /// Servers added without the bearer token they will need.
    pub need_token: usize,
    /// One line per problem, for the person who ran the import.
    pub notes: Vec<String>,
}

impl Imported {
    /// Returns one line for the status bar.
    pub fn summary(&self) -> String {
        let mut parts = vec![format!(
            "imported {} server{}",
            self.added,
            if self.added == 1 { "" } else { "s" }
        )];
        if self.skipped > 0 {
            parts.push(format!("{} skipped", self.skipped));
        }
        if self.not_saved > 0 {
            parts.push(format!("{} not saved", self.not_saved));
        }
        if self.need_token > 0 {
            parts.push(format!("{} need a token", self.need_token));
        }
        parts.join(" · ")
    }
}

/// One server of an import, after its row and token were written.
#[derive(Debug)]
pub(super) struct ImportedServer {
    pub(super) name: String,
    /// The file named a bearer or OAuth server without a token.
    pub(super) needs_token: bool,
    pub(super) saved: Result<SavedServer, Unsaved>,
}

/// What a person sets for a server in its form.
pub struct ServerSettings {
    /// The name in the sidebar.
    pub name: String,
    /// How it is reached.
    pub spec: ServerSpec,
    /// The protocol revisions it is spoken to in.
    pub protocol: ProtocolMode,
    /// A bearer token typed into the form.
    pub token: Option<String>,
}

impl std::fmt::Debug for ServerSettings {
    /// Shows whether there is a token, never the token.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerSettings")
            .field("name", &self.name)
            .field("spec", &self.spec)
            .field("protocol", &self.protocol)
            .field("has_token", &self.token.is_some())
            .finish()
    }
}

/// What the detail pane shows, and the server its form is for.
#[derive(Debug, Default)]
pub struct ServerForm {
    /// Detail pane content.
    pub screen: Screen,
    /// Server index the form is editing (`None` = adding).
    pub editing: Option<usize>,
    /// The server the form saved and is connecting.
    ///
    /// The form stays open on it, showing how the connect goes under the
    /// fields, and closes once the connection is made. A failure leaves the
    /// settings there to change and try again.
    pub awaits: Option<usize>,
}

impl AppState {
    /// Returns the selected server when the detail pane is its settings form.
    ///
    /// The form stands in place of a row's detail when the server is off, or
    /// its connect failed. It does not in History, which stays readable without
    /// a session, nor on the add screen. The pane, the list, the sidebar pencil
    /// and the status bar all follow this one rule.
    pub fn settings_pane(&self) -> Option<usize> {
        if self.form.screen == Screen::AddServer || self.listing.mode == Mode::History {
            return None;
        }
        let index = self.selected_server?;
        matches!(
            self.servers.get(index)?.status,
            Status::Off | Status::Error(_)
        )
        .then_some(index)
    }

    /// Shows the add-server form.
    pub fn show_add_server(&mut self, cx: &mut Context<Self>) {
        self.form.editing = None;
        self.form.screen = Screen::AddServer;
        self.changed(cx);
    }

    /// Shows the form prefilled with the selected server's settings.
    pub fn show_edit_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_server
            && index < self.servers.len()
        {
            self.form.editing = Some(index);
            self.form.screen = Screen::AddServer;
            self.changed(cx);
        }
    }

    /// Leaves the add-server form.
    pub fn cancel_add_server(&mut self, cx: &mut Context<Self>) {
        self.form.editing = None;
        self.form.awaits = None;
        self.form.screen = Screen::Detail;
        self.changed(cx);
    }

    /// Connects server `index`, with the form kept open on it until it is up.
    ///
    /// The server was just saved from the form, or was saved already as the
    /// form holds it. Nobody is moved to a pane with nothing to show. A failure
    /// is written under the fields, where the settings can be changed and
    /// connected again.
    pub fn await_connect(&mut self, index: usize, cx: &mut Context<Self>) {
        // Selecting shows the detail pane; the form is put back over it.
        self.select_server(index, cx);
        // Nothing to wait for without a runtime to connect on.
        if self.bridge.is_none() {
            self.form.editing = None;
            return;
        }
        self.form.editing = Some(index);
        self.form.screen = Screen::AddServer;
        self.form.awaits = Some(index);
        self.connect(index, cx);
    }

    /// Saves server `index` with the settings in `edited`, then reconnects it.
    ///
    /// The database and keyring writes run off the GPUI thread
    /// ([`persistence::replace_server`]); the sidebar changes only once the
    /// row is saved, and the returned [`Saving`] says whether it was.
    pub fn update_server(
        &mut self,
        index: usize,
        edited: ServerSettings,
        cx: &mut Context<Self>,
    ) -> Saving {
        let Some(entry) = self.servers.get(index) else {
            return refused(Failure::NoServer);
        };
        let store = match self.writable_store() {
            Ok(store) => store,
            Err(error) => return refused(error),
        };
        let previous = entry.record.spec.clone();
        let mut record = entry.record.clone();
        record.name = edited.name;
        record.spec = edited.spec;
        record.protocol = edited.protocol;
        let token = edited.token;
        let secrets = self.secrets.clone();
        let (done, saving) = oneshot::channel();
        self.in_background(
            move || {
                let token = token.as_deref();
                persistence::replace_server(store.as_ref(), &*secrets, record, &previous, token)
            },
            move |state, saved, cx| {
                let saved = saved.unwrap_or_else(|| Err(Failure::Task("save")));
                let _ = done.send(saved.map(|saved| {
                    if let Some(index) = state.apply_edit(saved) {
                        state.await_connect(index, cx);
                    }
                }));
            },
            cx,
        );
        saving
    }

    /// Shows an edit the database accepted.
    ///
    /// `None` when the server was deleted while it was being saved.
    pub(super) fn apply_edit(&mut self, saved: SavedServer) -> Option<usize> {
        for (what, error) in saved.lost {
            self.note_failure(&what, error);
        }
        let index = self.server_index(&saved.record.id)?;
        // New settings may name another server: the challenge the old one
        // sent would steer the next sign-in to that server's metadata.
        if self.servers[index].record.spec != saved.record.spec {
            self.servers[index].auth_challenge = None;
        }
        self.servers[index].record = saved.record;
        Some(index)
    }

    /// Saves a new server, then selects and connects it.
    ///
    /// The database and keyring writes run off the GPUI thread
    /// ([`persistence::insert_server`]); the server appears only once its
    /// row is saved, and the returned [`Saving`] says whether it was.
    pub fn add_server(&mut self, added: ServerSettings, cx: &mut Context<Self>) -> Saving {
        let store = match self.writable_store() {
            Ok(store) => store,
            Err(error) => return refused(error),
        };
        let ServerSettings {
            name,
            spec,
            protocol,
            token,
        } = added;
        let secrets = self.secrets.clone();
        let (done, saving) = oneshot::channel();
        self.in_background(
            move || {
                let token = token.as_deref();
                let store = store.as_ref();
                Ok(persistence::insert_server(
                    store, &*secrets, &name, spec, protocol, token,
                )?)
            },
            move |state, saved, cx| {
                let saved = saved.unwrap_or_else(|| Err(Failure::Task("save")));
                let _ = done.send(saved.map(|saved| {
                    let index = state.push_saved(saved);
                    state.await_connect(index, cx);
                }));
            },
            cx,
        );
        saving
    }

    /// Puts a server the database accepted in the sidebar, without connecting.
    ///
    /// Returns its index.
    pub(super) fn push_saved(&mut self, saved: SavedServer) -> usize {
        for (what, error) in saved.lost {
            self.note_failure(&what, error);
        }
        self.servers.push(ServerEntry::new(saved.record));
        self.servers.len() - 1
    }

    /// Inserts a server without persistence or connection (demo data, tests).
    ///
    /// Returns its index.
    pub fn add_demo_server(&mut self, name: &str, spec: ServerSpec, status: Status) -> usize {
        let mut entry = ServerEntry::new(demo_record(name, spec));
        entry.status = status;
        self.servers.push(entry);
        let index = self.servers.len() - 1;
        if self.selected_server.is_none() {
            self.selected_server = Some(index);
        }
        index
    }

    /// Adds every server a client configuration named.
    ///
    /// The receiver resolves with the outcome once the rows and tokens are
    /// written, off the GPUI thread.
    ///
    /// Nothing is connected: an imported file can name a dozen servers, and
    /// spawning a dozen processes is not what "import" should mean. The
    /// first new server is selected so the Connect button is one click away.
    pub fn import_servers(
        &mut self,
        config: mcp_exchange::ImportedConfig,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Imported> {
        let mut result = Imported {
            skipped: config.skipped.len(),
            notes: config
                .skipped
                .iter()
                .map(|(name, why)| format!("`{name}` skipped: {why}"))
                .chain(config.notes.iter().cloned())
                .collect(),
            ..Imported::default()
        };
        let mut wanted = Vec::new();
        for server in config.servers {
            if self
                .servers
                .iter()
                .any(|other| other.record.name == server.name)
            {
                result.skipped += 1;
                result
                    .notes
                    .push(format!("`{}` is already in the sidebar", server.name));
                continue;
            }
            // A fresh keyring entry per server, the same shape the add form
            // mints, holding the token the file carried (if it carried one).
            let mut spec = server.spec;
            if let ServerSpec::Http { auth, .. } = &mut spec
                && let mcp_core::AuthRef::Bearer { keyring_id }
                | mcp_core::AuthRef::OAuth { keyring_id } = auth
            {
                *keyring_id = mcp_auth::new_keyring_id();
            }
            wanted.push((server.name, spec, server.token));
        }
        let store = self.writable_store();
        let secrets = self.secrets.clone();
        let (done, imported) = oneshot::channel();
        self.in_background(
            move || {
                let saved = wanted.into_iter().map(|(name, spec, token)| {
                    let needs_token = token.is_none() && keyring_id(&spec).is_some();
                    let saved = match &store {
                        // A client configuration has no protocol field.
                        Ok(store) => persistence::insert_server(
                            store.as_ref(),
                            &*secrets,
                            &name,
                            spec,
                            ProtocolMode::default(),
                            token.as_deref(),
                        ),
                        Err(error) => Err(Unsaved::Failed(error.to_string())),
                    };
                    ImportedServer {
                        name,
                        needs_token,
                        saved,
                    }
                });
                saved.collect::<Vec<_>>()
            },
            move |state, saved, cx| {
                let first = if let Some(saved) = saved {
                    state.apply_import(&mut result, saved)
                } else {
                    result.notes.push(Failure::Task("import").to_string());
                    state.note_failure("servers were not imported", Failure::Task("import"));
                    None
                };
                match first {
                    Some(index) => state.select_server(index, cx),
                    None => state.changed(cx),
                }
                let _ = done.send(result);
            },
            cx,
        );
        imported
    }

    /// Puts the servers an import saved in the sidebar and count every one into
    /// `result`.
    ///
    /// Returns the index of the first server added.
    pub(super) fn apply_import(
        &mut self,
        result: &mut Imported,
        saved: Vec<ImportedServer>,
    ) -> Option<usize> {
        let mut first = None;
        for server in saved {
            match server.saved {
                Ok(saved) => {
                    result.added += 1;
                    // A token the keyring refused is one the server still needs.
                    if server.needs_token || !saved.lost.is_empty() {
                        result.need_token += 1;
                    }
                    let index = self.push_saved(saved);
                    first.get_or_insert(index);
                }
                Err(Unsaved::Refused(error)) => {
                    result.skipped += 1;
                    result.notes.push(format!("`{}`: {error}", server.name));
                }
                // The name was not in the sidebar, so a failure here is a
                // lost write, not an entry the import chose to leave out.
                Err(Unsaved::Failed(error)) => {
                    result.not_saved += 1;
                    let what = format!("`{}` was not imported", server.name);
                    result.notes.push(format!("{what}: {error}"));
                    self.note_failure(&what, error);
                }
            }
        }
        first
    }
}

pub(crate) fn demo_record(name: &str, spec: ServerSpec) -> ServerRecord {
    ServerRecord {
        id: uuid::Uuid::now_v7().to_string(),
        name: name.to_owned(),
        spec,
        policy: mcp_core::ServerRequestPolicy::default(),
        protocol: ProtocolMode::default(),
    }
}
