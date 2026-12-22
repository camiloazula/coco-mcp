//! The mock server: its state, its tools, its prompts and its resources.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::{InputResponses, RequestState};
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{
    CallToolResponse, CallToolResult, ContentBlock, CreateMessageRequestParams, LoggingLevel,
    LoggingMessageNotificationParam, ProgressNotificationParam, PromptMessage, ProtocolVersion,
    Resource, ResourceContents, ResourceUpdatedNotificationParam, Role, SamplingMessage,
};
use rmcp::service::{RequestContext, SubscriptionSink};
use rmcp::transport::IntoTransport;
use rmcp::{RoleServer, ServiceExt, prompt, prompt_router, tool, tool_router};

use crate::args::{
    AddArgs, AddArgsV2, AddResourceArgs, ArithmeticResult, ComplexArgs, EchoArgs, ElicitArgs,
    ExitArgs, FailArgs, GreetArgs, KindsArgs, LogArgs, LongArgs, MAX_LOG_BURST, MAX_PROGRESS_STEPS,
    MAX_ROWS, MultiplyArgs, ProgressArgs, ProseArgs, RowsArgs, SampleArgs, SleepArgs, StderrArgs,
    SummarizeArgs,
};
use crate::big::{BIG_KINDS, BIG_PREFIX, big_block, big_resource, markdown, prose, prose_bytes};
use crate::declared::{declared_meta, declared_schema, number_value_schema};
use crate::elicit::{asking, elicit_in_rounds, elicit_over, text_result};
use crate::faults::Faults;
use crate::legacy::RefuseDiscover;
use crate::schema::Schema;
use crate::{COUNTER_URI, EXTRA_PREFIX};

/// The key `sample` names its input request under.
const SAMPLE_KEY: &str = "sample";

/// The key `roots` names its input request under.
const ROOTS_KEY: &str = "roots";

/// The mock server handler.
#[derive(Debug, Clone)]
pub struct MockServer {
    pub(crate) schema: Schema,
    pub(crate) faults: Faults,
    counter: Arc<AtomicUsize>,
    pub(crate) subscriptions: Arc<Mutex<BTreeSet<String>>>,
    /// Names `add_resource` added, in order.
    extra_resources: Arc<Mutex<Vec<String>>>,
    /// Rank (see [`level_rank`]) of the lowest level `log` sends to a legacy
    /// client.
    pub(crate) log_floor: Arc<AtomicUsize>,
    /// The `subscriptions/listen` streams open on the server, by a number
    /// of their own.
    pub(crate) listeners: Arc<Mutex<Vec<(u64, SubscriptionSink)>>>,
    pub(crate) next_listener: Arc<AtomicU64>,
    /// Serving its own process over stdio, so `exit` may end it.
    standalone: bool,
    pub(crate) tool_router: ToolRouter<Self>,
    pub(crate) prompt_router: PromptRouter<Self>,
}

impl MockServer {
    /// Builds a server for `schema`.
    pub fn new(schema: Schema) -> Self {
        Self::with_faults(schema, Faults::default())
    }

    /// Builds a server for `schema` whose lists misbehave as `faults` says.
    pub fn with_faults(schema: Schema, faults: Faults) -> Self {
        let tool_router = match schema {
            Schema::V1 => Self::common_tools() + Self::v1_tools(),
            Schema::V2 => Self::common_tools() + Self::v2_tools(),
        };
        Self {
            schema,
            faults,
            counter: Arc::new(AtomicUsize::new(0)),
            subscriptions: Arc::new(Mutex::new(BTreeSet::new())),
            extra_resources: Arc::new(Mutex::new(Vec::new())),
            log_floor: Arc::new(AtomicUsize::new(0)),
            listeners: Arc::new(Mutex::new(Vec::new())),
            next_listener: Arc::new(AtomicU64::new(0)),
            standalone: false,
            tool_router,
            prompt_router: Self::prompt_router(),
        }
    }

