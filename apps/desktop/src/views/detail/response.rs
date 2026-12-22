//! The response section under a detail.
//!
//! It has a header (method · status · elapsed) and the body `content.rs` draws.

mod response_header;
mod response_labels;

use std::borrow::Cow;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use mcp_store::{CallRecord, CallStatus};
use serde_json::{Map, Value};

use super::recorded_call::method;
use crate::calls::{Response, ResponseStatus, Waiting};
use crate::theme::tokens;
use crate::views::content::{Body, Draw};
use crate::views::json::{Fit, json_tree};
use crate::views::{Workspace, content, muted};
use response_header::response_header;

/// What the response section shows, borrowed from wherever it is kept.
pub(super) struct Shown<'a> {
    method: &'static str,
    raw: Cow<'a, Value>,
    status: ResponseStatus,
    elapsed: Duration,
    /// Where the result breaks the tool's declared output schema.
    issues: Cow<'a, [String]>,
    /// When a request still waiting was sent.
    started: Option<Instant>,
    /// The latest progress it reported, in words.
    progress: Option<String>,
    /// Which answer this is, so text decoded for an earlier one is not reused.
    answer: u64,
}

impl<'a> Shown<'a> {
    /// Returns a response of this session.
    pub(super) fn live(response: &'a Response) -> Self {
        Self {
            method: response.method,
            raw: Cow::Borrowed(&response.raw),
            status: response.status.clone(),
            elapsed: response.elapsed,
            issues: Cow::Borrowed(&response.issues),
            started: None,
            progress: None,
            answer: response.answer,
        }
    }

    /// Shows the running clock and latest progress of `waiting`.
    ///
    /// `waiting` is the request this response waits for, if any.
    pub(super) fn waiting(mut self, waiting: Option<&Waiting>) -> Self {
        if let Some(waiting) = waiting {
            self.started = Some(waiting.started);
            self.progress = waiting.progress.as_ref().map(crate::calls::Progress::label);
        }
        self
    }

    /// Returns a recorded call.
    ///
    /// A record never changes, and its id is in every key it is drawn under.
    pub(super) fn stored(record: &'a CallRecord) -> Self {
        let raw = match &record.result {
            Some(result) => Cow::Borrowed(result),
            None => Cow::Owned(Value::Object(Map::new())),
        };
        Self {
            method: method(record.kind),
            raw,
            status: match record.status {
                CallStatus::Ok => ResponseStatus::Ok,
                CallStatus::ToolError => ResponseStatus::ToolError,
                CallStatus::Failed => {
                    ResponseStatus::Failed(record.error.clone().unwrap_or_else(|| "failed".into()))
                }
            },
            elapsed: Duration::from_millis(record.elapsed_ms),
            issues: Cow::Owned(Vec::new()),
            started: None,
            progress: None,
            answer: 0,
        }
    }

    /// Whether the server sent anything to show or copy.
    fn has_body(&self) -> bool {
        self.raw.as_object().is_some_and(|body| !body.is_empty())
    }
}

