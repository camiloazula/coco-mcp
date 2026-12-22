//! Saved servers as the `mcpServers` block other MCP clients read.

use std::collections::BTreeMap;

use mcp_core::{AuthRef, ServerSpec};
use mcp_store::ServerRecord;
use serde_json::{Map, Value, json};

/// A client configuration and what could not be written into it.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientConfig {
    /// The `mcpServers` object.
    pub value: Value,
    /// Credentials that were left out, one line each.
    ///
    /// The person pasting the config acts on them.
    pub notes: Vec<String>,
}

impl ClientConfig {
    /// Returns the configuration as indented JSON.
    pub fn text(&self) -> String {
        crate::pretty(&self.value)
    }
}

/// Turns saved servers into the `mcpServers` block MCP clients read.
///
/// A bearer token becomes `Bearer <token>` and never leaves the keyring: this
/// output is meant to be committed to a repository or pasted into a chat.
pub fn client_config(servers: &[ServerRecord]) -> ClientConfig {
    let mut notes = Vec::new();
    let mut map = Map::new();
    for server in servers {
        let entry = match &server.spec {
            ServerSpec::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                let mut entry = json!({ "command": command, "args": args });
                if let Some(obj) = entry.as_object_mut() {
                    if !env.is_empty() {
                        obj.insert("env".into(), json!(env));
                    }
                    if let Some(cwd) = cwd {
                        obj.insert("cwd".into(), json!(cwd));
                    }
                }
                entry
            }
            ServerSpec::Http { url, headers, auth } => {
                let mut headers = headers.clone();
                match auth {
                    AuthRef::None => {}
                    AuthRef::Bearer { .. } => {
                        headers.insert("Authorization".into(), "Bearer <token>".into());
                        notes.push(format!(
                            "`{}` uses a bearer token; it stays in the keyring, replace `<token>` yourself",
                            server.name
                        ));
                    }
                    AuthRef::OAuth { .. } => notes.push(format!(
                        "`{}` uses OAuth; the client will run its own authorization",
                        server.name
                    )),
                }
                let mut entry = json!({ "url": url });
                if !headers.is_empty()
                    && let Some(obj) = entry.as_object_mut()
                {
                    obj.insert("headers".into(), json!(headers));
                }
                entry
            }
        };
        map.insert(server.name.clone(), entry);
    }
    ClientConfig {
        value: json!({ "mcpServers": Value::Object(map) }),
        notes,
    }
}

/// The placeholder an exported gateway entry carries for the access token.
pub const GATEWAY_TOKEN_PLACEHOLDER: &str = "<gateway token>";

/// Returns the `mcpServers` block that points an agent at the gateway.
///
/// It has one entry per path, named by its namespace, each with the
/// `Authorization` header the gateway wants. The access token is a credential
/// and, like a server's bearer token, is never written. The entry carries a
/// placeholder, and a note says where the real one is copied from.
pub fn gateway_config(entries: &[(String, String)]) -> ClientConfig {
    let mut map = Map::new();
    for (namespace, url) in entries {
        map.insert(
            namespace.clone(),
            json!({
                "url": url,
                "headers": { "Authorization": format!("Bearer {GATEWAY_TOKEN_PLACEHOLDER}") },
            }),
        );
    }
    let notes = if entries.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "the gateway's access token stays in the keyring; replace `{GATEWAY_TOKEN_PLACEHOLDER}` with the one Settings copies"
        )]
    };
    ClientConfig {
        value: json!({ "mcpServers": Value::Object(map) }),
        notes,
    }
}

/// A server read out of a client configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedServer {
    /// Name the configuration gave it.
    pub name: String,
    /// How to connect.
    pub spec: ServerSpec,
    /// A bearer token the file carried, to be put in the keyring.
    ///
    /// `None` when the file had a placeholder instead, which is what this
    /// crate's own export writes.
    pub token: Option<String>,
}

/// What reading a client configuration produced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedConfig {
    /// Servers in file order.
    pub servers: Vec<ImportedServer>,
    /// Entries that could not be read: the name, and why.
    ///
    /// Kept apart from `notes` so a caller can count them without reading
    /// English.
    pub skipped: Vec<(String, EntryError)>,
    /// Advisory lines about servers that were read.
    pub notes: Vec<String>,
}

