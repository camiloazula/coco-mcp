//! End-to-end tests of the command-line mode.
//!
//! The real `coco-mcp` binary runs, `--cli` first, against the standalone mock
//! server binary. That one is a dev-dependency, not something the CLI itself
//! knows about.

#![expect(clippy::expect_used, clippy::panic, reason = "a test fails loudly")]

mod config;
mod diff;
mod docs;
mod harness;
mod requests;
mod saved_servers;
mod snapshot;
mod source;
mod usage;