    /// Serves over the process's stdin/stdout until the client disconnects.
    pub async fn serve_stdio(schema: Schema, faults: Faults) -> anyhow::Result<()> {
        let server = Self {
            standalone: true,
            ..Self::with_faults(schema, faults)
        };
        let service = if faults.legacy_only {
            let transport =
                IntoTransport::<RoleServer, _, _>::into_transport(rmcp::transport::stdio());
            server.serve(RefuseDiscover::new(transport)).await?
        } else {
            server.serve(rmcp::transport::stdio()).await?
        };
        service.waiting().await?;
        Ok(())
    }

    /// Serves over an in-process duplex stream; returns the client end.
    pub fn serve_duplex(schema: Schema) -> tokio::io::DuplexStream {
        Self::serve_duplex_with(schema, Faults::default())
    }

    /// Serves as [`Self::serve_duplex`] does, with lists that misbehave as
    /// `faults` says.
    pub fn serve_duplex_with(schema: Schema, faults: Faults) -> tokio::io::DuplexStream {
        let (server_side, client_side) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let server = Self::with_faults(schema, faults);
            let started = if faults.legacy_only {
                let transport = IntoTransport::<RoleServer, _, _>::into_transport(server_side);
                server.serve(RefuseDiscover::new(transport)).await
            } else {
                server.serve(server_side).await
            };
            match started {
                Ok(service) => {
                    let _ = service.waiting().await;
                }
                Err(error) => tracing::warn!("mock server failed to start: {error}"),
            }
        });
        client_side
    }

    /// Returns the subscription streams open on the server.
    fn listening(&self) -> Vec<SubscriptionSink> {
        self.listeners
            .lock()
            .map(|open| open.iter().map(|(_, sink)| sink.clone()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn resources(&self) -> Vec<Resource> {
        let mut resources = vec![
            Resource::new("mock://text/hello", "hello.txt")
                .with_title("Hello")
                .with_description("A plain text greeting")
                .with_mime_type("text/plain"),
            Resource::new("mock://json/config", "config.json")
                .with_description("A JSON document")
                .with_mime_type("application/json"),
            Resource::new("mock://md/readme", "README.md")
                .with_description("A Markdown document")
                .with_mime_type("text/markdown"),
            Resource::new("mock://png/pixel", "pixel.png")
                .with_description("A 16x16 checkerboard PNG")
                .with_mime_type("image/png"),
            Resource::new(COUNTER_URI, "counter")
                .with_description("Increments on every `bump` call; subscribable")
                .with_mime_type("text/plain"),
            Resource::new(format!("{BIG_PREFIX}rows.json"), "rows.json")
                .with_description("A large JSON document")
                .with_mime_type("application/json"),
            Resource::new(format!("{BIG_PREFIX}prose.txt"), "prose.txt")
                .with_description("A large plain text")
                .with_mime_type("text/plain"),
            Resource::new(format!("{BIG_PREFIX}readme.md"), "readme.md")
                .with_description("A large Markdown document")
                .with_mime_type("text/markdown"),
        ];
        if let Ok(extra) = self.extra_resources.lock() {
            resources.extend(extra.iter().map(|name| {
                Resource::new(format!("{EXTRA_PREFIX}{name}"), name.clone())
                    .with_description("Added by `add_resource`")
                    .with_mime_type("text/plain")
            }));
        }
        resources
    }

    pub(crate) fn read(&self, uri: &str) -> Option<ResourceContents> {
        // 16x16 checkerboard PNG (accent / background), visible in viewers.
        const PIXEL_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAJElEQVR42mOI378fjsTEJeEIlzjDINRAjCJk8cGoYTQeBoUGALYOEZAweb38AAAAAElFTkSuQmCC";
        match uri {
            "mock://text/hello" => {
                Some(ResourceContents::text("Hello from the mock server.\n", uri))
            }
            "mock://json/config" => Some(ResourceContents::TextResourceContents {
                uri: uri.to_owned(),
                mime_type: Some("application/json".into()),
                text: r#"{"name":"mock","features":["tools","resources","prompts"],"retries":3}"#
                    .into(),
                meta: None,
            }),
            "mock://md/readme" => Some(ResourceContents::TextResourceContents {
                uri: uri.to_owned(),
                mime_type: Some("text/markdown".into()),
                text: "# Mock server\n\nThis is **Markdown** with a list:\n\n- one\n- two\n".into(),
                meta: None,
            }),
            "mock://png/pixel" => Some(ResourceContents::BlobResourceContents {
                uri: uri.to_owned(),
                mime_type: Some("image/png".into()),
                blob: PIXEL_PNG_BASE64.into(),
                meta: None,
            }),
            COUNTER_URI => Some(ResourceContents::text(
                self.counter.load(Ordering::Relaxed).to_string(),
                uri,
            )),
            other => {
                if let Some(id) = other.strip_prefix("mock://item/") {
                    return Some(ResourceContents::text(format!("item {id}"), other));
                }
                if let Some(rest) = other.strip_prefix(BIG_PREFIX) {
                    return big_resource(other, rest);
                }
                let name = other.strip_prefix(EXTRA_PREFIX)?;
                let added = self
                    .extra_resources
                    .lock()
                    .is_ok_and(|extra| extra.iter().any(|n| n == name));
                added.then(|| ResourceContents::text(format!("extra {name}"), other))
            }
        }
    }
}

#[tool_router(router = common_tools)]
impl MockServer {
    #[tool(
        description = "Write each of `lines` to the process's stderr, as a server logging\n\
          outside the protocol does."
    )]
    fn stderr(&self, Parameters(args): Parameters<StderrArgs>) -> String {
        use std::io::Write as _;
        let mut err = std::io::stderr().lock();
        let written = args
            .lines
            .iter()
            .filter(|line| writeln!(err, "{line}").is_ok())
            .count();
        let _ = err.flush();
        format!("wrote {written} lines")
    }

    #[tool(
        description = "Answer, then end the process with `code`, as a server that crashes\n\
          mid-session. Only a server serving its own process over stdio exits;\n\
          one in a test's process refuses."
    )]
    fn exit(&self, Parameters(args): Parameters<ExitArgs>) -> CallToolResult {
        if !self.standalone {
            return CallToolResult::error(vec![ContentBlock::text(
                "exit only ends a server serving its own process over stdio",
            )]);
        }
        let delay = std::time::Duration::from_millis(args.delay_ms.unwrap_or(50).min(10_000));
        let code = args.code;
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            std::process::exit(code);
        });
        CallToolResult::success(vec![ContentBlock::text(format!(
            "exiting with {code} in {}ms",
            delay.as_millis()
        ))])
    }

    #[tool(description = "Return an error result (`isError: true`) with the given message.")]
    fn fail(&self, Parameters(args): Parameters<FailArgs>) -> CallToolResult {
        CallToolResult::error(vec![ContentBlock::text(args.message)])
    }

    #[tool(description = "Exercise nested objects, arrays, enums and optional fields.")]
    fn complex(&self, Parameters(args): Parameters<ComplexArgs>) -> String {
        format!(
            "user={} role={:?} tags={} address={} metadata={}",
            args.user.name,
            args.user.role,
            args.tags.len(),
            args.address.is_some(),
            args.metadata.is_some()
        )
    }

    #[tool(
        description = "Take one argument of every type a form can draw, and the mixed cases:\n\
          nullable, string or number, tagged shapes, lists, maps, pairs and\n\
          free JSON. Answers with what it understood."
    )]
    fn kinds(&self, Parameters(args): Parameters<KindsArgs>) -> String {
        format!(
            "text={} word={} email={} link={} count={} ratio={} flag={} role={:?} nickname={:?} \
             score={:?} id={:?} shape={:?} tags={} people={} scores={} pair=({}, {}) \
             address={} extra={}",
            args.text,
            args.word,
            args.email,
            args.link,
            args.count,
            args.ratio,
            args.flag,
            args.role,
            args.nickname,
            args.score,
            args.id,
            args.shape,
            args.tags.len(),
            args.people.len(),
            args.scores.len(),
            args.pair.0,
            args.pair.1,
            args.address.city,
            args.extra
        )
    }

    #[tool(
        description = "Increment the counter resource and tell whoever subscribed to it: the\n\
          subscription streams open on the server, and a legacy client that\n\
          asked with `resources/subscribe`."
    )]
    async fn bump(&self, context: RequestContext<RoleServer>) -> String {
        let value = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        for stream in self.listening() {
            let _ = stream.notify_resource_updated(COUNTER_URI).await;
        }
        let subscribed = self
            .subscriptions
            .lock()
            .is_ok_and(|subscriptions| subscriptions.contains(COUNTER_URI));
        if subscribed && !is_modern(&context) {
            let _ = context
                .peer
                .notify_resource_updated(ResourceUpdatedNotificationParam::new(COUNTER_URI))
                .await;
        }
        value.to_string()
    }

    #[tool(description = "Send a `notifications/message` log entry to the client, `count` times.")]
    async fn log(
        &self,
        context: RequestContext<RoleServer>,
        Parameters(args): Parameters<LogArgs>,
    ) -> String {
        let level = match args.level.as_str() {
            "debug" => LoggingLevel::Debug,
            "warning" | "warn" => LoggingLevel::Warning,
            "error" => LoggingLevel::Error,
            _ => LoggingLevel::Info,
        };
        // Below the level the client asked for: not sent. A legacy client
        // sets it with `logging/setLevel`, a modern one in the request.
        let floor = if is_modern(&context) {
            context.meta.log_level().map_or(0, level_rank)
        } else {
            self.log_floor.load(Ordering::Relaxed)
        };
        if level_rank(level) < floor {
            return "logged=false".into();
        }
        let count = args.count.unwrap_or(1).clamp(1, MAX_LOG_BURST);
        let mut sent = true;
        for _ in 0..count {
            sent &= context
                .peer
                .notify_logging_message(
                    LoggingMessageNotificationParam::new(
                        level,
                        serde_json::Value::String(args.message.clone()),
                    )
                    .with_logger("mock"),
                )
                .await
                .is_ok();
        }
        format!("logged={sent}")
    }

    #[tool(
        description = "Return `count` rows as one JSON text block, so a client can be tested\n\
          against a result too large to draw at once."
    )]
    fn rows(&self, Parameters(args): Parameters<RowsArgs>) -> String {
        let rows = (0..args.count.min(MAX_ROWS))
            .map(|id| serde_json::json!({"id": id, "ok": true}))
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    #[tool(
        description = "Return about `kilobytes` of plain text as one text block, so a client\n\
          can be tested against a long answer that is not JSON."
    )]
    fn text(&self, Parameters(args): Parameters<ProseArgs>) -> String {
        prose(prose_bytes(&args))
    }

    #[tool(
        description = "Return about `kilobytes` of Markdown as an embedded `text/markdown`\n\
          resource, so a client can be tested against a long rendered answer."
    )]
    fn markdown(&self, Parameters(args): Parameters<ProseArgs>) -> CallToolResult {
        CallToolResult::success(vec![ContentBlock::resource(
            ResourceContents::TextResourceContents {
                uri: "mock://md/long".into(),
                mime_type: Some("text/markdown".into()),
                text: markdown(prose_bytes(&args)),
                meta: None,
            },
        )])
    }

    #[tool(
        description = "Report `steps` progress notifications against the request's progress\n\
          token, one every `delay_ms`, then answer. Stops early when the client\n\
          cancels the request."
    )]
    async fn progress(
        &self,
        context: RequestContext<RoleServer>,
        Parameters(args): Parameters<ProgressArgs>,
    ) -> String {
        let steps = args.steps.min(MAX_PROGRESS_STEPS);
        let delay = std::time::Duration::from_millis(args.delay_ms.unwrap_or(50).min(10_000));
        let token = context.meta.get_progress_token();
        for step in 1..=steps {
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                () = context.ct.cancelled() => return format!("cancelled after {} of {steps}", step - 1),
            }
            if let Some(token) = &token {
                let _ = context
                    .peer
                    .notify_progress(
                        ProgressNotificationParam::new(token.clone(), f64::from(step))
                            .with_total(f64::from(steps))
                            .with_message(format!("step {step} of {steps}")),
                    )
                    .await;
            }
        }
        format!("done {steps} steps")
    }

    #[tool(
        description = "Add a resource named `name` and tell the client its resource list\n\
          changed."
    )]
    async fn add_resource(
        &self,
        context: RequestContext<RoleServer>,
        Parameters(args): Parameters<AddResourceArgs>,
    ) -> String {
        if let Ok(mut extra) = self.extra_resources.lock()
            && !extra.contains(&args.name)
        {
            extra.push(args.name.clone());
        }
        for stream in self.listening() {
            let _ = stream.notify_resource_list_changed().await;
        }
        if !is_modern(&context) {
            let _ = context.peer.notify_resource_list_changed().await;
        }
        format!("{EXTRA_PREFIX}{}", args.name)
    }

    #[tool(
        output_schema = number_value_schema(),
        description = "Return `structuredContent` whose `value` is text, although the tool\n\
          declares a number, so a client can be tested on a result that breaks\n\
          its own output schema."
    )]
    fn mistyped(&self) -> CallToolResult {
        CallToolResult::structured(serde_json::json!({"value": "three"}))
    }

    #[tool(
        description = "Declare everything a tool can beside its input: a long output\n\
          schema, annotations and `_meta`, so a client's schema view is tested\n\
          on several blocks at once.",
        output_schema = declared_schema(),
        annotations(title = "Declared", read_only_hint = true, idempotent_hint = true),
        meta = declared_meta()
    )]
    fn declared(&self) -> CallToolResult {
        CallToolResult::structured(serde_json::json!({
            "id": "declared-1",
            "name": "declared",
            "tags": ["mock"],
            "address": {"street": "1 Mock St", "city": "Mockville", "postcode": "00000", "country": "XX"},
            "items": [],
            "counts": {"read": 0, "written": 0, "failed": 0},
        }))
    }

    #[tool(
        description = "Ask the client to answer a question: with `elicitation/create` on a\n\
          legacy request, as an input request of a round trip on a 2026-07-28\n\
          one."
    )]
    async fn elicit(
        &self,
        context: RequestContext<RoleServer>,
        InputResponses(responses): InputResponses,
        RequestState(state): RequestState,
        Parameters(args): Parameters<ElicitArgs>,
    ) -> CallToolResponse {
        if is_modern(&context) {
            return elicit_in_rounds(responses, state, &args);
        }
        text_result(elicit_over(&context.peer, args).await)
    }

    #[tool(
        description = "Ask the client to complete a prompt: with `sampling/createMessage` on\n\
          a legacy request, as an input request on a 2026-07-28 one."
    )]
    async fn sample(
        &self,
        context: RequestContext<RoleServer>,
        InputResponses(responses): InputResponses,
        Parameters(args): Parameters<SampleArgs>,
    ) -> CallToolResponse {
        if is_modern(&context) {
            return match responses
                .as_ref()
                .and_then(|responses| responses.get(SAMPLE_KEY))
            {
                Some(answer) => text_result(answer.to_string()),
                None => asking(
                    SAMPLE_KEY,
                    serde_json::json!({
                        "method": "sampling/createMessage",
                        "params": {
                            "messages": [{
                                "role": "user",
                                "content": {"type": "text", "text": args.prompt},
                            }],
                            "maxTokens": 64,
                        },
                    }),
                    None,
                ),
            };
        }
        let params =
            CreateMessageRequestParams::new(vec![SamplingMessage::user_text(args.prompt)], 64);
        text_result(match context.peer.create_message(params).await {
            Ok(result) => serde_json::to_string(&result).unwrap_or_else(|error| error.to_string()),
            Err(error) => format!("sampling error: {error}"),
        })
    }

    #[tool(
        description = "Ask the client for its roots and return them as JSON: with\n\
          `roots/list` on a legacy request, as an input request on a 2026-07-28\n\
          one."
    )]
    async fn roots(
        &self,
        context: RequestContext<RoleServer>,
        InputResponses(responses): InputResponses,
    ) -> CallToolResponse {
        if is_modern(&context) {
            return match responses
                .as_ref()
                .and_then(|responses| responses.get(ROOTS_KEY))
            {
                Some(answer) => text_result(answer.to_string()),
                None => asking(ROOTS_KEY, serde_json::json!({"method": "roots/list"}), None),
            };
        }
        text_result(match context.peer.list_roots().await {
            Ok(result) => serde_json::to_string(&result).unwrap_or_else(|error| error.to_string()),
            Err(error) => format!("roots error: {error}"),
        })
    }
}

