//! What the palette offers, by group, for the state the app is in.
//!
//! Every entry fires an action that is also a key binding or a menu item.

use gpui_kit::component::command::{CommandGroup, CommandItem};
use gpui_kit::{Action, App};
use mcp_core::{AuthRef, ServerSpec};

use crate::actions::{
    AddServer, Call, CancelCall, CheckForUpdates, ClearHistory, ClearLog, DeleteServer, Disconnect,
    EditServer, FilterLog, ForgetCredentials, ImportConfig, OpenSettings, Reconnect, SelectServer,
    ShowHistory, ShowPrompts, ShowResources, ShowServer, ShowTools, ToggleDisplayNames, ToggleLog,
    ToggleResponse, ToggleTheme, ToggleUpdateChecks, ZoomLog,
};
use crate::state::{AppState, Mode, Status};
use crate::update::Update;
use output_items::{copy_items, export_items};

mod output_items;

/// Returns the palette's groups for what `state` shows now.
///
/// Copying and exporting are the point of a debugger, so both are in the
/// palette as well as in the menu bar.
pub(super) fn groups(state: &AppState, cx: &App) -> [CommandGroup; 5] {
    let updates_on = cx.try_global::<Update>().is_none_or(Update::on);
    [
        ("Servers", server_items(state)),
        ("Views", view_items(state)),
        ("Actions", action_items(state, updates_on)),
        ("Copy", copy_items(state)),
        ("Export", export_items(state)),
    ]
    .map(|(label, items)| CommandGroup::new().label(label).items(items))
}

/// Returns how the selected server is signed in to, when it is over HTTP.
fn auth(state: &AppState) -> Option<&AuthRef> {
    match &state.server()?.record.spec {
        ServerSpec::Http { auth, .. } => Some(auth),
        ServerSpec::Stdio { .. } => None,
    }
}

/// Returns an entry that reads `label` and fires `action`.
fn item(label: &'static str, action: impl Action, keywords: &[&'static str]) -> CommandItem {
    CommandItem::new()
        .label(label)
        .keywords(keywords.iter().copied())
        .action(Box::new(action))
}

/// Returns the entries that choose, add, connect and change a server.
fn server_items(state: &AppState) -> Vec<CommandItem> {
    let is_connected = state
        .server()
        .is_some_and(|server| server.status == Status::Connected);
    let mut items: Vec<CommandItem> = state
        .servers
        .iter()
        .enumerate()
        .map(|(index, server)| {
            let name = &server.record.name;
            let dot = match server.status {
                Status::Connected => "connected",
                Status::Connecting => "connecting",
                Status::Off => "disconnected",
                Status::Error(_) => "error",
            };
            CommandItem::new()
                .label(format!("Switch to {name}"))
                .keywords([name.as_str(), dot])
                .checked(state.selected_server == Some(index))
                .action(Box::new(SelectServer { index }))
        })
        .collect();
    items.push(item("Add server", AddServer, &["new", "stdio", "http"]));
    items.push(item(
        "Import servers…",
        ImportConfig,
        &["config", "mcpservers", "servers", "file", "json"],
    ));
    if state.selected_server.is_some() {
        items.push(item(
            if is_connected { "Reconnect" } else { "Connect" },
            Reconnect,
            &["connect", "reconnect"],
        ));
        if is_connected {
            items.push(item("Disconnect", Disconnect, &["close"]));
        }
        items.push(item(
            "Edit server",
            EditServer,
            &["edit", "rename", "settings"],
        ));
        items.push(item(
            "Clear history…",
            ClearHistory,
            &["history", "calls", "delete", "forget"],
        ));
        if matches!(
            auth(state),
            Some(AuthRef::Bearer { .. } | AuthRef::OAuth { .. })
        ) {
            items.push(item(
                "Forget credentials…",
                ForgetCredentials,
                &["token", "oauth", "keyring", "sign out"],
            ));
        }
        items.push(item("Delete server…", DeleteServer, &["remove", "delete"]));
    }
    items
}

/// Returns the entries that say what the middle list shows.
fn view_items(state: &AppState) -> Vec<CommandItem> {
    vec![
        item("Show tools", ShowTools, &["tools"]).checked(state.listing.mode == Mode::Tools),
        item("Show resources", ShowResources, &["resources"])
            .checked(state.listing.mode == Mode::Resources),
        item("Show prompts", ShowPrompts, &["prompts"])
            .checked(state.listing.mode == Mode::Prompts),
        item("Show history", ShowHistory, &["history", "calls", "replay"])
            .checked(state.listing.mode == Mode::History),
        item(
            "Show server",
            ShowServer,
            &[
                "server",
                "capabilities",
                "instructions",
                "roots",
                "protocol",
            ],
        )
        .checked(state.listing.mode == Mode::Server),
        item(
            "Show display names",
            ToggleDisplayNames,
            &["names", "titles", "identifiers", "labels", "uri"],
        )
        .checked(state.preferences.display_names),
    ]
}

/// Returns the entries that call, and that change what the window shows.
fn action_items(state: &AppState, updates_on: bool) -> Vec<CommandItem> {
    let mut items = vec![
        item("Call", Call, &["run", "send", "read", "get", "replay"]),
        item(
            if state.log_view.is_open {
                "Hide logs"
            } else {
                "Show logs"
            },
            ToggleLog,
            &["log", "drawer", "events"],
        ),
        item(
            if state.log_view.is_zoomed {
                "Zoom logs out"
            } else {
                "Zoom logs in"
            },
            ZoomLog,
            &["log", "drawer", "zoom", "focus", "full"],
        ),
        item(
            if state.response_open {
                "Hide response"
            } else {
                "Show response"
            },
            ToggleResponse,
            &["response", "result", "answer", "panel"],
        ),
        item("Clear logs", ClearLog, &["log"]),
        item(
            "Filter logs",
            FilterLog,
            &["log", "search", "find", "text", "match"],
        ),
        item(
            if state.preferences.dark {
                "Light theme"
            } else {
                "Dark theme"
            },
            ToggleTheme,
            &["theme", "dark", "light"],
        ),
        item(
            "Open settings",
            OpenSettings,
            &[
                "preferences",
                "options",
                "theme",
                "gateway",
                "agents",
                "names",
                "updates",
            ],
        ),
        item(
            "Check for updates",
            CheckForUpdates,
            &["update", "upgrade", "version", "release", "new"],
        ),
        item(
            if updates_on {
                "Turn off update checks"
            } else {
                "Turn on update checks"
            },
            ToggleUpdateChecks,
            &["update", "upgrade", "version", "privacy", "network"],
        ),
    ];
    if state.response_pending() {
        items.insert(
            1,
            item("Cancel request", CancelCall, &["stop", "abort", "pending"]),
        );
    }
    items
}
