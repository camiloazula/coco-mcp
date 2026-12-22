//! The middle list: its rows, its filter and its selection.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::Context;
use mcp_core::{ListFailure, Prompt, Resource, Snapshot, Tool};

use super::AppState;
use super::call_history::HistoryLoad;
use super::mode::Mode;
use super::server_entry::{ServerEntry, Status};
use super::server_form::Screen;

/// An entry of the middle list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Tool name, resource URI, prompt name or call id: the selection key.
    pub name: String,
    /// What the row shows (the same as `name` except in history).
    pub label: String,
    /// Right-aligned muted text (history: the time).
    pub meta: Option<String>,
    /// Whether the row is drawn in the error colour (history: failed calls).
    pub failed: bool,
    /// Whether the server added or altered the item since it was selected.
    pub changed: bool,
    /// Whether the session is subscribed to the item (resources).
    pub watched: bool,
    /// What else the filter may match, lowercased.
    ///
    /// A history row carries the call's kind, status, error, arguments and
    /// result.
    pub text: Option<Rc<str>>,
    /// The agent that made the call through the gateway (history rows).
    pub agent: Option<String>,
}

impl Item {
    fn named(name: &str, label: &str) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            meta: None,
            failed: false,
            changed: false,
            text: None,
            watched: false,
            agent: None,
        }
    }
}

/// What the middle list was built from.
#[derive(Debug, PartialEq, Eq)]
struct ItemsKey {
    server: Option<String>,
    rev: u64,
    mode: Mode,
    filter: String,
    display_names: bool,
}

/// The middle list, built once per change of what it is built from.
///
/// A render, a selection and every lookup of the selected item read it, so it
/// is not built on every read.
#[derive(Debug, Default)]
pub(super) struct ItemsCache {
    key: Option<ItemsKey>,
    rows: Rc<[Item]>,
    /// Rows before the filter.
    total: usize,
}

/// Name of the Server view's Settings section, whose row opens the edit form.
pub const SETTINGS_SECTION: &str = "settings";

/// What the middle list shows, and the row selected in it.
#[derive(Debug)]
pub struct Listing {
    /// Which list it is.
    pub mode: Mode,
    /// Selected row of the filtered list.
    pub selected: Option<usize>,
    /// Filter text.
    pub filter: String,
    /// The filtered list, see [`AppState::items`].
    rows: RefCell<ItemsCache>,
}

impl Default for Listing {
    fn default() -> Self {
        Self {
            mode: Mode::Tools,
            selected: None,
            filter: String::new(),
            rows: RefCell::default(),
        }
    }
}

impl AppState {
    /// Returns the lists behind `mode` that the server could not deliver.
    ///
    /// The selected server advertised them. An empty list is then not mistaken
    /// for an empty server.
    pub fn list_failures(&self, mode: Mode) -> Vec<ListFailure> {
        let Some(snap) = self.snapshot() else {
            return Vec::new();
        };
        snap.list_failures
            .iter()
            .filter(|failure| mode.list_methods().contains(&failure.method.as_str()))
            .cloned()
            .collect()
    }

    /// Returns the item count of `mode` for the selected server.
    ///
    /// `None` without a snapshot, and for History until the stored calls are
    /// read.
    pub fn count(&self, mode: Mode) -> Option<usize> {
        let snap = self.snapshot()?;
        Some(match mode {
            Mode::Tools => snap.tools.len(),
            Mode::Resources => snap.resources.len() + snap.resource_templates.len(),
            Mode::Prompts => snap.prompts.len(),
            // No number until the stored calls are read, so a server whose
            // history is still unread does not look as if it had none.
            Mode::History => {
                return self
                    .server()
                    .filter(|server| server.history.load == HistoryLoad::Read)
                    .map(|server| server.history.calls().len());
            }
            Mode::Server => return None,
        })
    }

    /// Whether a row of the middle list opens anything.
    ///
    /// History is read from the database, so its rows always open. The other
    /// lists are what the server declared. Without a session the pane shows the
    /// server's settings, or that it connects, instead. Their rows are then the
    /// last connection's, shown but not opened.
    pub fn list_opens(&self) -> bool {
        self.listing.mode == Mode::History
            || self
                .server()
                .is_some_and(|server| server.status == Status::Connected)
    }

