//! The command-line mode of Coco MCP, `coco-mcp --cli …`.
//!
//! It is built on the same core crates as the desktop mode. Everything after
//! `--cli` is the command line, as it is.
//!
//! Exit codes:
//!
//! - 0: ok.
//! - 1: a breaking change (`diff`).
//! - 2: an operational failure. It cannot connect, met a JSON-RPC error, or a
//!   tool returned `isError`. A list `diff` could not compare, because one side
//!   failed to read it, is one too.

#![forbid(unsafe_code)]
#![expect(clippy::print_stdout, reason = "a command line prints")]

mod args;
mod commands;
mod context;
mod failure;
mod import;
mod saved;
mod source;
mod style;
mod update;

use std::ffi::OsString;
use std::process::ExitCode;

use clap::Parser;

use crate::args::Cli;

const EXIT_OK: u8 = 0;
const EXIT_BREAKING: u8 = 1;
const EXIT_FAILURE: u8 = 2;

/// Runs the command line in `args` and returns the process exit code.
///
/// `args` are the words after `--cli`, parsed as they are. `--color` is read
/// from the process arguments first so even the help obeys it.
pub fn run_cli<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    style::apply_color_from_args();
    let argv = std::iter::once(OsString::from("coco-mcp"))
        .chain(args.into_iter().map(Into::into))
        .collect::<Vec<_>>();
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(error) => {
            // Help and version print and exit 0; a bad argument prints and
            // exits 2, the operational-failure code.
            let code = if error.use_stderr() {
                EXIT_FAILURE
            } else {
                EXIT_OK
            };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            style::error(format!("cannot start the runtime: {error}"));
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    let update = update::start();
    let code = match runtime.block_on(commands::run(cli)) {
        Ok(code) => code,
        Err(failure) => {
            style::error(failure);
            EXIT_FAILURE
        }
    };
    if let Some(update) = update {
        update.finish();
    }
    ExitCode::from(code)
}
