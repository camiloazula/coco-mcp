//! The actions the window answers, from the keyboard, the menus and the palette.

use gpui_kit::{Context, InteractiveElement};

use super::Workspace;
use crate::actions::{
    AddServer, CancelCall, ClearHistory, ClearLog, CommandPalette, CompareSnapshotFile,
    CopyBearerToken, CopyRequest, CopyRequestCurl, CopyResponse, CopyServerConfig, DeleteServer,
    Disconnect, EditServer, ExportConfig, ExportDocs, ExportHistory, ExportLog, ExportSnapshot,
    ForgetCredentials, ImportConfig, OpenSettings, Quit, Reconnect, SelectServer, ShowHistory,
    ShowPrompts, ShowResources, ShowServer, ShowTools, ToggleDisplayNames, ToggleLog,
    ToggleResponse, ToggleTheme, ZoomLog,
};
use crate::state::{AppState, Mode};
use crate::views::copy::{Export, clipboard, import};

/// Returns `element` answering every action of the window.
pub(super) fn with_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    let element = request_actions(element, cx);
    let element = log_actions(element, cx);
    let element = list_actions(element, cx);
    let element = server_actions(element, cx);
    let element = copy_actions(element, cx);
    window_actions(element, cx)
}

/// Answers what a request does: sending it, cancelling it and closing what is open.
fn request_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(Workspace::on_call))
        .on_action(cx.listener(|this, _: &CancelCall, _, cx| {
            this.state.update(cx, AppState::cancel_response);
        }))
        .on_action(cx.listener(Workspace::on_cancel))
        .on_action(cx.listener(|this, _: &ToggleResponse, _, cx| {
            this.state.update(cx, AppState::toggle_response);
        }))
}

/// Answers the log drawer.
fn log_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(|this, _: &ToggleLog, _, cx| {
            this.state.update(cx, AppState::toggle_drawer);
        }))
        .on_action(cx.listener(|this, _: &ZoomLog, _, cx| {
            this.state.update(cx, AppState::toggle_drawer_zoom);
        }))
        .on_action(cx.listener(|this, _: &ClearLog, _, cx| {
            this.state.update(cx, AppState::clear_log);
        }))
        .on_action(cx.listener(Workspace::on_filter_log))
}

/// Answers what the middle list shows.
fn list_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(|this, _: &ShowTools, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_mode(Mode::Tools, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowResources, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_mode(Mode::Resources, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowPrompts, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_mode(Mode::Prompts, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowHistory, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_mode(Mode::History, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowServer, _, cx| {
            this.state
                .update(cx, |state, cx| state.set_mode(Mode::Server, cx));
        }))
        .on_action(cx.listener(|this, _: &ToggleDisplayNames, _, cx| {
            let on = !this.state.read(cx).preferences.display_names;
            this.state
                .update(cx, |state, cx| state.set_display_names(on, cx));
        }))
        .on_action(cx.listener(|this, _: &ClearHistory, _, cx| {
            this.state.update(cx, AppState::request_clear_history);
        }))
}

/// Answers the servers: adding, choosing, changing and connecting one.
fn server_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(|this, _: &AddServer, window, cx| this.open_add_server(window, cx)))
        .on_action(cx.listener(|_, _: &ImportConfig, _, cx| import::import_config_file(cx)))
        .on_action(cx.listener(|this, action: &SelectServer, _, cx| {
            let index = action.index;
            this.state
                .update(cx, |state, cx| state.select_server(index, cx));
        }))
        .on_action(cx.listener(|this, _: &EditServer, window, cx| {
            this.close_settings(window, cx);
            // Where the pane already shows the server's settings, go to
            // them rather than open a second copy over them.
            if !this.focus_settings_pane(window, cx) {
                this.state.update(cx, AppState::show_edit_selected);
            }
        }))
        .on_action(cx.listener(|this, _: &DeleteServer, _, cx| {
            this.state.update(cx, AppState::request_delete_selected);
        }))
        .on_action(cx.listener(|this, _: &Disconnect, _, cx| {
            this.state.update(cx, |state, cx| {
                if let Some(index) = state.selected_server {
                    state.disconnect(index, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &Reconnect, _, cx| {
            this.state.update(cx, |state, cx| {
                if let Some(index) = state.selected_server {
                    state.connect(index, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &ForgetCredentials, _, cx| {
            this.state.update(cx, AppState::request_forget_credentials);
        }))
        .on_action(
            cx.listener(|_, _: &CompareSnapshotFile, _, cx| import::compare_snapshot_file(cx)),
        )
}

/// Answers what is copied or written to a file.
fn copy_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(|this, _: &CopyResponse, _, cx| clipboard::copy_response(this, cx)))
        .on_action(cx.listener(|this, _: &CopyRequest, _, cx| clipboard::copy_request(this, cx)))
        .on_action(
            cx.listener(|this, _: &CopyRequestCurl, _, cx| clipboard::copy_request_curl(this, cx)),
        )
        .on_action(cx.listener(|this, _: &CopyServerConfig, _, cx| {
            clipboard::copy_server_config(this, cx);
        }))
        .on_action(
            cx.listener(|this, _: &CopyBearerToken, _, cx| clipboard::copy_bearer_token(this, cx)),
        )
        .on_action(cx.listener(|this, _: &ExportSnapshot, _, cx| {
            clipboard::export_file(this, Export::Snapshot, cx);
        }))
        .on_action(
            cx.listener(|this, _: &ExportLog, _, cx| clipboard::export_file(this, Export::Log, cx)),
        )
        .on_action(cx.listener(|this, _: &ExportHistory, _, cx| {
            clipboard::export_file(this, Export::History, cx);
        }))
        .on_action(cx.listener(|this, _: &ExportConfig, _, cx| {
            clipboard::export_file(this, Export::Config, cx);
        }))
        .on_action(
            cx.listener(|this, _: &ExportDocs, window, cx| this.open_export_docs(window, cx)),
        )
}

/// Answers the window itself: its theme, Settings, the palette and quitting.
fn window_actions<E: InteractiveElement>(element: E, cx: &Context<Workspace>) -> E {
    element
        .on_action(cx.listener(|this, _: &ToggleTheme, _, cx| {
            let dark = !this.state.read(cx).preferences.dark;
            this.state.update(cx, |state, cx| state.set_dark(dark, cx));
        }))
        .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
        .on_action(cx.listener(|this, _: &CommandPalette, window, cx| {
            if this.palette.is_open {
                this.close_palette(window, cx);
            } else {
                this.open_palette(window, cx);
            }
        }))
        .on_action(|_: &Quit, _, cx| cx.quit())
}