    /// Returns the filtered rows of the middle list.
    ///
    /// They are built again only when the selected server, its snapshot or
    /// history, the mode or the filter changed. Every other read shares the
    /// rows built last.
    pub fn items(&self) -> Rc<[Item]> {
        let server = self.server();
        let fresh = self.listing.rows.borrow().key.as_ref().is_some_and(|key| {
            key.server.as_deref() == server.map(|server| server.record.id.as_str())
                && key.rev == server.map_or(0, ServerEntry::revision)
                && key.mode == self.listing.mode
                && key.filter == self.listing.filter
                && key.display_names == self.preferences.display_names
        });
        if !fresh {
            let all = self.all_items();
            let total = all.len();
            let needle = crate::find::lower(&self.listing.filter);
            let rows = all
                .into_iter()
                .filter(|i| {
                    needle.is_empty()
                        || crate::find::lower(&i.label).contains(&needle)
                        || crate::find::lower(&i.name).contains(&needle)
                        || i.text.as_deref().is_some_and(|text| text.contains(&needle))
                })
                .collect();
            *self.listing.rows.borrow_mut() = ItemsCache {
                key: Some(ItemsKey {
                    server: server.map(|server| server.record.id.clone()),
                    rev: server.map_or(0, ServerEntry::revision),
                    mode: self.listing.mode,
                    filter: self.listing.filter.clone(),
                    display_names: self.preferences.display_names,
                }),
                rows,
                total,
            };
        }
        self.listing.rows.borrow().rows.clone()
    }

    /// Returns the rows of the middle list before the filter.
    pub fn items_total(&self) -> usize {
        self.items();
        self.listing.rows.borrow().total
    }

    /// Returns `filtered/total` for the filter row.
    ///
    /// It is blank while the stored calls of the History on screen are read, as
    /// the sidebar count is.
    pub fn list_count(&self) -> String {
        if self.history_reading() {
            return String::new();
        }
        let shown = self.items().len();
        format!("{shown}/{}", self.listing.rows.borrow().total)
    }

    /// Returns every row of the middle list, before the filter.
    fn all_items(&self) -> Vec<Item> {
        if self.listing.mode == Mode::History {
            return self
                .server()
                .map(|entry| entry.history.items())
                .unwrap_or_default();
        }
        if self.listing.mode == Mode::Server {
            return if self.server().is_some() {
                server_sections(self.snapshot())
            } else {
                Vec::new()
            };
        }
        let Some(snap) = self.snapshot() else {
            return Vec::new();
        };
        let marked = |mut item: Item| {
            if let Some(server) = self.server() {
                item.changed = server.is_changed(self.listing.mode, &item.name);
                item.watched = self.listing.mode == Mode::Resources
                    && server.subscriptions.contains(&item.name);
            }
            item
        };
        // A row shows the identifier a request names, or the display name
        // when the person chose those; the identifier stays the key a
        // selection is kept by. The filter matches every name the item has,
        // so a search finds the same rows either way.
        let named = |id: &str, display: &str, names: &[Option<&str>]| {
            let mut item = Item::named(
                id,
                if self.preferences.display_names {
                    display
                } else {
                    id
                },
            );
            let mut also: Vec<String> = Vec::new();
            for name in names.iter().flatten().filter(|n| **n != id) {
                let name = crate::find::lower(name);
                if !also.contains(&name) {
                    also.push(name);
                }
            }
            item.text = (!also.is_empty()).then(|| Rc::from(also.join("\n")));
            item
        };
        let items: Vec<Item> = match self.listing.mode {
            Mode::Tools => snap
                .tools
                .iter()
                .map(|tool| {
                    named(
                        &tool.name,
                        tool.display_name(),
                        &[Some(tool.display_name())],
                    )
                })
                .collect(),
            Mode::Resources => snap
                .resources
                .iter()
                .map(|resource| {
                    let names = [resource.title.as_deref(), Some(resource.name.as_str())];
                    named(&resource.uri, resource.display_name(), &names)
                })
                .chain(snap.resource_templates.iter().map(|template| {
                    let names = [template.title.as_deref(), Some(template.name.as_str())];
                    named(&template.uri_template, template.display_name(), &names)
                }))
                .collect(),
            Mode::Prompts => snap
                .prompts
                .iter()
                .map(|prompt| {
                    named(
                        &prompt.name,
                        prompt.display_name(),
                        &[Some(prompt.display_name())],
                    )
                })
                .collect(),
            Mode::Server | Mode::History => Vec::new(),
        };
        items.into_iter().map(marked).collect()
    }

