//! Hermetic MCP server for the integration tests and the headless flows.
//!
//! It runs over stdio or streamable HTTP. Nothing shipped links it.
//!
//! It exposes:
//!
//! - tools, prompts, completions and progress;
//! - resources: text, JSON, Markdown, PNG, a subscribable counter, a URI
//!   template, and resources added while it runs;
//! - logging at a level the client sets;
//! - server-initiated requests: elicitation, sampling, roots.
//!
//! It speaks both protocol eras. A 2026-07-28 client is asked for elicitation,
//! sampling and roots inside a round trip. It hears changes on its
//! `subscriptions/listen` stream, and sets the log level in each request.
//!
//! Two [`Schema`]s are served, `v1` and the later `v2`. They are two releases
//! of the same fictional server, so `mcp-diff` can be tested against real
//! server output:
//!
//! | change in `v2` relative to `v1`          | expected classification |
//! |------------------------------------------|-------------------------|
//! | `add` gains a required `precision` field | breaking                |
//! | `echo` is removed                        | breaking                |
//! | `multiply` is added                      | compatible              |
//! | `sleep` description changes              | cosmetic                |
//!
//! [`Faults`] make the server misbehave the way half-implemented or stuck
//! servers do. A client can then prove it keeps a session whose tools still
//! work, and notices one that stopped answering.
//!
//! UI-free.

#![forbid(unsafe_code)]
#![expect(
    deprecated,
    reason = "the client is tested with the sampling and roots SEP-2577 deprecated"
)]

mod args;
mod big;
mod declared;
mod elicit;
mod faults;
mod handler;
pub mod http;
pub mod legacy;
mod schema;
mod server;

pub use args::{
    AddArgs, AddArgsV2, AddResourceArgs, Address, ArithmeticResult, ComplexArgs, DEFAULT_PROSE_KB,
    EchoArgs, ElicitArgs, ExitArgs, FailArgs, GreetArgs, KindsArgs, LogArgs, LongArgs,
    MAX_LOG_BURST, MAX_PROGRESS_STEPS, MAX_PROSE_KB, MAX_ROWS, MultiplyArgs, ProgressArgs,
    ProseArgs, RowsArgs, SampleArgs, Shape, SleepArgs, StderrArgs, StringOrNumber, SummarizeArgs,
    User, UserRole,
};
pub use big::{BIG_KINDS, BIG_PREFIX};
pub use elicit::ElicitAnswer;
pub use faults::Faults;
pub use schema::Schema;
pub use server::MockServer;

/// Server name reported in `initialize`.
pub const SERVER_NAME: &str = "mcp-mockserver";

/// URI of the subscribable counter resource.
pub const COUNTER_URI: &str = "mock://counter";

/// URI prefix of the resources `add_resource` adds.
pub const EXTRA_PREFIX: &str = "mock://extra/";

/// Resources per `resources/list` page with the `paged-resources` fault.
pub const PAGE_SIZE: usize = 2;
