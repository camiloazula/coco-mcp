//! What the palette offers to copy, and to write to a file.

use gpui_kit::component::command::CommandItem;
use mcp_core::AuthRef;

use super::{auth, item};
use crate::actions::{
    CompareSnapshotFile, CopyBearerToken, CopyRequest, CopyRequestCurl, CopyResponse,
    CopyServerConfig, ExportConfig, ExportDocs, ExportHistory, ExportLog, ExportSnapshot,
};
use crate::state::AppState;

/// Returns the entries that copy something.
pub(super) fn copy_items(state: &AppState) -> Vec<CommandItem> {
    let mut items = vec![
        item("Copy response", CopyResponse, &["result", "json", "output"]),
        item(
            "Copy request as JSON-RPC",
            CopyRequest,
            &["jsonrpc", "message", "send"],
        ),
    ];
    if auth(state).is_some() {
        items.push(item(
            "Copy request as curl",
            CopyRequestCurl,
            &["curl", "shell", "http", "reproduce"],
        ));
    }
    if state.selected_server.is_some() {
        items.push(item(
            "Copy server config",
            CopyServerConfig,
            &["mcpservers", "servers", "clients", "json"],
        ));
    }
    if matches!(auth(state), Some(AuthRef::Bearer { .. })) {
        items.push(item(
            "Copy bearer token",
            CopyBearerToken,
            &["secret", "keyring", "authorization"],
        ));
    }
    items
}

/// Returns the entries that write a file, or read one to compare.
pub(super) fn export_items(state: &AppState) -> Vec<CommandItem> {
    let mut items = vec![
        item(
            "Export snapshot…",
            ExportSnapshot,
            &["save", "file", "baseline", "diff"],
        ),
        item(
            "Export docs…",
            ExportDocs,
            &[
                "documentation",
                "html",
                "site",
                "swagger",
                "pages",
                "static",
            ],
        ),
        item("Export log…", ExportLog, &["save", "file", "jsonl", "wire"]),
        item(
            "Export history…",
            ExportHistory,
            &["save", "file", "jsonl", "calls"],
        ),
    ];
    if state.selected_server.is_some() {
        items.push(item(
            "Compare with snapshot file…",
            CompareSnapshotFile,
            &["diff", "baseline", "file", "snapshot"],
        ));
        items.push(item(
            "Export server config…",
            ExportConfig,
            &["save", "file", "mcpservers"],
        ));
    }
    items
}
