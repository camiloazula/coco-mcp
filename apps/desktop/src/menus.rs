//! The native menu bar and the global action handlers behind it.
//!
//! Menu items dispatch GPUI actions to the active window first and then to the
//! global listeners registered here. So `About`, `Quit` and the update check
//! work whichever window is in front.
//!
//! The Edit menu maps the standard OS actions onto gpui-kit's input actions,
//! which gives the text fields their menu-driven Cut / Copy / Paste on macOS.

use std::collections::HashSet;

use gpui_kit::component::Root;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, Context, Entity, Global, Menu, MenuItem, OsAction, WindowHandle};
use mcp_core::{AuthRef, ServerSpec};

use crate::APP_NAME;
use crate::actions::{
    About, AddServer, CancelCall, CheckForUpdates, ClearHistory, CommandPalette,
    CompareSnapshotFile, CopyBearerToken, CopyRequest, CopyRequestCurl, CopyResponse,
    CopyServerConfig, DeleteServer, Disconnect, EditServer, ExportConfig, ExportDocs,
    ExportHistory, ExportLog, ExportSnapshot, FilterLog, ForgetCredentials, ImportConfig,
    OpenSettings, Quit, Reconnect, ShowHistory, ShowPrompts, ShowResources, ShowServer, ShowTools,
    ToggleDisplayNames, ToggleLog, ToggleResponse, ToggleTheme, ToggleUpdateChecks, ZoomLog,
};
use crate::state::{AppState, Status};
use crate::views::{Workspace, about};

/// The About window, while one is open.
#[derive(Debug, Default)]
pub struct AboutWindow(Option<WindowHandle<Root>>);

impl Global for AboutWindow {}

/// Opens the About window, or brings the existing one to the front.
pub fn open_about(cx: &mut App) {
    let existing = cx.try_global::<AboutWindow>().and_then(|about| about.0);
    if let Some(handle) = about::open(existing.as_ref(), cx) {
        cx.global_mut::<AboutWindow>().0 = Some(handle);
    }
}

/// Returns the main window and its workspace.
///
/// Not found while that window is the one being updated: GPUI takes it out
/// meanwhile.
fn main_window(cx: &App) -> Option<(WindowHandle<Root>, Entity<Workspace>)> {
    cx.windows()
        .into_iter()
        .filter_map(|window| window.downcast::<Root>())
        .find_map(|window| {
            let view = window.read(cx).ok()?.view().clone();
            Some((window, view.downcast::<Workspace>().ok()?))
        })
}

/// Changes the main window's model, which every window reads.
fn with_model(cx: &mut App, change: impl FnOnce(&mut AppState, &mut Context<AppState>)) {
    if let Some((_, workspace)) = main_window(cx) {
        let state = workspace.read(cx).state.clone();
        state.update(cx, change);
    }
}

/// Opens Settings, asked for from a window that does not answer it.
///
/// About is one. The sheet opens over the main window, which comes to the
/// front.
pub fn open_settings(cx: &mut App) {
    if let Some((handle, workspace)) = main_window(cx) {
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            workspace.update(cx, |workspace, cx| workspace.open_settings(window, cx));
        });
    }
}

/// What a menu item needs before it can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Need {
    /// A selected server.
    Server,
    /// A server in session.
    Connection,
    /// A request under way.
    PendingRequest,
    /// A server reached by URL.
    Http,
    /// A server with a bearer token.
    BearerToken,
    /// A server whose credentials are in the keyring.
    Credentials,
    /// A response on screen.
    Response,
    /// What a server declared, from this connection or the last.
    Snapshot,
}

/// What can run now, which decides the menu items that are enabled.
///
/// The palette hides the same entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Available {
    met: HashSet<Need>,
    /// Whether the lists show display names.
    display_names: bool,
}