/// Why a file names no servers to import.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The text is not JSON.
    #[error("not JSON: {0}")]
    NotJson(#[from] serde_json::Error),
    /// The JSON is not an object, and holds none under a known key.
    #[error("no `mcpServers` object in this file")]
    NoServersObject,
    /// The object names no server.
    #[error("no servers in this file")]
    NoServers,
}

/// Why one entry of the file was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EntryError {
    /// The entry is not a JSON object.
    #[error("not an object")]
    NotAnObject,
    /// The entry says neither what to run nor where to connect.
    #[error("no `command` and no `url`")]
    NoCommandOrUrl,
}

/// Reads an `mcpServers` block.
///
/// The protocol specifies the wire format, not the config file, so this is a
/// convention rather than a standard. Accepts what clients write in
/// practice: the entries under `mcpServers`, under `servers`, or a bare
/// object. An entry is stdio when it has a `command` and HTTP when it has a
/// `url`; a `type` or `transport` field is only used to break a tie.
///
/// An `Authorization: Bearer` header is lifted out of the headers into
/// [`ImportedServer::token`], because a token belongs in the keyring and
/// `ServerSpec` keeps only non-secret headers. A placeholder value, such as
/// the `<token>` this crate exports, yields a bearer server with no token
/// and a note.
pub fn read_client_config(text: &str) -> Result<ImportedConfig, ConfigError> {
    let value: Value = serde_json::from_str(text)?;
    let entries = value
        .get("mcpServers")
        .or_else(|| value.get("servers"))
        .unwrap_or(&value)
        .as_object()
        .ok_or(ConfigError::NoServersObject)?;
    let mut config = ImportedConfig::default();
    for (name, entry) in entries {
        match read_entry(name, entry) {
            Ok((server, note)) => {
                config.servers.push(server);
                config.notes.extend(note);
            }
            Err(reason) => config.skipped.push((name.clone(), reason)),
        }
    }
    if config.servers.is_empty() && config.skipped.is_empty() {
        return Err(ConfigError::NoServers);
    }
    Ok(config)
}

fn read_entry(name: &str, entry: &Value) -> Result<(ImportedServer, Option<String>), EntryError> {
    let entry = entry.as_object().ok_or(EntryError::NotAnObject)?;
    let text = |key: &str| entry.get(key).and_then(Value::as_str);
    let kind = text("type").or_else(|| text("transport")).unwrap_or("");
    let mut note = None;
    let (spec, token) = if let Some(url) = text("url").or_else(|| text("serverUrl")) {
        let mut headers = map_of(entry.get("headers"));
        let (auth, token) = match headers.remove("Authorization") {
            Some(value) => bearer(name, &value, &mut note),
            None => (AuthRef::None, None),
        };
        if kind == "sse" {
            note.get_or_insert_with(|| {
                format!("`{name}` is configured for SSE; Coco MCP speaks streamable HTTP")
            });
        }
        (
            ServerSpec::Http {
                url: url.to_owned(),
                headers,
                auth,
            },
            token,
        )
    } else if let Some(command) = text("command") {
        let args = entry
            .get("args")
            .and_then(Value::as_array)
            .map(|args| {
                args.iter()
                    .filter_map(|argument| argument.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        (
            ServerSpec::Stdio {
                command: command.to_owned(),
                args,
                env: map_of(entry.get("env")),
                cwd: text("cwd").map(Into::into),
            },
            None,
        )
    } else {
        return Err(EntryError::NoCommandOrUrl);
    };
    Ok((
        ImportedServer {
            name: name.to_owned(),
            spec,
            token,
        },
        note,
    ))
}

/// Splits an `Authorization` header into an auth mode and a real token.
fn bearer(name: &str, header: &str, note: &mut Option<String>) -> (AuthRef, Option<String>) {
    let value = header.trim_start_matches("Bearer").trim();
    let auth = AuthRef::Bearer {
        // The caller replaces this with the id of the server it creates.
        keyring_id: name.to_owned(),
    };
    // `<token>`, `$TOKEN` and `${TOKEN}` all mean "fill this in yourself",
    // and the first is what this crate exports.
    let placeholder = value.is_empty()
        || value.starts_with('<')
        || value.starts_with('$')
        || value.eq_ignore_ascii_case("bearer");
    if placeholder {
        *note = Some(format!(
            "`{name}` needs its bearer token; the file had a placeholder"
        ));
        return (auth, None);
    }
    (auth, Some(value.to_owned()))
}

fn map_of(value: Option<&Value>) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
