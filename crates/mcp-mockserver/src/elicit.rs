//! Asking the client for input, in either protocol era.

use rmcp::model::{
    CallToolResponse, CallToolResult, ContentBlock, InputRequest, InputRequests,
    InputRequiredResult,
};
use rmcp::{Peer, RoleServer};
use serde::Deserialize;

use crate::args::ElicitArgs;

/// The key `elicit` names its input request under.
const ELICIT_KEY: &str = "answer";

/// Form the `elicit` tool asks the client to fill.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ElicitAnswer {
    /// The user's answer.
    pub answer: String,
}
rmcp::elicit_safe!(ElicitAnswer);

pub(crate) fn text_result(text: impl Into<String>) -> CallToolResponse {
    CallToolResult::success(vec![ContentBlock::text(text.into())]).into()
}

/// Returns a result asking for `request` under `key`, carrying `state`.
pub(crate) fn asking(
    key: &str,
    request: serde_json::Value,
    state: Option<String>,
) -> CallToolResponse {
    match serde_json::from_value::<InputRequest>(request) {
        Ok(request) => {
            let requests = InputRequests::from([(key.to_owned(), request)]);
            InputRequiredResult::new(Some(requests), state).into()
        }
        Err(error) => text_result(format!("input request error: {error}")),
    }
}

/// Returns what `elicit` returns to a legacy client, asked with `elicitation/create`.
pub(crate) async fn elicit_over(peer: &Peer<RoleServer>, args: ElicitArgs) -> String {
    let timeout = args.timeout_ms.map(std::time::Duration::from_millis);
    if let Some(url) = args.url {
        let url = match url::Url::parse(&url) {
            Ok(url) => url,
            Err(error) => return format!("elicitation error: {error}"),
        };
        return match peer
            .elicit_url_with_timeout(args.question, url, "mock-url", timeout)
            .await
        {
            Ok(rmcp::model::ElicitationAction::Accept) => "accepted".into(),
            Ok(rmcp::model::ElicitationAction::Decline) => "declined".into(),
            Ok(_) => "cancelled".into(),
            Err(error) if error.to_string().to_ascii_lowercase().contains("time") => {
                "withdrawn".into()
            }
            Err(error) => format!("elicitation error: {error}"),
        };
    }
    match peer
        .elicit_with_timeout::<ElicitAnswer>(args.question, timeout)
        .await
    {
        Ok(Some(answer)) => format!("answer={}", answer.answer),
        Ok(None) => "declined".into(),
        Err(error) if error.to_string().to_ascii_lowercase().contains("time") => "withdrawn".into(),
        // rmcp reports decline/cancel as errors; keep the wire text simple.
        Err(error) if error.to_string().to_ascii_lowercase().contains("declined") => {
            "declined".into()
        }
        Err(error) if error.to_string().to_ascii_lowercase().contains("cancel") => {
            "cancelled".into()
        }
        Err(error) => format!("elicitation error: {error}"),
    }
}

/// Returns what `elicit` returns to a 2026-07-28 client.
///
/// It is the input request, until it has been answered `repeat` times, counted
/// in `requestState`. Then it is the answer, in the words the legacy path uses.
pub(crate) fn elicit_in_rounds(
    responses: Option<rmcp::model::InputResponses>,
    state: Option<String>,
    args: &ElicitArgs,
) -> CallToolResponse {
    let answer = responses
        .as_ref()
        .and_then(|responses| responses.get(ELICIT_KEY));
    let answered = state
        .as_deref()
        .and_then(|text| text.parse::<u32>().ok())
        .unwrap_or(0)
        + u32::from(answer.is_some());
    if let Some(answer) = answer
        && answered >= args.repeat.unwrap_or(1)
    {
        return text_result(elicitation_outcome(answer, args.url.is_some()));
    }
    let params = match &args.url {
        Some(url) => serde_json::json!({
            "mode": "url",
            "message": args.question,
            "url": url,
            "elicitationId": "mock-url",
        }),
        None => serde_json::json!({
            "mode": "form",
            "message": args.question,
            "requestedSchema": {
                "type": "object",
                "properties": {"answer": {"type": "string", "description": "The user's answer."}},
                "required": ["answer"],
            },
        }),
    };
    asking(
        ELICIT_KEY,
        serde_json::json!({"method": "elicitation/create", "params": params}),
        Some(answered.to_string()),
    )
}

/// Returns an elicitation answer in the words the legacy path returns.
fn elicitation_outcome(answer: &serde_json::Value, url: bool) -> String {
    match answer.get("action").and_then(serde_json::Value::as_str) {
        Some("accept") if url => "accepted".into(),
        Some("accept") => match answer
            .pointer("/content/answer")
            .and_then(serde_json::Value::as_str)
        {
            Some(text) => format!("answer={text}"),
            None => "declined".into(),
        },
        Some("decline") => "declined".into(),
        _ => "cancelled".into(),
    }
}