    /// Returns the name of the selected item.
    pub fn selected_name(&self) -> Option<String> {
        let items = self.items();
        self.listing
            .selected
            .and_then(|i| items.get(i))
            .map(|i| i.name.clone())
    }

    /// Returns the selected tool.
    pub fn selected_tool(&self) -> Option<&Tool> {
        let name = self.selected_name()?;
        self.snapshot()?.tool(&name)
    }

    /// Returns the selected resource (concrete).
    pub fn selected_resource(&self) -> Option<&Resource> {
        let name = self.selected_name()?;
        self.snapshot()?.resource(&name)
    }

    /// Returns the selected resource template.
    pub fn selected_template(&self) -> Option<&mcp_core::ResourceTemplate> {
        let name = self.selected_name()?;
        self.snapshot()?
            .resource_templates
            .iter()
            .find(|template| template.uri_template == name)
    }

    /// Returns the selected prompt.
    pub fn selected_prompt(&self) -> Option<&Prompt> {
        let name = self.selected_name()?;
        self.snapshot()?.prompt(&name)
    }

    /// Switches list mode.
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.listing.mode != mode {
            self.listing.mode = mode;
            self.listing.selected = None;
            self.listing.filter.clear();
        }
        self.form.screen = Screen::Detail;
        self.show_history(cx);
        self.show_snapshots(cx);
        self.changed(cx);
    }

    /// Selects a row of the filtered list.
    pub fn select_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.items().len() {
            self.listing.selected = Some(index);
            self.form.screen = Screen::Detail;
            if let (Some(server), Some(name)) = (self.selected_server, self.selected_name()) {
                let mode = self.listing.mode;
                self.servers[server].seen(mode, &name);
            }
            self.changed(cx);
        }
    }

    /// Selects row `index` as a click does.
    ///
    /// The Server view's Settings row opens the form that edits the server
    /// rather than a section; moving onto it with the keyboard
    /// ([`Self::select_item`]) only shows it.
    pub fn open_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.list_opens() {
            return;
        }
        self.select_item(index, cx);
        if self.listing.mode == Mode::Server
            && self.selected_name().as_deref() == Some(SETTINGS_SECTION)
        {
            self.show_edit_selected(cx);
        }
    }

    /// Switches to `mode` and selects the row named `name`.
    ///
    /// Returns whether it exists.
    pub fn select_named(&mut self, mode: Mode, name: &str, cx: &mut Context<Self>) -> bool {
        self.set_mode(mode, cx);
        let index = self.items().iter().position(|i| i.name == name);
        match index {
            Some(index) => {
                self.select_item(index, cx);
                true
            }
            None => false,
        }
    }

    /// Moves the list selection by `delta`, clamped.
    ///
    /// Nothing moves while the History on screen is read, its rows not drawn
    /// yet, nor in a list whose rows open nothing ([`Self::list_opens`]).
    pub fn move_item(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.history_reading() || !self.list_opens() {
            return;
        }
        let len = self.items().len();
        if len == 0 {
            return;
        }
        let next = match self.listing.selected {
            None if delta > 0 => 0,
            None => len - 1,
            Some(i) => i.saturating_add_signed(delta).min(len - 1),
        };
        self.select_item(next, cx);
    }

    /// Updates the filter text.
    pub fn set_filter(&mut self, text: String, cx: &mut Context<Self>) {
        if self.listing.filter != text {
            self.listing.filter = text;
            self.listing.selected = None;
            self.changed(cx);
        }
    }
}

/// Returns the sections of the Server view that have something to show.
///
/// They are those the snapshot has something for, and Settings, which every
/// server has, connected or not.
fn server_sections(snap: Option<&Snapshot>) -> Vec<Item> {
    let mut sections = Vec::new();
    if let Some(snap) = snap {
        sections.push(Item::named("server", "Server info"));
        sections.push(Item::named("capabilities", "Capabilities"));
        if snap.instructions.is_some() {
            sections.push(Item::named("instructions", "Instructions"));
        }
        sections.push(Item::named("lists", "Lists"));
        sections.push(Item::named("snapshots", "Snapshots"));
        sections.push(Item::named("roots", "Roots"));
    }
    sections.push(Item::named(SETTINGS_SECTION, "Settings"));
    sections
}
