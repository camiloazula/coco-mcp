//! The commands that send one request: `call`, `read` and `prompt`.

use std::time::{Duration, Instant};

use mcp_core::{ServerSpec, Session};
use mcp_store::{CallKind, CallStatus, NewCall};
use serde_json::{Value, json};

use crate::args::SourceArgs;
use crate::context::Ctx;
use crate::source::Source;
use crate::{EXIT_FAILURE, EXIT_OK, source, style};

/// A request to send, as History keeps it.
struct Request {
    kind: CallKind,
    name: String,
    arguments: Value,
}

/// What the server answered.
struct Answer {
    raw: Value,
    elapsed: Duration,
    /// The tool ran and said that it failed.
    is_tool_error: bool,
}

/// Calls a tool and prints its result.
pub(super) async fn call(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    (tool, arguments): (String, &str),
) -> Result<u8, String> {
    let arguments = parse_arguments(arguments)?;
    let request = Request {
        kind: CallKind::Tool,
        name: tool.clone(),
        arguments: arguments.clone(),
    };
    send(ctx, source, trailing, request, async |session| {
        let outcome = session.call_tool(&tool, arguments).await?;
        Ok(Answer {
            raw: outcome.raw,
            elapsed: outcome.elapsed,
            is_tool_error: outcome.is_error,
        })
    })
    .await
}

/// Reads a resource and prints its contents.
pub(super) async fn read(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    uri: String,
) -> Result<u8, String> {
    let request = Request {
        kind: CallKind::Resource,
        name: uri.clone(),
        arguments: Value::Null,
    };
    send(ctx, source, trailing, request, async |session| {
        let outcome = session.read_resource(&uri).await?;
        Ok(Answer {
            raw: outcome.raw,
            elapsed: outcome.elapsed,
            is_tool_error: false,
        })
    })
    .await
}

/// Gets a prompt and prints its messages.
pub(super) async fn prompt(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    (prompt, arguments): (String, &str),
) -> Result<u8, String> {
    let arguments = parse_arguments(arguments)?;
    let named = arguments.as_object().cloned().unwrap_or_default();
    let request = Request {
        kind: CallKind::Prompt,
        name: prompt.clone(),
        arguments,
    };
    send(ctx, source, trailing, request, async |session| {
        let outcome = session.get_prompt(&prompt, named).await?;
        Ok(Answer {
            raw: outcome.raw,
            elapsed: outcome.elapsed,
            is_tool_error: false,
        })
    })
    .await
}

/// Reads the value of `--args`.
fn parse_arguments(text: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("--args: {error}"))?;
    if !value.is_object() {
        return Err("--args must be a JSON object".into());
    }
    Ok(value)
}

/// Connects, sends one request with `ask`, records it and prints the answer.
async fn send(
    ctx: &Ctx,
    source: &SourceArgs,
    trailing: &[String],
    request: Request,
    ask: impl AsyncFnOnce(&Session) -> Result<Answer, mcp_core::Error>,
) -> Result<u8, String> {
    let spec = live_spec(source, trailing)?;
    let session = ctx.connect(spec.clone(), source).await?;
    let server_id = ctx.server_id(&spec, source)?;
    let started = Instant::now();
    let answer = ask(&session).await;
    let elapsed_ms = milliseconds(started.elapsed());
    session.close();
    let Request {
        kind,
        name,
        arguments,
    } = request;
    if let Some(server_id) = server_id {
        let (status, result, error) = match &answer {
            Ok(answer) if answer.is_tool_error => {
                (CallStatus::ToolError, Some(answer.raw.clone()), None)
            }
            Ok(answer) => (CallStatus::Ok, Some(answer.raw.clone()), None),
            Err(error) => (CallStatus::Failed, None, Some(error.to_string())),
        };
        ctx.record(NewCall {
            server_id,
            kind,
            name: name.clone(),
            args: arguments,
            result,
            status,
            error,
            elapsed_ms,
            agent: None,
        })?;
    }
    let answer = answer.map_err(|error| {
        let asked = match kind {
            CallKind::Tool => "call",
            CallKind::Resource | CallKind::Prompt => kind.as_str(),
        };
        format!("{asked} `{name}`: {error}")
    })?;
    ctx.print(&with_elapsed(answer.raw, answer.elapsed))?;
    if answer.is_tool_error {
        style::error(format!("tool `{name}` returned isError"));
        return Ok(EXIT_FAILURE);
    }
    Ok(EXIT_OK)
}

/// Returns the server `source` names; a stored snapshot has none.
fn live_spec(source: &SourceArgs, trailing: &[String]) -> Result<ServerSpec, String> {
    match source::parse(&source.source, trailing, &source.headers)? {
        Source::Server(spec) => Ok(spec),
        Source::File(_) | Source::Saved { .. } => {
            Err("this command needs a live server, not a snapshot".into())
        }
    }
}

/// Returns the answer with the time it took, as `_elapsedMs`.
fn with_elapsed(mut raw: Value, elapsed: Duration) -> Value {
    if let Some(members) = raw.as_object_mut() {
        members.insert("_elapsedMs".into(), json!(milliseconds(elapsed)));
    }
    raw
}

fn milliseconds(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}
