//! The copy and export actions: what each clipboard entry and save panel
//! writes.

use gpui_kit::{App, Context};

use super::{
    Export, bearer_token, client_config, export_ready, request_curl, request_message, response_json,
};
use crate::views::Workspace;

/// Copies the whole response, or says why there is nothing to copy.
pub fn copy_response(workspace: &Workspace, cx: &mut Context<Workspace>) {
    match response_json(workspace, cx) {
        Some(text) => crate::clip::copy(text, "response", cx),
        None => crate::clip::announce_nothing("No response yet", cx),
    }
}

/// Copies the current request as a JSON-RPC message.
pub fn copy_request(workspace: &Workspace, cx: &mut Context<Workspace>) {
    match request_message(workspace, cx) {
        Some(message) => crate::clip::copy(mcp_exchange::pretty(&message), "request", cx),
        None => crate::clip::announce_nothing("Nothing selected to send", cx),
    }
}

/// Copies the current request as a `curl` command.
pub fn copy_request_curl(workspace: &Workspace, cx: &mut Context<Workspace>) {
    match request_curl(workspace, cx) {
        Some(text) => crate::clip::copy(text, "curl command", cx),
        None => crate::clip::announce_nothing("A curl command needs an HTTP server", cx),
    }
}

/// Copies the client configuration, naming any credential left out of it.
pub fn copy_server_config(workspace: &Workspace, cx: &mut Context<Workspace>) {
    let config = client_config(workspace, cx);
    let note = if config.notes.is_empty() {
        "config".to_owned()
    } else {
        format!("Config · {} credential left out", config.notes.len())
    };
    crate::clip::copy(config.text(), note, cx);
}

/// Copies the selected server's bearer token.
///
/// A keyring can block (a locked keychain asks the user), so it is read on the
/// blocking pool; a model without a bridge reads it in place.
pub fn copy_bearer_token(workspace: &Workspace, cx: &mut Context<Workspace>) {
    let (key, secrets, bridge) = {
        let state = workspace.state.read(cx);
        let key = state
            .server()
            .and_then(|server| crate::state::keyring_id(&server.record.spec));
        (key, state.secrets.clone(), state.bridge.clone())
    };
    let (Some(key), Some(bridge)) = (key, bridge) else {
        return copy_token(bearer_token(workspace, cx), cx);
    };
    let read = bridge.run_blocking(move || secrets.get(&key).ok().flatten());
    cx.spawn(async move |_, cx| {
        let token = read.await.flatten();
        cx.update(|cx| copy_token(token, cx));
    })
    .detach();
}

/// Asks for a path and writes one of the exports there.
///
/// It writes once the export is ready ([`export_ready`]).
pub fn export_file(workspace: &Workspace, kind: Export, cx: &mut Context<Workspace>) {
    let mut export = export_ready(workspace, kind, cx);
    match export.try_recv() {
        Ok(Some(export)) => save_export(kind, export, cx),
        Ok(None) => cx
            .spawn(async move |_, cx| {
                // Dropped when the server was deleted first: nothing to write.
                if let Ok(export) = export.await {
                    cx.update(|cx| save_export(kind, export, cx));
                }
            })
            .detach(),
        Err(_) => {}
    }
}

/// Offers the save panel for an export, or says there is nothing to write.
fn save_export(kind: Export, export: Option<(String, Vec<u8>)>, cx: &mut App) {
    match export {
        Some((name, contents)) => crate::clip::save(name, contents, cx),
        None => crate::clip::announce_nothing(format!("No {} to export", kind.label()), cx),
    }
}

/// Copies a bearer token read from the keyring, or says there is none.
fn copy_token(token: Option<String>, cx: &mut App) {
    match token {
        Some(token) => crate::clip::copy(token, "bearer token", cx),
        None => crate::clip::announce_nothing("No token for this server", cx),
    }
}