/// Draws the response section, its header alone unless it is `open`.
pub(crate) fn render(
    shown: Shown<'_>,
    prefix: &str,
    draw: &mut Draw<'_>,
    open: bool,
    cx: &Context<Workspace>,
) -> AnyElement {
    draw.decoded.answer(shown.answer);
    let header = response_header(&shown, prefix, open, cx);
    let section = v_flex()
        .id("response")
        .border_t_1()
        .border_color(tokens(cx).hair)
        .child(header);
    if !open {
        // Collapsed: the header alone, under the input, which has the rest.
        return section.flex_none().test_support().into_any_element();
    }
    let Body { element, fills } = answer(&shown, prefix, draw, cx);
    // The header stays put; the body scrolls under it, apart from the input
    // above the split. A body that fills (one text area) scrolls inside
    // itself instead, and gets the whole height.
    let column = v_flex()
        .px(px(24.))
        .pb(px(20.))
        .gap(px(12.))
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(12.))
        .line_height(px(19.2))
        .when(fills, |column| column.size_full().min_h_0())
        .children(schema_issues(&shown, cx))
        .child(element);
    section
        .size_full()
        .min_h_0()
        .child(
            div()
                .id("response-body")
                .flex_1()
                .min_h_0()
                .when(!fills, StatefulInteractiveElement::overflow_y_scroll)
                .when(fills, |body| body.flex().flex_col())
                .child(column)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// Draws what came back, or what is known while nothing has.
fn answer(shown: &Shown<'_>, prefix: &str, draw: &mut Draw<'_>, cx: &Context<Workspace>) -> Body {
    let element = match &shown.status {
        ResponseStatus::Pending => v_flex()
            .gap(px(4.))
            .child(muted(cx, 12., "Waiting for the server…"))
            .children(shown.progress.clone().map(|progress| {
                muted(cx, 12., format!("Progress {progress}"))
                    .id("call-progress")
                    .test_support()
            }))
            .into_any_element(),
        ResponseStatus::Cancelled => {
            muted(cx, 12., "Cancelled. The server was told to stop.").into_any_element()
        }
        ResponseStatus::Failed(error) => {
            let detail = shown
                .has_body()
                .then(|| json_tree(&shown.raw, draw.folds, prefix, Fit::Rows, cx));
            v_flex()
                .gap(px(8.))
                .child(
                    div()
                        .id("call-error")
                        .text_size(px(12.))
                        .text_color(tokens(cx).err)
                        .child(error.clone())
                        .test_support(),
                )
                .children(detail)
                .into_any_element()
        }
        ResponseStatus::Ok | ResponseStatus::ToolError => {
            return content::body(shown.method, &shown.raw, prefix, draw, cx);
        }
    };
    Body {
        element,
        fills: false,
    }
}

/// Draws where the result breaks the tool's own schema, above the result.
///
/// Like the form's argument errors: a result the tool's own schema rejects
/// is a finding, not a detail.
fn schema_issues(shown: &Shown<'_>, cx: &App) -> Option<impl IntoElement> {
    (!shown.issues.is_empty()).then(|| {
        v_flex()
            .id("output-issues")
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(tokens(cx).err)
            .child("Checked against the tool's outputSchema:")
            .children(shown.issues.iter().cloned())
            .test_support()
    })
}

#[cfg(test)]
mod tests {
    use super::response_labels::{meta, running_label};
    use super::*;
    use serde_json::json;

    #[test]
    fn the_header_names_the_method_and_the_status() {
        let response = Response {
            method: "tools/call",
            raw: json!({"rows": [1, 2]}),
            status: ResponseStatus::Ok,
            elapsed: Duration::from_millis(4),
            issues: Vec::new(),
            answer: 1,
            refused: None,
        };
        assert_eq!(meta(&Shown::live(&response)), "tools/call · OK");
    }

    #[test]
    fn a_waiting_request_runs_a_clock() {
        assert_eq!(running_label(Duration::from_millis(1250)), "1.2 s");
        assert_eq!(running_label(Duration::ZERO), "0.0 s");
        let response = Response {
            method: "tools/call",
            raw: json!({}),
            status: ResponseStatus::Cancelled,
            elapsed: Duration::ZERO,
            issues: Vec::new(),
            answer: 1,
            refused: None,
        };
        assert_eq!(meta(&Shown::live(&response)), "tools/call · Cancelled");
        let shown = Shown::live(&response).waiting(None);
        assert!(shown.started.is_none() && shown.progress.is_none());
    }

    fn record(id: &str, result: Option<Value>) -> CallRecord {
        CallRecord {
            id: id.into(),
            server_id: "server".into(),
            kind: mcp_store::CallKind::Resource,
            name: "mock://md/readme".into(),
            args: json!("mock://md/readme"),
            result,
            status: CallStatus::Failed,
            error: None,
            elapsed_ms: 12,
            at: time::OffsetDateTime::UNIX_EPOCH,
            agent: None,
        }
    }

    #[test]
    fn a_recorded_call_is_shown_as_it_was_stored() {
        let empty = record("call-1", None);
        let shown = Shown::stored(&empty);
        assert_eq!(shown.method, "resources/read");
        assert_eq!(*shown.raw, json!({}));
        assert_eq!(shown.status, ResponseStatus::Failed("failed".into()));
        assert_eq!(shown.elapsed, Duration::from_millis(12));
        let full = record("call-2", Some(json!({"contents": []})));
        assert_eq!(*Shown::stored(&full).raw, json!({"contents": []}));
    }
}
