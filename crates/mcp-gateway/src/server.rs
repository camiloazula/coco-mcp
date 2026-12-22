//! A running gateway: the servers it answers for, and the agents connected.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::observe::Observer;
use crate::upstream::Connector;

mod access;
mod connections;
mod open;
mod requests;
mod responses;

use access::Access;
use connections::Connections;

/// Agent connections one server takes at once, by default.
const MAX_CONNECTIONS: usize = 16;
/// How long a connection nobody uses is kept, by default.
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How often connections are checked for that, by default.
const SWEEP: Duration = Duration::from_secs(30);
/// How long stopping may wait for the streams to end.
const STOP_AFTER: Duration = Duration::from_secs(3);

/// A server the gateway answers for.
#[derive(Clone)]
pub struct RelayServer {
    /// The path it answers on: `/<namespace>`.
    ///
    /// See [`valid_namespace`].
    pub namespace: String,
    /// How to open it for an agent.
    pub connector: Arc<dyn Connector>,
}

impl std::fmt::Debug for RelayServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayServer")
            .field("namespace", &self.namespace)
            .finish_non_exhaustive()
    }
}

impl RelayServer {
    /// Whether `other` has the same namespace and is opened the same way.
    fn is_same(&self, other: &Self) -> bool {
        self.namespace == other.namespace
            && std::ptr::addr_eq(Arc::as_ptr(&self.connector), Arc::as_ptr(&other.connector))
    }
}

/// Whether `name` can be a namespace.
///
/// It has letters, digits, `_` and `-`, and is up to 64 long.
pub fn valid_namespace(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// How much the gateway lets an agent have.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Agent connections one server takes at once.
    pub connections: usize,
    /// How long a connection nobody uses is kept.
    pub idle: Duration,
    /// How often connections are checked for that.
    pub sweep: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: MAX_CONNECTIONS,
            idle: IDLE_LIMIT,
            sweep: SWEEP,
        }
    }
}

/// What every request to the gateway is answered with.
struct Shared {
    access: Access,
    limits: Limits,
    /// Set once stopping begins: nothing new is accepted.
    stopping: AtomicBool,
    /// The servers, in the order they were given.
    ///
    /// The order settles which of two that serve the same URI the root asks.
    servers: RwLock<Vec<RelayServer>>,
    connections: Connections,
    observer: Arc<dyn Observer>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("port", &self.access.port)
            .finish_non_exhaustive()
    }
}

impl Shared {
    /// Whether the gateway takes nothing new any more.
    fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// Returns the servers now, in their order.
    fn servers(&self) -> Vec<RelayServer> {
        self.servers
            .read()
            .map(|servers| servers.clone())
            .unwrap_or_default()
    }

    /// Returns the server called `namespace`, if there is one now.
    fn server(&self, namespace: &str) -> Option<RelayServer> {
        find(&self.servers.read().ok()?, namespace).cloned()
    }
}

/// A running gateway.
#[derive(Debug)]
pub struct Gateway {
    addr: SocketAddr,
    shared: Arc<Shared>,
    cancel: CancellationToken,
    serving: Mutex<Option<JoinHandle<()>>>,
}

impl Gateway {
    /// Starts to listen on `127.0.0.1:port`, answering for `servers`.
    ///
    /// Port 0 is any free port. Only agents that present `token` are let in.
    pub async fn start(
        port: u16,
        token: String,
        servers: Vec<RelayServer>,
        observer: Arc<dyn Observer>,
    ) -> std::io::Result<Self> {
        Self::start_with(port, token, servers, observer, Limits::default()).await
    }

