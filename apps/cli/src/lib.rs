//! The command-line mode of Coco MCP, `coco-mcp --cli …`, built on the same
//! core crates as the desktop mode. Everything after `--cli` is the command
//! line, as it is.
//!
//! Exit codes: 0 ok, 1 breaking change (`diff`), 2 operational failure
//! (cannot connect, JSON-RPC error, tool returned `isError`, a list `diff`
//! could not compare because one side failed to read it).

#![forbid(unsafe_code)]
#![expect(clippy::print_stdout, reason = "a command line prints")]

mod args;
mod context;
mod import;
mod saved;
mod source;
mod style;
mod update;

use std::ffi::OsString;
use std::fmt::Write as _;
use std::process::ExitCode;
use std::time::Duration;

use clap::{CommandFactory, Parser};
use mcp_core::{ServerSpec, Snapshot};
use mcp_store::{CallKind, CallStatus, NewCall, Store};
use serde_json::{Map, Value, json};

use crate::args::{Cli, Command, SourceArgs};
use crate::context::Ctx;
use crate::source::Source;

const EXIT_OK: u8 = 0;
const EXIT_BREAKING: u8 = 1;
const EXIT_FAILURE: u8 = 2;

/// Run the command line in `args`, the words after `--cli`, and return the
/// process exit code. The words are parsed as they are; `--color` is read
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
    let code = match runtime.block_on(run(cli)) {
        Ok(code) => code,
        Err(message) => {
            style::error(message);
            EXIT_FAILURE
        }
    };
    if let Some(update) = update {
        update.finish();
    }
    ExitCode::from(code)
}

/// Warn about each list `snapshot` is missing, whichever kind of source it
/// came from, so a list left empty by a failure is not taken for an empty
/// one. `side` names the source when a command reads two.
fn warn_list_failures(snapshot: &Snapshot, side: Option<&str>) {
    let prefix = side.map(|side| format!("{side}: ")).unwrap_or_default();
    for failure in &snapshot.list_failures {
        style::warn(format!(
            "{prefix}`{}` failed: {}",
            failure.method, failure.error
        ));
    }
}

fn parse_args(text: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("--args: {e}"))?;
    if !value.is_object() {
        return Err("--args must be a JSON object".into());
    }
    Ok(value)
}

