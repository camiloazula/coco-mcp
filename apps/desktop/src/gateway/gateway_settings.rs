//! What is remembered about the gateway, and the person's changes to it.

use std::collections::BTreeMap;

use gpui_kit::Context;
use mcp_gateway::valid_namespace;
use mcp_store::{ServerRecord, Store};
use serde::{Deserialize, Serialize};

use super::namespace::{default_namespace, unique_namespace};
use crate::state::AppState;

/// The port the gateway listens on until another is chosen.
pub const DEFAULT_PORT: u16 = 7341;
/// The lowest port that can be chosen: below it a program needs privileges.
pub const MIN_PORT: u16 = 1024;

const ON_SETTING: &str = "gateway.on";
pub(super) const PORT_SETTING: &str = "gateway.port";
const SERVERS_SETTING: &str = "gateway.servers";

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
    /// Choices made for a server, by its id. A server with none is included
    /// under a namespace made from its name.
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
    /// Read the settings, taking the default for what is missing or unreadable.
    pub fn load(store: &Store) -> Result<Self, String> {
        let read = |error: mcp_store::Error| error.to_string();
        Ok(Self {
            on: store
                .get_setting(ON_SETTING)
                .map_err(read)?
                .unwrap_or(false),
            port: store
                .get_setting(PORT_SETTING)
                .map_err(read)?
                .filter(|port| *port >= MIN_PORT)
                .unwrap_or(DEFAULT_PORT),
            servers: store
                .get_setting(SERVERS_SETTING)
                .map_err(read)?
                .unwrap_or_default(),
        })
    }

    /// Write the settings.
    pub(super) fn save(&self, store: &Store) -> Result<(), String> {
        let wrote = |error: mcp_store::Error| error.to_string();
        store.set_setting(ON_SETTING, &self.on).map_err(wrote)?;
        store.set_setting(PORT_SETTING, &self.port).map_err(wrote)?;
        store
            .set_setting(SERVERS_SETTING, &self.servers)
            .map_err(wrote)
    }

    /// Each server's part, in the order the servers are listed: what was
    /// chosen for it, or inclusion under a namespace made from its name. A
    /// namespace that is not valid, or that an earlier server holds, is
    /// replaced by a free one, so two servers never share a path.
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
    /// Read the gateway's settings; called with the other settings at start.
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

    /// Remember the settings.
    fn save_gateway(&mut self, cx: &mut Context<Self>) {
        let Ok(Some(store)) = self.writable_store() else {
            return;
        };
        let settings = self.gateway.settings.clone();
        self.in_background(
            move || settings.save(&store),
            |state, saved, _| {
                let saved = saved.unwrap_or_else(|| Err("gateway settings task failed".into()));
                state.note_write("gateway settings were not saved", saved);
            },
            cx,
        );
    }

    /// Turn the gateway on or off.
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

    /// Listen on `port` from now on. A port below [`MIN_PORT`] is refused.
    pub fn gateway_set_port(&mut self, port: u16, cx: &mut Context<Self>) -> Result<(), String> {
        if port < MIN_PORT {
            return Err(format!("choose a port from {MIN_PORT} up"));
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

    /// Include server `id` or not, and/or name its path. A namespace that is
    /// not valid or that another server holds is refused.
    pub fn gateway_set_server(
        &mut self,
        id: &str,
        on: Option<bool>,
        namespace: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let records: Vec<ServerRecord> = self
            .servers
            .iter()
            .map(|server| server.record.clone())
            .collect();
        let plan = self.gateway.settings.plan(&records);
        let Some((_, current)) = plan.iter().find(|(server_id, _)| server_id == id) else {
            return Err("no such server".into());
        };
        let mut next = current.clone();
        if let Some(on) = on {
            next.on = on;
        }
        if let Some(namespace) = namespace {
            if !valid_namespace(namespace) {
                return Err("use letters, digits, - and _ (up to 64)".into());
            }
            if plan
                .iter()
                .any(|(server_id, included)| server_id != id && included.namespace == namespace)
            {
                return Err("another server has this path".into());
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
