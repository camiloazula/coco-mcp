//! SQLite persistence: servers, snapshots, call history, settings.
//!
//! Secrets never enter this database. A [`mcp_core::ServerSpec`] only carries keyring
//! references ([`mcp_core::AuthRef`]); `Authorization` headers are refused at
//! insert time so a bearer token cannot be smuggled in as a plain header.
//!
//! The API is synchronous (rusqlite is), cheap to clone, and safe to call
//! from `tokio::task::spawn_blocking`. UI-free: must never depend on `gpui`
//! or `gpui-kit`.

#![forbid(unsafe_code)]

mod error;
mod migrations;
mod records;
mod store;

pub use error::{Error, Result};
pub use records::{
    CallKind, CallRecord, CallStatus, NewCall, ServerRecord, SnapshotRecord, SnapshotSummary,
};
pub use store::{NewServer, Store};