#[tool_router(router = v1_tools)]
impl MockServer {
    #[tool(description = "Echo the text back.")]
    fn echo(&self, Parameters(args): Parameters<EchoArgs>) -> String {
        args.text
    }

    #[tool(description = "Add two numbers.")]
    fn add(&self, Parameters(args): Parameters<AddArgs>) -> Json<ArithmeticResult> {
        Json(ArithmeticResult {
            value: args.left + args.right,
        })
    }

    #[tool(description = "Wait for the given number of milliseconds.")]
    async fn sleep(&self, Parameters(args): Parameters<SleepArgs>) -> String {
        tokio::time::sleep(std::time::Duration::from_millis(args.millis.min(10_000))).await;
        format!("slept {}ms", args.millis)
    }
}

#[tool_router(router = v2_tools)]
impl MockServer {
    #[tool(
        name = "add",
        description = "Add two numbers, rounded to `precision` decimals."
    )]
    fn add_v2(&self, Parameters(args): Parameters<AddArgsV2>) -> Json<ArithmeticResult> {
        let factor = 10f64.powi(i32::try_from(args.precision).unwrap_or(i32::MAX));
        Json(ArithmeticResult {
            value: ((args.left + args.right) * factor).round() / factor,
        })
    }

    #[tool(description = "Multiply two numbers.")]
    fn multiply(&self, Parameters(args): Parameters<MultiplyArgs>) -> Json<ArithmeticResult> {
        Json(ArithmeticResult {
            value: args.left * args.right,
        })
    }

    #[tool(
        name = "sleep",
        description = "Pause for the given number of milliseconds (capped at ten seconds)."
    )]
    async fn sleep_v2(&self, Parameters(args): Parameters<SleepArgs>) -> String {
        tokio::time::sleep(std::time::Duration::from_millis(args.millis.min(10_000))).await;
        format!("slept {}ms", args.millis)
    }
}

