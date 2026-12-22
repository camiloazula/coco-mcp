//! What is remembered about the gateway, and the person's changes to it.

use std::collections::BTreeMap;

use gpui_kit::Context;
use mcp_gateway::valid_namespace;
use mcp_store::{ServerRecord, Store};
use serde::{Deserialize, Serialize};

use super::namespace::{default_namespace, unique_namespace};
use crate::failure::Failure;
use crate::state::AppState;

/// The port the gateway listens on until another is chosen.
pub const DEFAULT_PORT: u16 = 7341;
/// The lowest port that can be chosen: below it a program needs privileges.
pub const MIN_PORT: u16 = 1024;

const ON_SETTING: &str = "gateway.on";
pub(super) const PORT_SETTING: &str = "gateway.port";
const SERVERS_SETTING: &str = "gateway.servers";

/// Why a choice for the gateway was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotChanged {
    /// The text typed for the port is not one.
    #[error("a port is a number from {MIN_PORT} to 65535")]
    NotAPort,
    /// The port is one that needs privileges.
    #[error("choose a port from {MIN_PORT} up")]
    ReservedPort,
    /// The server was deleted.
    #[error("no such server")]
    NoServer,
    /// The path has characters a path cannot have, or too many.
    #[error("use letters, digits, - and _ (up to 64)")]
    InvalidPath,
    /// Another server answers on the path.
    #[error("another server has this path")]
    PathTaken,
}

/// A server's part in the gateway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Included {
    /// Whether the gateway answers for it.
    pub on: bool,
    /// The path it answers on.
    pub namespace: String,
}

/// What is remembered about the gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewaySettings {
    /// Whether it runs while the app is open.
    pub on: bool,
    /// The port it listens on.
    pub port: u16,
    /// Choices made for a server, by its id.
    ///
    /// A server with none is included under a namespace made from its name.
    pub servers: BTreeMap<String, Included>,
}

impl Default for GatewaySettings {
    fn default() -> Self {
        Self {
            on: false,
            port: DEFAULT_PORT,
            servers: BTreeMap::new(),
        }
    }
}

impl GatewaySettings {
    /// Reads the settings, taking the default for what is missing or unreadable.
    pub fn load(store: &Store) -> mcp_store::Result<Self> {
        Ok(Self {
            on: store.get_setting(ON_SETTING)?.unwrap_or(false),
            port: store
                .get_setting(PORT_SETTING)?
                .filter(|port| *port >= MIN_PORT)
                .unwrap_or(DEFAULT_PORT),
            servers: store.get_setting(SERVERS_SETTING)?.unwrap_or_default(),
        })
    }

    /// Writes the settings.
    pub(super) fn save(&self, store: &Store) -> mcp_store::Result<()> {
        store.set_setting(ON_SETTING, &self.on)?;
        store.set_setting(PORT_SETTING, &self.port)?;
        store.set_setting(SERVERS_SETTING, &self.servers)
    }

    /// Returns each server's part, in the order the servers are listed.
    ///
    /// It is what was chosen for the server, or inclusion under a namespace
    /// made from its name. A namespace that is not valid, or that an earlier
    /// server holds, is replaced by a free one. Two servers therefore never
    /// share a path.
    pub fn plan(&self, servers: &[ServerRecord]) -> Vec<(String, Included)> {
        let mut taken: Vec<String> = Vec::new();
        let mut plan = Vec::new();
        for server in servers {
            let chosen = self.servers.get(&server.id);
            let wanted = chosen
                .map(|included| included.namespace.clone())
                .filter(|n| valid_namespace(n))
                .unwrap_or_else(|| default_namespace(&server.name));
            let namespace = unique_namespace(&wanted, |n| taken.iter().any(|other| other == n));
            taken.push(namespace.clone());
            plan.push((
                server.id.clone(),
                Included {
                    on: chosen.is_none_or(|included| included.on),
                    namespace,
                },
            ));
        }
        plan
    }
}

impl AppState {
    /// Reads the gateway's settings; called with the other settings at start.
    pub(crate) fn load_gateway(&mut self, store: &Store) {
        let settings = GatewaySettings::load(store);
        if let Some(settings) = self.note_write("gateway settings could not be read", settings) {
            self.gateway.settings = settings;
        }
    }

    /// Whether the gateway should be started when the app opens.
    pub fn gateway_wanted(&self) -> bool {
        self.gateway.settings.on
    }

    /// Remembers the settings.
    fn save_gateway(&mut self, cx: &mut Context<Self>) {
        let Ok(Some(store)) = self.writable_store() else {
            return;
        };
        let settings = self.gateway.settings.clone();
        self.in_background(
            move || Ok(settings.save(&store)?),
            |state, saved, _| {
                let saved = saved.unwrap_or_else(|| Err(Failure::Task("gateway settings")));
                state.note_write("gateway settings were not saved", saved);
            },
            cx,
        );
    }

    /// Turns the gateway on or off.
    pub fn gateway_set_on(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.gateway.settings.on == on {
            return;
        }
        self.gateway.settings.on = on;
        self.save_gateway(cx);
        if on {
            self.gateway_start(cx);
        } else {
            self.gateway_stop(cx);
        }
        self.changed(cx);
    }

    /// Listens on `port` from now on.
    ///
    /// A port below [`MIN_PORT`] is refused.
    pub fn gateway_set_port(
        &mut self,
        port: u16,
        cx: &mut Context<Self>,
    ) -> Result<(), NotChanged> {
        if port < MIN_PORT {
            return Err(NotChanged::ReservedPort);
        }
        if self.gateway.settings.port == port {
            return Ok(());
        }
        self.gateway.settings.port = port;
        self.save_gateway(cx);
        if self.gateway.settings.on {
            self.gateway_start(cx);
        }
        self.changed(cx);
        Ok(())
    }

    /// Includes server `id` or not, and/or name its path.
    ///
    /// A namespace that is not valid or that another server holds is refused.
    pub fn gateway_set_server(
        &mut self,
        id: &str,
        on: Option<bool>,
        namespace: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), NotChanged> {
        let records: Vec<ServerRecord> = self
            .servers
            .iter()
            .map(|server| server.record.clone())
            .collect();
        let plan = self.gateway.settings.plan(&records);
        let Some((_, current)) = plan.iter().find(|(server_id, _)| server_id == id) else {
            return Err(NotChanged::NoServer);
        };
        let mut next = current.clone();
        if let Some(on) = on {
            next.on = on;
        }
        if let Some(namespace) = namespace {
            if !valid_namespace(namespace) {
                return Err(NotChanged::InvalidPath);
            }
            if plan
                .iter()
                .any(|(server_id, included)| server_id != id && included.namespace == namespace)
            {
                return Err(NotChanged::PathTaken);
            }
            namespace.clone_into(&mut next.namespace);
        }
        if *current == next {
            return Ok(());
        }
        self.gateway.settings.servers.insert(id.to_owned(), next);
        self.save_gateway(cx);
        self.gateway_refresh(cx);
        self.changed(cx);
        Ok(())
    }
}
