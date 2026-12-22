//! The gateway while it runs: how it is started, told of changes and stopped.

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{AsyncApp, Context, WeakEntity};
use mcp_auth::{SecretError, SecretStore};
use mcp_core::ServerSpec;
use mcp_gateway::{Connector, Gateway, RelayServer};
use mcp_store::ServerRecord;

use super::GatewayStatus;
use super::credentials::{TOKEN_KEY, connector, new_token, token_from};
use super::gateway_settings::GatewaySettings;
use super::traffic::{Relayed, Tap};
use crate::bridge::drain_ready;
use crate::failure::Failure;
use crate::state::AppState;

/// Why the gateway does not answer.
#[derive(Debug, thiserror::Error)]
pub(super) enum NotStarted {
    /// The access token could not be read or kept.
    #[error(transparent)]
    Token(#[from] SecretError),
    /// Reading the access token stopped.
    #[error(transparent)]
    Reading(#[from] tokio::task::JoinError),
    /// Another program listens on the port.
    #[error("port {0} is in use: choose another")]
    PortInUse(u16),
    /// The port cannot be listened on.
    #[error("cannot listen on port {port}: {source}")]
    Port {
        /// Which port.
        port: u16,
        /// What the system said.
        source: std::io::Error,
    },
    /// The HTTP client for a server could not be made.
    #[error("{server}: {source}")]
    Client {
        /// The name of the server.
        server: String,
        /// What is wrong with its settings.
        source: reqwest::Error,
    },
    /// The work of starting it stopped, as a panic does.
    #[error("the gateway task failed")]
    Stopped,
}

/// The running gateway, and what it was started with.
#[derive(Default)]
pub struct Running {
    /// The access token, once it was read or made.
    ///
    /// A credential: never printed.
    pub(super) token: Option<String>,
    handle: Option<Arc<Gateway>>,
    /// How each path is opened.
    ///
    /// Kept while its server is unchanged, so that changing another server does
    /// not end the agents connected to this one.
    connectors: HashMap<String, (ServerSpec, Arc<dyn Connector>)>,
    /// What the running gateway was last told, to see when it needs telling.
    applied: Vec<(String, ServerSpec)>,
    /// Counts starts, so the answer of one that was replaced is dropped.
    run: u64,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Running")
            .field("run", &self.run)
            .finish_non_exhaustive()
    }
}

impl Running {
    /// Whether `run` is the start that counts, not one that was replaced.
    pub(super) fn is_run(&self, run: u64) -> bool {
        self.run == run
    }

    /// Returns the servers the gateway answers for, as `settings` plans them.
    ///
    /// A path whose server is as it was keeps the connector it had.
    fn servers_for(
        &mut self,
        settings: &GatewaySettings,
        servers: &[ServerRecord],
        secrets: &Arc<dyn SecretStore>,
    ) -> Result<Vec<RelayServer>, NotStarted> {
        let mut out = Vec::new();
        let mut kept = HashMap::new();
        for (record, (_, included)) in servers.iter().zip(settings.plan(servers)) {
            if !included.on {
                continue;
            }
            let connector = match self.connectors.remove(&included.namespace) {
                Some((spec, connector)) if spec == record.spec => connector,
                _ => connector(record, secrets)?,
            };
            kept.insert(
                included.namespace.clone(),
                (record.spec.clone(), connector.clone()),
            );
            out.push(RelayServer {
                namespace: included.namespace,
                connector,
            });
        }
        self.connectors = kept;
        self.applied = plan_of(settings, servers);
        Ok(out)
    }
}

/// Returns what the gateway answers for, to compare with what it was told.
fn plan_of(settings: &GatewaySettings, servers: &[ServerRecord]) -> Vec<(String, ServerSpec)> {
    servers
        .iter()
        .zip(settings.plan(servers))
        .filter(|(_, (_, included))| included.on)
        .map(|(record, (_, included))| (included.namespace, record.spec.clone()))
        .collect()
}

/// Listens on `port` with the token in `secrets`, once `old` let go of it.
async fn open_gateway(
    port: u16,
    secrets: Arc<dyn SecretStore>,
    servers: Vec<RelayServer>,
    old: Option<Arc<Gateway>>,
    tap: Tap,
) -> Result<(Gateway, String), NotStarted> {
    if let Some(old) = old {
        old.stop().await;
    }
    let token = tokio::task::spawn_blocking(move || token_from(&secrets)).await??;
    let gateway = Gateway::start(port, token.clone(), servers, Arc::new(tap))
        .await
        .map_err(|source| match source.kind() {
            std::io::ErrorKind::AddrInUse => NotStarted::PortInUse(port),
            _ => NotStarted::Port { port, source },
        })?;
    Ok((gateway, token))
}

/// Files what the gateway of start `run` reports, until it or the app ends.
async fn follow(
    run: u64,
    mut events: mpsc::UnboundedReceiver<Relayed>,
    this: WeakEntity<AppState>,
    cx: &mut AsyncApp,
) {
    while let Some(first) = events.next().await {
        let batch = drain_ready(first, &mut events);
        let applied = this.update(cx, |state, cx| {
            state.relayed(run, batch, cx);
        });
        if applied.is_err() {
            break;
        }
    }
}

impl AppState {
    /// Replaces the access token.
    ///
    /// Agents using the old one are turned away.
    pub fn gateway_regenerate_token(&mut self, cx: &mut Context<Self>) {
        let secrets = self.secrets.clone();
        let token = new_token();
        let kept = token.clone();
        self.in_background(
            move || Ok(secrets.set(TOKEN_KEY, &kept)?),
            move |state, saved, cx| {
                let saved = saved.unwrap_or_else(|| Err(Failure::Task("keyring")));
                if state
                    .note_write("the gateway's access token was not saved", saved)
                    .is_some()
                {
                    state.gateway.running.token = Some(token);
                    if state.gateway.settings.on {
                        state.gateway_start(cx);
                    }
                    state.changed(cx);
                }
            },
            cx,
        );
    }