#[expect(
    missing_docs,
    reason = "the macro writes a public item for each prompt"
)]
#[prompt_router]
impl MockServer {
    #[prompt(description = "Greet someone by name.")]
    fn greet(&self, Parameters(args): Parameters<GreetArgs>) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            format!("Please greet {} warmly.", args.name),
        )]
    }

    #[prompt(description = "Summarize a piece of text.")]
    fn summarize(&self, Parameters(args): Parameters<SummarizeArgs>) -> Vec<PromptMessage> {
        let style = args.style.unwrap_or_else(|| "brief".into());
        vec![
            PromptMessage::new_text(
                Role::User,
                format!("Summarize the following text ({style}):"),
            ),
            PromptMessage::new_text(Role::User, args.text),
        ]
    }

    #[prompt(
        description = "One message of about `kilobytes` of `kind` (`json`, `text` or\n\
          `markdown`), to try a large prompt."
    )]
    fn long(&self, Parameters(args): Parameters<LongArgs>) -> Vec<PromptMessage> {
        let kilobytes = args
            .kilobytes
            .as_deref()
            .and_then(|kb| kb.trim().parse().ok());
        let bytes = prose_bytes(&ProseArgs { kilobytes });
        let block = match big_block(&args.kind, bytes, &format!("{BIG_PREFIX}long")) {
            Some(block) => block,
            None => ContentBlock::text(format!(
                "unknown kind `{}`: one of {}",
                args.kind,
                BIG_KINDS.join(", ")
            )),
        };
        vec![PromptMessage::new(Role::User, block)]
    }
}

/// Whether `context` is a 2026-07-28 request.
///
/// One is asked for input inside its round trip and hears changes on a
/// subscription stream. An older one does so through requests and notifications
/// of the server's own.
fn is_modern(context: &RequestContext<RoleServer>) -> bool {
    context
        .protocol_version()
        .is_some_and(|version| version.as_str() >= ProtocolVersion::V_2026_07_28.as_str())
}

/// Returns the position of `level` in the protocol's order, `debug` first.
pub(crate) fn level_rank(level: LoggingLevel) -> usize {
    const ORDER: [&str; 8] = [
        "debug",
        "info",
        "notice",
        "warning",
        "error",
        "critical",
        "alert",
        "emergency",
    ];
    serde_json::to_value(level)
        .ok()
        .and_then(|value| {
            value
                .as_str()
                .and_then(|level| ORDER.iter().position(|known| *known == level))
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
