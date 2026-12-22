//! The gateway as the app runs it.
//!
//! It holds the gateway's settings, the servers it answers for, who is
//! connected, and the traffic it reports. That traffic lands in the log of the
//! server it went to.
//!
//! The relay itself is `mcp-gateway`. The window adds three things to it: the
//! choices that are remembered, the credentials each server is called with, and
//! the model that starts and stops it. The credentials come from the keyring
//! and are never typed here.

mod agent_calls;
mod credentials;
mod gateway_settings;
mod namespace;
mod running;
#[cfg(test)]
mod tests;
mod traffic;

use std::net::SocketAddr;

pub use gateway_settings::{DEFAULT_PORT, GatewaySettings, Included, MIN_PORT, NotChanged};
pub use namespace::{default_namespace, unique_namespace};
pub use running::Running;
pub use traffic::{Agent, AgentTraffic};

/// Whether the gateway is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayStatus {
    /// Not running.
    Off,
    /// Starting.
    Starting,
    /// Listening here.
    Running(SocketAddr),
    /// It could not start or keep running, and why.
    Failed(String),
}

/// The gateway in the model.
#[derive(Debug)]
pub struct GatewayState {
    /// What is remembered.
    pub settings: GatewaySettings,
    /// Whether it is up.
    pub status: GatewayStatus,
    /// Who is connected, and what they wait for.
    pub traffic: AgentTraffic,
    /// The gateway that is up, and what it was started with.
    pub running: Running,
}

impl Default for GatewayState {
    fn default() -> Self {
        Self {
            settings: GatewaySettings::default(),
            status: GatewayStatus::Off,
            traffic: AgentTraffic::default(),
            running: Running::default(),
        }
    }
}

impl GatewayState {
    /// Returns the access token, once the gateway has made or read it.
    pub fn token(&self) -> Option<&str> {
        self.running.token.as_deref()
    }

    /// Returns the end of the token, enough to tell one from another.
    pub fn token_hint(&self) -> Option<String> {
        let token = self.token()?;
        let tail: String = token
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        Some(format!("coco_••••{tail}"))
    }

    /// Returns the URL an agent reaches `namespace` at, when the gateway is up.
    pub fn url(&self, namespace: &str) -> Option<String> {
        match &self.status {
            GatewayStatus::Running(addr) => Some(format!("http://{addr}/{namespace}")),
            _ => None,
        }
    }

    /// Returns how many agents are connected: a connection, not each server it reaches.
    pub fn agent_count(&self) -> usize {
        self.traffic.count()
    }

    /// Returns the address of the root, when the gateway is up.
    ///
    /// At the root every included server is one.
    pub fn root_url(&self) -> Option<String> {
        match &self.status {
            GatewayStatus::Running(addr) => Some(format!("http://{addr}/")),
            _ => None,
        }
    }
}