impl Available {
    /// Reads it off the model.
    pub fn of(state: &AppState) -> Self {
        let server = state.server();
        let spec = server.map(|server| &server.record.spec);
        let has_bearer = matches!(
            spec,
            Some(ServerSpec::Http {
                auth: AuthRef::Bearer { .. },
                ..
            })
        );
        let needs = [
            (Need::Server, server.is_some()),
            (
                Need::Connection,
                server.is_some_and(|server| server.status == Status::Connected),
            ),
            (Need::PendingRequest, state.response_pending()),
            (Need::Http, matches!(spec, Some(ServerSpec::Http { .. }))),
            (Need::BearerToken, has_bearer),
            (
                Need::Credentials,
                spec.is_some_and(|spec| crate::state::keyring_id(spec).is_some()),
            ),
            (Need::Response, state.response().is_some()),
            (Need::Snapshot, state.snapshot().is_some()),
        ];
        Self {
            met: needs
                .into_iter()
                .filter_map(|(need, is_met)| is_met.then_some(need))
                .collect(),
            display_names: state.preferences.display_names,
        }
    }

    /// Whether nothing meets `need` now.
    fn lacks(&self, need: Need) -> bool {
        !self.met.contains(&need)
    }
}

/// What the menu bar was last installed for.
///
/// It is rebuilt only when that changes, rather than on every change to the
/// model.
#[derive(Debug, Default)]
struct Installed(Option<Available>);

impl Global for Installed {}

/// Registers the global handlers and installs the menu bar.
pub fn install(cx: &mut App) {
    cx.set_global(AboutWindow::default());
    cx.on_action(|_: &About, cx| open_about(cx));
    // Reached when the window in front does not answer these, such as
    // About, or the main window before anything in it holds the keyboard.
    // GPUI takes that window out while it dispatches, so they run after.
    cx.on_action(|_: &OpenSettings, cx| cx.defer(open_settings));
    cx.on_action(|_: &ToggleTheme, cx| {
        cx.defer(|cx| {
            with_model(cx, |state, cx| {
                let dark = !state.preferences.dark;
                state.set_dark(dark, cx);
            });
        });
    });
    cx.on_action(|_: &ToggleDisplayNames, cx| {
        cx.defer(|cx| {
            with_model(cx, |state, cx| {
                let on = !state.preferences.display_names;
                state.set_display_names(on, cx);
            });
        });
    });
    cx.on_action(|_: &CheckForUpdates, cx| crate::update::check(crate::update::Asked::ByHand, cx));
    cx.on_action(|_: &ToggleUpdateChecks, cx| crate::update::toggle_checks(cx));
    cx.on_action(|_: &Quit, cx| cx.quit());
    refresh(Available::default(), cx);
}

/// Installs the menu bar with the items `available` allows, unless it already
/// is.
pub fn refresh(available: Available, cx: &mut App) {
    if cx
        .try_global::<Installed>()
        .is_some_and(|installed| installed.0.as_ref() == Some(&available))
    {
        return;
    }
    cx.set_menus(menu_bar(&available));
    cx.set_global(Installed(Some(available)));
}

