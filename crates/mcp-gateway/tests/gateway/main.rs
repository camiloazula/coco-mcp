//! The gateway against a scripted server (what is routed where, who is let
//! in) and against the mock server over both of its transports (that what
//! the agent gets is what a real server said).

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails loudly"
)]

mod fake_server;
mod harness;
mod lifetime;
mod observer;
mod real_servers;
mod refusals;
mod rich_server;
mod root;
mod root_trouble;
mod routing;
mod who_may;
