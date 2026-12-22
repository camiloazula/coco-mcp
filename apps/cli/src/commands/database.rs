//! The commands on the database of `--db`: its calls and its servers.

use std::path::Path;

use mcp_store::Store;
use serde_json::json;

use crate::context::Ctx;
use crate::{import, saved, style};

/// Returns the store of `--db`, which `command` cannot do without.
fn store_for<'a>(ctx: &'a Ctx, command: &str) -> Result<&'a Store, String> {
    let store = ctx.store.as_ref();
    store.ok_or_else(|| format!("{command} needs --db <path>"))
}

/// Prints the recorded calls, of one server when `server` names it.
pub(super) fn history(ctx: &Ctx, server: Option<&str>, limit: usize) -> Result<(), String> {
    let store = store_for(ctx, "history")?;
    let server_id = match server {
        Some(name) => Some(saved::find(store, name)?.id),
        None => None,
    };
    let calls = store
        .list_calls(server_id.as_deref(), limit)
        .map_err(|error| error.to_string())?;
    ctx.print(&serde_json::to_value(calls).map_err(|error| error.to_string())?)
}

/// Adds the servers of a client's configuration file.
pub(super) fn import_config(ctx: &Ctx, path: &Path) -> Result<(), String> {
    let store = store_for(ctx, "import-config")?;
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let config = mcp_exchange::read_client_config(&text)?;
    let added = import::import(store, &mcp_auth::KeyringStore::default(), config)?;
    ctx.print(&json!({ "imported": added }))
}

/// Prints the saved servers as a client's configuration.
pub(super) fn export_config(ctx: &Ctx, server: Option<&str>) -> Result<(), String> {
    let store = store_for(ctx, "export-config")?;
    let servers = match server {
        Some(name) => vec![saved::find(store, name)?],
        None => store.list_servers().map_err(|error| error.to_string())?,
    };
    let config = mcp_exchange::client_config(&servers);
    for note in config.notes {
        style::warn(note);
    }
    ctx.print(&config.value)
}