    /// Starts as [`Self::start`] does, with other limits.
    pub async fn start_with(
        port: u16,
        token: String,
        servers: Vec<RelayServer>,
        observer: Arc<dyn Observer>,
        limits: Limits,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            access: Access {
                token,
                port: addr.port(),
            },
            limits,
            stopping: AtomicBool::new(false),
            servers: RwLock::new(ordered(servers)),
            connections: Connections::new(limits.connections),
            observer,
        });
        let cancel = CancellationToken::new();
        let serving = tokio::spawn(serve(listener, shared.clone(), cancel.clone()));
        Ok(Self {
            addr,
            shared,
            cancel,
            serving: Mutex::new(Some(serving)),
        })
    }

    /// Returns the address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Changes the servers it answers for.
    ///
    /// Agent connections to a server that is gone, or opened differently
    /// now, end.
    pub async fn set_servers(&self, servers: Vec<RelayServer>) {
        let next = ordered(servers);
        let stale = {
            let Ok(mut current) = self.shared.servers.write() else {
                return;
            };
            // The root is every server at once: it ends when any changes.
            let is_root_same = all_same(&current, &next);
            let is_same =
                |namespace: &str| match (find(&current, namespace), find(&next, namespace)) {
                    _ if namespace.is_empty() => is_root_same,
                    (Some(before), Some(now)) => before.is_same(now),
                    _ => false,
                };
            let stale = self
                .shared
                .connections
                .matching(|session| !is_same(session.namespace()));
            *current = next;
            stale
        };
        for session in stale {
            session.close("the server was changed or removed").await;
        }
    }

    /// Returns how many agents are connected now.
    pub fn connections(&self) -> usize {
        self.shared.connections.open().len()
    }

    /// Ends every agent connection and the servers behind them.
    ///
    /// Stopping a gateway that has stopped does nothing.
    pub async fn stop(&self) {
        // Nothing new from here on, then every connection there is, ended
        // together so that one server slow to close does not hold the rest.
        self.shared.stopping.store(true, Ordering::SeqCst);
        for _ in 0..2 {
            let open = self.shared.connections.open();
            let closing = open
                .iter()
                .map(|session| session.close("the gateway stopped"));
            futures::future::join_all(closing).await;
        }
        self.cancel.cancel();
        let serving = self
            .serving
            .lock()
            .ok()
            .and_then(|mut serving| serving.take());
        if let Some(serving) = serving {
            let _ = tokio::time::timeout(STOP_AFTER, serving).await;
        }
    }
}

/// Answers agents on `listener` until `stop`.
async fn serve(listener: TcpListener, shared: Arc<Shared>, stop: CancellationToken) {
    let app = Router::new()
        .fallback(requests::answer)
        .with_state(shared.clone());
    let serving = axum::serve(listener, app).with_graceful_shutdown(stop.clone().cancelled_owned());
    tokio::select! {
        result = serving.into_future() => {
            if let Err(error) = result {
                tracing::warn!("the gateway stopped serving: {error}");
            }
        }
        () = sweep(&shared, stop) => {}
    }
}

/// Closes what nobody uses, and forgets what ended, until `stop`.
async fn sweep(shared: &Shared, stop: CancellationToken) {
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(shared.limits.sweep) => {}
        }
        shared.connections.sweep(shared.limits.idle).await;
    }
}

/// Returns the servers in the order given, each valid namespace once.
fn ordered(servers: Vec<RelayServer>) -> Vec<RelayServer> {
    let mut ordered: Vec<RelayServer> = Vec::new();
    for server in servers {
        if valid_namespace(&server.namespace) && find(&ordered, &server.namespace).is_none() {
            ordered.push(server);
        }
    }
    ordered
}

/// Returns the server called `namespace`.
fn find<'a>(servers: &'a [RelayServer], namespace: &str) -> Option<&'a RelayServer> {
    servers.iter().find(|server| server.namespace == namespace)
}

/// Whether two lists hold the same servers in the same order.
fn all_same(before: &[RelayServer], now: &[RelayServer]) -> bool {
    before.len() == now.len()
        && before
            .iter()
            .zip(now)
            .all(|(before, now)| before.is_same(now))
}