fn menu_bar(available: &Available) -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu {
        name: name.into(),
        items,
        disabled: false,
    };
    vec![
        menu(
            APP_NAME,
            vec![
                MenuItem::action(format!("About {APP_NAME}"), About),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action(format!("Quit {APP_NAME}"), Quit),
            ],
        ),
        // Everything a debugger is used for ends in taking data out, so
        // the exports get a File menu of their own rather than hiding under
        // the palette.
        menu(
            "File",
            vec![
                MenuItem::action("Import Servers…", ImportConfig),
                MenuItem::separator(),
                MenuItem::action("Export Snapshot…", ExportSnapshot)
                    .disabled(available.lacks(Need::Snapshot)),
                MenuItem::action("Export Docs…", ExportDocs)
                    .disabled(available.lacks(Need::Snapshot)),
                MenuItem::action("Export Log…", ExportLog).disabled(available.lacks(Need::Server)),
                MenuItem::action("Export History…", ExportHistory)
                    .disabled(available.lacks(Need::Server)),
                MenuItem::separator(),
                MenuItem::action("Export Server Config…", ExportConfig)
                    .disabled(available.lacks(Need::Server)),
                MenuItem::separator(),
                MenuItem::action("Compare with Snapshot File…", CompareSnapshotFile)
                    .disabled(available.lacks(Need::Snapshot)),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Copy Response", CopyResponse)
                    .disabled(available.lacks(Need::Response)),
                MenuItem::action("Copy Request as JSON-RPC", CopyRequest)
                    .disabled(available.lacks(Need::Server)),
                MenuItem::action("Copy Request as curl", CopyRequestCurl)
                    .disabled(available.lacks(Need::Http)),
            ],
        ),
        menu(
            "Server",
            vec![
                MenuItem::action("Add Server…", AddServer),
                MenuItem::action("Edit Server…", EditServer)
                    .disabled(available.lacks(Need::Server)),
                MenuItem::separator(),
                MenuItem::action("Reconnect", Reconnect).disabled(available.lacks(Need::Server)),
                MenuItem::action("Disconnect", Disconnect)
                    .disabled(available.lacks(Need::Connection)),
                MenuItem::action("Cancel Request", CancelCall)
                    .disabled(available.lacks(Need::PendingRequest)),
                MenuItem::separator(),
                MenuItem::action("Copy Server Config", CopyServerConfig)
                    .disabled(available.lacks(Need::Server)),
                // Named for what it does: everything else redacts the token.
                MenuItem::action("Copy Bearer Token", CopyBearerToken)
                    .disabled(available.lacks(Need::BearerToken)),
                MenuItem::action("Forget Credentials…", ForgetCredentials)
                    .disabled(available.lacks(Need::Credentials)),
                MenuItem::separator(),
                MenuItem::action("Clear History…", ClearHistory)
                    .disabled(available.lacks(Need::Server)),
                MenuItem::action("Delete Server…", DeleteServer)
                    .disabled(available.lacks(Need::Server)),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Tools", ShowTools),
                MenuItem::action("Resources", ShowResources),
                MenuItem::action("Prompts", ShowPrompts),
                MenuItem::action("History", ShowHistory),
                MenuItem::action("Server", ShowServer),
                MenuItem::separator(),
                MenuItem::action("Show Display Names", ToggleDisplayNames)
                    .checked(available.display_names),
                MenuItem::separator(),
                MenuItem::action("Toggle Log", ToggleLog),
                MenuItem::action("Zoom Log", ZoomLog),
                MenuItem::action("Filter Log", FilterLog),
                MenuItem::action("Toggle Response", ToggleResponse),
                MenuItem::action("Toggle Theme", ToggleTheme),
                MenuItem::action("Command Palette", CommandPalette),
            ],
        ),
        // GPUI hands a menu named "Window" to the OS as the windows menu.
        menu("Window", vec![]),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn disabled(items: &[MenuItem], name: &str) -> bool {
        items
            .iter()
            .find_map(|item| match item {
                MenuItem::Action {
                    name: n, disabled, ..
                } if n.as_ref() == name => Some(*disabled),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no item {name}"))
    }

    #[test]
    fn what_cannot_run_is_disabled() {
        let mut state = AppState::new(None, None);
        let none = menu_bar(&Available::of(&state));
        assert!(disabled(&none[3].items, "Delete Server…"), "no server");
        assert!(!disabled(&none[3].items, "Add Server…"));
        let spec = ServerSpec::Http {
            url: "https://remote.test/mcp".into(),
            headers: BTreeMap::default(),
            auth: AuthRef::Bearer {
                keyring_id: "k".into(),
            },
        };
        state.add_demo_server("remote", spec, Status::Off);
        let off = menu_bar(&Available::of(&state));
        let server = &off[3].items;
        assert!(!disabled(server, "Delete Server…"));
        assert!(!disabled(server, "Copy Bearer Token"));
        assert!(!disabled(server, "Forget Credentials…"));
        assert!(disabled(server, "Disconnect"), "not connected");
        assert!(disabled(server, "Cancel Request"), "nothing pending");
        assert!(!disabled(&off[2].items, "Copy Request as curl"));
    }
}
