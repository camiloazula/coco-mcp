//! Opening what is behind a path for an agent that just arrived.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::Value;

use super::responses::{rpc_error, upstream_error};
use super::{RelayServer, Shared, all_same};
use crate::aggregate::Aggregate;
use crate::observe::ConnectionLog;
use crate::relay::{Relay, Session};
use crate::rpc::INTERNAL_ERROR;

/// Opens `server` for a new agent connection.
pub(super) async fn open_server(
    shared: &Shared,
    server: &RelayServer,
) -> Result<Arc<dyn Session>, Box<Response>> {
    let _place = shared.connections.reserve(&server.namespace)?;
    let id = new_session_id();
    let log = ConnectionLog::new(shared.observer.clone(), &server.namespace, &id);
    let opened = server
        .connector
        .open(log.stderr_sink())
        .await
        .map_err(|error| Box::new(upstream_error(error)))?;
    let relay = Relay::start(id, opened, log.clone());
    // The server may have been changed, or the gateway stopped, while it was
    // opening: a connection to what is no longer answered for is not kept.
    let is_current = shared
        .server(&server.namespace)
        .is_some_and(|now| now.is_same(server));
    if !is_current || shared.is_stopping() {
        relay.close("the server changed while it was opening").await;
        return Err(Box::new(rpc_error(
            StatusCode::SERVICE_UNAVAILABLE,
            INTERNAL_ERROR,
            "The server changed while it was opening: try again",
        )));
    }
    shared.connections.add(relay.clone());
    log.opened();
    Ok(relay)
}

/// Opens every server for an agent at the root.
///
/// It returns the result of the agent's `initialize` too.
pub(super) async fn open_root(
    shared: &Shared,
    initialize: &Value,
) -> Result<(Arc<dyn Session>, Value), Box<Response>> {
    let _place = shared.connections.reserve("")?;
    let servers = shared.servers();
    let (root, result) = Aggregate::open(new_session_id(), &servers, initialize, &shared.observer)
        .await
        .map_err(|error| Box::new(upstream_error(error)))?;
    if !all_same(&shared.servers(), &servers) || shared.is_stopping() {
        root.close("the servers changed while the root was opening")
            .await;
        return Err(Box::new(rpc_error(
            StatusCode::SERVICE_UNAVAILABLE,
            INTERNAL_ERROR,
            "The servers changed while the root was opening: try again",
        )));
    }
    shared.connections.add(root.clone());
    Ok((root, result))
}

/// Returns an id no other connection has.
fn new_session_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
