//! The commands: each reads its arguments, does its work and prints.

use std::time::Duration;

use clap::CommandFactory;
use mcp_core::Snapshot;
use mcp_store::Store;

use crate::args::{Cli, Command, SourceArgs};
use crate::context::Ctx;
use crate::{EXIT_OK, style};

mod database;
mod diff;
mod files;
mod requests;

/// Runs the command `cli` names and returns the exit code.
pub(crate) async fn run(cli: Cli) -> Result<u8, String> {
    let Some(command) = cli.command else {
        Cli::command()
            .print_help()
            .map_err(|error| error.to_string())?;
        println!();
        return Ok(EXIT_OK);
    };
    let store = match &cli.db {
        Some(path) => {
            Some(Store::open(path).map_err(|error| format!("--db {}: {error}", path.display()))?)
        }
        None => None,
    };
    let ctx = Ctx {
        store,
        timeout: Duration::from_secs(cli.timeout.max(1)),
        events: cli.events,
        compact: cli.compact,
    };
    match command {
        Command::Snapshot {
            source,
            out,
            trailing,
        } => files::snapshot(&ctx, &source, &trailing, out.as_deref()).await?,
        Command::Docs {
            source,
            out,
            format,
            trailing,
        } => files::docs(&ctx, &source, &trailing, (&out, &format)).await?,
        Command::Call {
            source,
            tool,
            args,
            trailing,
        } => return requests::call(&ctx, &source, &trailing, (tool, &args)).await,
        Command::Read {
            source,
            uri,
            trailing,
        } => return requests::read(&ctx, &source, &trailing, uri).await,
        Command::Prompt {
            source,
            name,
            args,
            trailing,
        } => return requests::prompt(&ctx, &source, &trailing, (name, &args)).await,
        Command::Diff {
            before,
            after,
            headers,
            bearer_env,
            oauth,
            protocol,
            text,
        } => {
            let side = |source: String| SourceArgs {
                source,
                headers: headers.clone(),
                bearer_env: bearer_env.clone(),
                oauth,
                protocol: protocol.clone(),
            };
            return diff::diff(&ctx, (&side(before), &side(after)), text).await;
        }
        Command::ExportConfig { server } => database::export_config(&ctx, server.as_deref())?,
        Command::ImportConfig { path } => database::import_config(&ctx, &path)?,
        Command::History { server, limit } => {
            database::history(&ctx, server.as_deref(), limit)?;
        }
    }
    Ok(EXIT_OK)
}

/// Warns about each list `snapshot` is missing.
///
/// A list left empty by a failure is not taken for an empty one then.
/// `side` names the source when a command reads two.
fn warn_list_failures(snapshot: &Snapshot, side: Option<&str>) {
    let prefix = side.map(|side| format!("{side}: ")).unwrap_or_default();
    for failure in &snapshot.list_failures {
        style::warn(format!(
            "{prefix}`{}` failed: {}",
            failure.method, failure.error
        ));
    }
}