async fn run(cli: Cli) -> Result<u8, String> {
    let Some(command) = cli.command else {
        Cli::command().print_help().map_err(|e| e.to_string())?;
        println!();
        return Ok(EXIT_OK);
    };
    let store = match &cli.db {
        Some(path) => Some(Store::open(path).map_err(|e| format!("--db {}: {e}", path.display()))?),
        None => None,
    };
    let ctx = Ctx {
        store,
        timeout: Duration::from_secs(cli.timeout.max(1)),
        events: cli.events,
        compact: cli.compact,
    };

    match command {
        Command::History { server, limit } => {
            let store = ctx.store.as_ref().ok_or("history needs --db <path>")?;
            let server_id = match server {
                Some(name) => Some(saved::find(store, &name)?.id),
                None => None,
            };
            let calls = store
                .list_calls(server_id.as_deref(), limit)
                .map_err(|e| e.to_string())?;
            ctx.print(&serde_json::to_value(calls).map_err(|e| e.to_string())?)?;
            Ok(EXIT_OK)
        }
        Command::Snapshot {
            source,
            out,
            trailing,
        } => {
            let snapshot = ctx.load_snapshot(&source, &trailing).await?;
            warn_list_failures(&snapshot, None);
            emit_snapshot(&ctx, &snapshot, out.as_deref())?;
            Ok(EXIT_OK)
        }
        Command::Docs {
            source,
            out,
            format,
            trailing,
        } => {
            let snapshot = ctx.load_snapshot(&source, &trailing).await?;
            warn_list_failures(&snapshot, None);
            write_docs(&snapshot, &out, &format)?;
            Ok(EXIT_OK)
        }
        Command::Diff {
            a,
            b,
            headers,
            bearer_env,
            oauth,
            protocol,
            text,
        } => {
            let side = |source: &str| SourceArgs {
                source: source.to_owned(),
                headers: headers.clone(),
                bearer_env: bearer_env.clone(),
                oauth,
                protocol: protocol.clone(),
            };
            let before = ctx.load_snapshot(&side(&a), &[]).await?;
            let after = ctx.load_snapshot(&side(&b), &[]).await?;
            warn_list_failures(&before, Some(a.as_str()));
            warn_list_failures(&after, Some(b.as_str()));
            let diff = mcp_diff::diff(Some(&before), &after);
            if text {
                anstream::print!("{}", diff_text(&diff));
            } else {
                ctx.print(&serde_json::to_value(&diff).map_err(|e| e.to_string())?)?;
            }
            if diff.has_breaking() {
                return Ok(EXIT_BREAKING);
            }
            // A list that was not compared may hide a breaking change, so a
            // gate on the exit code must not pass it as unchanged.
            if let Some(note) = diff.not_compared() {
                style::error(note);
                return Ok(EXIT_FAILURE);
            }
            Ok(EXIT_OK)
        }
        Command::ImportConfig { path } => {
            let store = ctx
                .store
                .as_ref()
                .ok_or("import-config needs --db <path>")?;
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let config = mcp_exchange::read_client_config(&text)?;
            let added = import::import(store, &mcp_auth::KeyringStore::default(), config)?;
            ctx.print(&json!({ "imported": added }))?;
            Ok(EXIT_OK)
        }
        Command::ExportConfig { server } => {
            let store = ctx
                .store
                .as_ref()
                .ok_or("export-config needs --db <path>")?;
            let servers = match server {
                Some(name) => vec![saved::find(store, &name)?],
                None => store.list_servers().map_err(|e| e.to_string())?,
            };
            let config = mcp_exchange::client_config(&servers);
            for note in config.notes {
                style::warn(note);
            }
            ctx.print(&config.value)?;
            Ok(EXIT_OK)
        }
        Command::Call {
            source,
            tool,
            args,
            trailing,
        } => {
            let args = parse_args(&args)?;
            let spec = live_spec(&source, &trailing)?;
            let session = ctx.connect(spec.clone(), &source).await?;
            let server_id = ctx.server_id(&spec, &source)?;
            let started = std::time::Instant::now();
            let outcome = session.call_tool(&tool, args.clone()).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            session.close();
            match outcome {
                Ok(outcome) => {
                    if let Some(server_id) = server_id {
                        ctx.record(NewCall {
                            server_id,
                            kind: CallKind::Tool,
                            name: tool.clone(),
                            args,
                            result: Some(outcome.raw.clone()),
                            status: if outcome.is_error {
                                CallStatus::ToolError
                            } else {
                                CallStatus::Ok
                            },
                            error: None,
                            elapsed_ms,
                            agent: None,
                        })?;
                    }
                    ctx.print(&with_elapsed(outcome.raw, outcome.elapsed))?;
                    if outcome.is_error {
                        style::error(format!("tool `{tool}` returned isError"));
                        Ok(EXIT_FAILURE)
                    } else {
                        Ok(EXIT_OK)
                    }
                }
                Err(e) => {
                    if let Some(server_id) = server_id {
                        ctx.record(NewCall {
                            server_id,
                            kind: CallKind::Tool,
                            name: tool.clone(),
                            args,
                            result: None,
                            status: CallStatus::Failed,
                            error: Some(e.to_string()),
                            elapsed_ms,
                            agent: None,
                        })?;
                    }
                    Err(format!("call `{tool}`: {e}"))
                }
            }
        }
        Command::Read {
            source,
            uri,
            trailing,
        } => {
            let spec = live_spec(&source, &trailing)?;
            let session = ctx.connect(spec.clone(), &source).await?;
            let server_id = ctx.server_id(&spec, &source)?;
            let started = std::time::Instant::now();
            let outcome = session.read_resource(&uri).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            session.close();
            finish(
                &ctx,
                server_id,
                CallKind::Resource,
                &uri,
                Value::Null,
                elapsed_ms,
                outcome.map(|o| (o.raw, o.elapsed)),
            )
        }
        Command::Prompt {
            source,
            name,
            args,
            trailing,
        } => {
            let args = parse_args(&args)?;
            let spec = live_spec(&source, &trailing)?;
            let session = ctx.connect(spec.clone(), &source).await?;
            let server_id = ctx.server_id(&spec, &source)?;
            let map: Map<String, Value> = args.as_object().cloned().unwrap_or_default();
            let started = std::time::Instant::now();
            let outcome = session.get_prompt(&name, map).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            session.close();
            finish(
                &ctx,
                server_id,
                CallKind::Prompt,
                &name,
                args,
                elapsed_ms,
                outcome.map(|o| (o.raw, o.elapsed)),
            )
        }
    }
}

/// Whether `url` is `http://` to a host other than this machine, where a
/// token would travel in clear text.
fn plain_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or(authority);
    !(host.starts_with("127.") || host.starts_with("localhost") || host.starts_with("[::1]"))
}

fn live_spec(source: &SourceArgs, trailing: &[String]) -> Result<ServerSpec, String> {
    match source::parse(&source.source, trailing, &source.headers)? {
        Source::Server(spec) => Ok(spec),
        Source::File(_) | Source::Saved { .. } => {
            Err("this command needs a live server, not a snapshot".into())
        }
    }
}