    /// Tells a running gateway when the servers it answers for changed.
    ///
    /// One was edited, removed or added, or its path or inclusion was chosen.
    pub fn gateway_sync(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.gateway.status, GatewayStatus::Running(_)) {
            return;
        }
        let records = self.server_records();
        if plan_of(&self.gateway.settings, &records) != self.gateway.running.applied {
            self.gateway_refresh(cx);
            self.changed(cx);
        }
    }

    /// Changes the servers a running gateway answers for.
    pub(super) fn gateway_refresh(&mut self, cx: &mut Context<Self>) {
        let handle = self.gateway.running.handle.clone();
        let (Some(handle), Some(bridge)) = (handle, self.bridge.clone()) else {
            return;
        };
        match self.gateway_servers() {
            Ok(servers) => {
                let task = bridge.run(async move { handle.set_servers(servers).await });
                cx.spawn(async move |_, _| {
                    task.await;
                })
                .detach();
            }
            // What the settings ask for cannot be built: the gateway does not
            // go on answering for what they no longer say.
            Err(error) => {
                self.gateway_stop(cx);
                self.gateway.status = GatewayStatus::Failed(error.to_string());
            }
        }
    }

    /// Returns how to open each server the gateway answers for now.
    fn gateway_servers(&mut self) -> Result<Vec<RelayServer>, NotStarted> {
        let records = self.server_records();
        let gateway = &mut self.gateway;
        gateway
            .running
            .servers_for(&gateway.settings, &records, &self.secrets)
    }

    /// Lets go of the running gateway without stopping it yet.
    ///
    /// The model reads as off from here, and the handle is returned to be
    /// stopped.
    fn gateway_detach(&mut self) -> Option<Arc<Gateway>> {
        self.gateway.running.run += 1;
        self.gateway.status = GatewayStatus::Off;
        self.gateway.traffic.clear();
        self.gateway.running.handle.take()
    }

    /// Stops `handle` in the background.
    fn gateway_halt(&self, handle: Arc<Gateway>, cx: &mut Context<Self>) {
        if let Some(bridge) = self.bridge.clone() {
            let task = bridge.run(async move { handle.stop().await });
            cx.spawn(async move |_, _| {
                task.await;
            })
            .detach();
        }
    }

    /// Stops the gateway; every agent is disconnected.
    pub fn gateway_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.gateway_detach() {
            self.gateway_halt(handle, cx);
        }
    }

    /// Starts the gateway on the chosen port, replacing one that is running.
    pub fn gateway_start(&mut self, cx: &mut Context<Self>) {
        // The one that is running is stopped before the next binds its port:
        // it holds the port until its agents are let go.
        let old = self.gateway_detach();
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        // A new gateway opens everything afresh, a login made since included.
        self.gateway.running.connectors.clear();
        let servers = match self.gateway_servers() {
            Ok(servers) => servers,
            Err(error) => {
                self.gateway.status = GatewayStatus::Failed(error.to_string());
                if let Some(old) = old {
                    self.gateway_halt(old, cx);
                }
                return;
            }
        };
        self.gateway.status = GatewayStatus::Starting;
        let run = self.gateway.running.run;
        let (port, secrets) = (self.gateway.settings.port, self.secrets.clone());
        let (sender, events) = mpsc::unbounded();
        let task = bridge.run(open_gateway(port, secrets, servers, old, Tap(sender)));
        cx.spawn(async move |this, cx| {
            let started = task.await.unwrap_or_else(|| Err(NotStarted::Stopped));
            let live = this.update(cx, |state, cx| state.gateway_started(run, started, cx));
            if live.unwrap_or(false) {
                follow(run, events, this, cx).await;
            }
        })
        .detach();
    }

    /// Takes the answer of start `run`.
    ///
    /// Returns whether that one now runs.
    fn gateway_started(
        &mut self,
        run: u64,
        started: Result<(Gateway, String), NotStarted>,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.gateway.running.is_run(run);
        match started {
            Ok((gateway, _)) if !current => {
                // Replaced or stopped while it was starting.
                self.gateway_halt(Arc::new(gateway), cx);
                false
            }
            Ok((gateway, token)) => {
                self.gateway.status = GatewayStatus::Running(gateway.addr());
                self.gateway.running.token = Some(token);
                self.gateway.running.handle = Some(Arc::new(gateway));
                self.changed(cx);
                true
            }
            Err(error) => {
                if current {
                    self.gateway.status = GatewayStatus::Failed(error.to_string());
                    self.changed(cx);
                }
                false
            }
        }
    }
}
