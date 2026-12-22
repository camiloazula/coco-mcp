//! Integration tests against the in-process mock server.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test fails loudly"
)]

mod events;
mod harness;
mod keepalive;
mod requests;
mod server_requests;
mod snapshots;