/// Human-readable diff listing.
fn diff_text(diff: &mcp_diff::SnapshotDiff) -> String {
    let severity_style = |s: mcp_diff::Severity| match s {
        mcp_diff::Severity::Breaking => style::ERROR,
        mcp_diff::Severity::Compatible => style::GOOD,
        mcp_diff::Severity::Cosmetic => style::MUTED,
    };
    let counts: Vec<String> = [
        (diff.breaking, "breaking", mcp_diff::Severity::Breaking),
        (
            diff.compatible,
            "compatible",
            mcp_diff::Severity::Compatible,
        ),
        (diff.cosmetic, "cosmetic", mcp_diff::Severity::Cosmetic),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, label, severity)| style::paint(severity_style(severity), format!("{n} {label}")))
    .collect();
    let mut out = if counts.is_empty() {
        format!("{}\n", diff.summary())
    } else {
        let note = diff.not_compared().map(|note| format!(" · {note}"));
        format!("{}{}\n", counts.join(" · "), note.unwrap_or_default())
    };
    for change in diff.changes() {
        let kind = match change.kind {
            mcp_diff::ItemKind::Server => "server",
            mcp_diff::ItemKind::Tool => "tool",
            mcp_diff::ItemKind::Resource => "resource",
            mcp_diff::ItemKind::ResourceTemplate => "template",
            mcp_diff::ItemKind::Prompt => "prompt",
        };
        let path = if change.path.is_empty() {
            String::new()
        } else {
            format!(" {}", change.path)
        };
        // `server` is both the kind and the name of the initialize row.
        let subject = if change.kind == mcp_diff::ItemKind::Server {
            kind.to_owned()
        } else {
            format!("{kind} {}", change.name)
        };
        let _ = writeln!(
            out,
            "{} {subject}{path}: {}",
            style::paint(
                severity_style(change.severity),
                format!("{:<11}", change.severity.label())
            ),
            change.summary
        );
    }
    out
}

fn with_elapsed(mut raw: Value, elapsed: Duration) -> Value {
    if let Some(obj) = raw.as_object_mut() {
        obj.insert(
            "_elapsedMs".into(),
            json!(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)),
        );
    }
    raw
}

/// Shared tail of `read` and `prompt`: record, print, map errors.
fn finish(
    ctx: &Ctx,
    server_id: Option<String>,
    kind: CallKind,
    name: &str,
    args: Value,
    elapsed_ms: u64,
    outcome: Result<(Value, Duration), mcp_core::Error>,
) -> Result<u8, String> {
    match outcome {
        Ok((raw, elapsed)) => {
            if let Some(server_id) = server_id {
                ctx.record(NewCall {
                    server_id,
                    kind,
                    name: name.to_owned(),
                    args,
                    result: Some(raw.clone()),
                    status: CallStatus::Ok,
                    error: None,
                    elapsed_ms,
                    agent: None,
                })?;
            }
            ctx.print(&with_elapsed(raw, elapsed))?;
            Ok(EXIT_OK)
        }
        Err(e) => {
            if let Some(server_id) = server_id {
                ctx.record(NewCall {
                    server_id,
                    kind,
                    name: name.to_owned(),
                    args,
                    result: None,
                    status: CallStatus::Failed,
                    error: Some(e.to_string()),
                    elapsed_ms,
                    agent: None,
                })?;
            }
            Err(format!("{} `{name}`: {e}", kind.as_str()))
        }
    }
}

/// Write the docs of `snapshot` into `dir` in the formats named, and say what
/// the page holds and what a reader would miss.
fn write_docs(
    snapshot: &Snapshot,
    dir: &std::path::Path,
    formats: &[String],
) -> Result<(), String> {
    let options = mcp_docs::Options {
        formats: mcp_docs::Formats {
            html: formats.iter().any(|f| f == "html"),
            markdown: formats.iter().any(|f| f == "md"),
            spec: formats.iter().any(|f| f == "json"),
        },
        ..mcp_docs::Options::default()
    };
    let files = mcp_docs::render(snapshot, &options);
    if files.is_empty() {
        return Err("--format names no file to write".into());
    }
    mcp_docs::write(dir, &files).map_err(|e| format!("{}: {e}", dir.display()))?;
    let ready = mcp_docs::readiness(snapshot, options.sections);
    let names: Vec<&str> = files.iter().map(|f| f.name).collect();
    style::status(
        "Wrote",
        format!(
            "{} for {} ({}) to {}",
            names.join(", "),
            snapshot.server_name().unwrap_or("server"),
            ready.summary(),
            dir.display()
        ),
    );
    for gap in &ready.gaps {
        if !matches!(gap, mcp_docs::Gap::ListFailed { .. }) {
            style::warn(gap.text());
        }
    }
    Ok(())
}

fn emit_snapshot(
    ctx: &Ctx,
    snapshot: &Snapshot,
    out: Option<&std::path::Path>,
) -> Result<(), String> {
    let mut value = serde_json::to_value(snapshot).map_err(|e| e.to_string())?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("digest".into(), Value::String(snapshot.digest()));
    }
    match out {
        Some(path) => {
            let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
            std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
            style::status(
                "Wrote",
                format!(
                    "snapshot of {} ({} tools, {} resources, {} prompts) to {}",
                    snapshot.server_name().unwrap_or("server"),
                    snapshot.tools.len(),
                    snapshot.resources.len(),
                    snapshot.prompts.len(),
                    path.display()
                ),
            );
            Ok(())
        }
        None => ctx.print(&value),
    }
}
