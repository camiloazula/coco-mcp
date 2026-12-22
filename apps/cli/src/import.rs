//! `import-config`: the servers a client configuration names, saved
//! together with the tokens the file carried.
//!
//! The keyring has no transactions, so the order is: write the secrets,
//! insert the rows in one transaction, and, if that fails, delete the
//! secrets written for it. Either every server of the file lands with its
//! credential or none does, and nothing is left in the keyring that no row
//! refers to.

use mcp_auth::SecretStore;
use mcp_core::{AuthRef, ProtocolMode, ServerRequestPolicy, ServerSpec};
use mcp_exchange::{ImportedConfig, ImportedServer};
use mcp_store::{NewServer, ServerRecord, Store};

use crate::style;

/// Save the servers of `config` that are not saved yet, all of them or
/// none, and return their names. A name already in the store is skipped
/// with a warning, as are the entries the file could not be read for.
pub(crate) fn import(
    store: &Store,
    secrets: &dyn SecretStore,
    config: ImportedConfig,
) -> Result<Vec<String>, String> {
    for (name, why) in &config.skipped {
        style::warn(format!("`{name}` skipped: {why}"));
    }
    for note in &config.notes {
        style::warn(note);
    }
    let mut fresh = Vec::with_capacity(config.servers.len());
    for server in config.servers {
        let existing = store
            .find_server_by_name(&server.name)
            .map_err(|error| error.to_string())?;
        if existing.is_some() {
            style::warn(format!("`{}` is already saved", server.name));
            continue;
        }
        fresh.push(server);
    }
    let mut written = Vec::new();
    match save(store, secrets, &fresh, &mut written) {
        Ok(records) => {
            for record in &records {
                style::status("Imported", &record.name);
            }
            Ok(records.into_iter().map(|record| record.name).collect())
        }
        Err(error) => {
            // No row was saved, so the entries written for them go too.
            for key in &written {
                if let Err(error) = secrets.delete(key) {
                    style::warn(format!(
                        "keyring entry `{key}` could not be removed: {error}"
                    ));
                }
            }
            Err(error)
        }
    }
}

/// Write each server's token under a fresh keyring entry, noting every
/// entry written in `written`, then save the rows in one transaction.
fn save(
    store: &Store,
    secrets: &dyn SecretStore,
    servers: &[ImportedServer],
    written: &mut Vec<String>,
) -> Result<Vec<ServerRecord>, String> {
    let mut specs = Vec::with_capacity(servers.len());
    for server in servers {
        let mut spec = server.spec.clone();
        if let ServerSpec::Http { auth, .. } = &mut spec
            && let AuthRef::Bearer { keyring_id } | AuthRef::OAuth { keyring_id } = auth
        {
            *keyring_id = mcp_auth::new_keyring_id();
            match &server.token {
                Some(token) => {
                    secrets
                        .set(keyring_id, token)
                        .map_err(|error| format!("keyring: {error}"))?;
                    written.push(keyring_id.clone());
                }
                // A placeholder leaves the entry empty, to be filled in the app.
                None => style::warn(format!("`{}` still needs its bearer token", server.name)),
            }
        }
        specs.push(spec);
    }
    let policy = ServerRequestPolicy::default();
    let batch: Vec<NewServer<'_>> = servers
        .iter()
        .zip(&specs)
        .map(|(server, spec)| NewServer {
            name: &server.name,
            spec,
            policy: &policy,
            protocol: ProtocolMode::Legacy,
        })
        .collect();
    store.add_servers(&batch).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests;
