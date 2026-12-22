//! Detail pane for a history row.
//!
//! It shows what was sent and the stored result, with `Replay` / `Open in
//! form`.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use mcp_store::{CallKind, CallRecord, CallStatus};

use super::response::Shown;
use super::{response, split};
use crate::state::{AppState, Status};
use crate::theme::tokens;
use crate::views::content::Draw;
use crate::views::json::{Fit, Folds, json_tree_rc};
use crate::views::{
    Workspace, accent_button, detail_header, disabled_control, kbd, mono, muted, tree_section,
};

/// Returns the JSON-RPC method of a call kind.
pub fn method(kind: CallKind) -> &'static str {
    match kind {
        CallKind::Tool => "tools/call",
        CallKind::Resource => "resources/read",
        CallKind::Prompt => "prompts/get",
    }
}

pub(crate) fn when_label(at: time::OffsetDateTime) -> String {
    let local = crate::clock::at(at).to_offset(crate::clock::offset());
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    local.format(&format).unwrap_or_default()
}

/// Draws the pane for the selected call, or `None` when none is selected.
///
/// The record and its result are borrowed from the model, not copied, for
/// as long as the row stays selected.
pub fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    // Both trees are keyed by the call id, so a replay keeps the folds.
    let toggle = workspace.collapse_toggle(cx);
    let state = workspace.state.read(cx);
    let record = state.selected_call()?;
    // Whose call it was, when an agent made it through the gateway.
    let by_agent = record.agent.clone().map(|agent| agent_line(agent, cx));
    let header = header(record, cx);
    let toolbar = toolbar(state, record, cx);

    // A replay shown under this row wins over the stored result.
    let shown = match state.response() {
        Some(live) => Shown::live(live).waiting(state.response_waiting()),
        None => Shown::stored(record),
    };
    let prefix = format!("hist:{}", record.id);
    // Field by field, so the blob cache can be borrowed mutably beside them.
    let folds = workspace.tree_folds.with(&toggle);
    let arguments = arguments(record, &folds, cx);
    let mut draw = Draw {
        folds: &folds,
        decoded: &mut workspace.decoded,
    };
    let open = state.response_open;
    let response = response::render(shown, &prefix, &mut draw, open, cx);
    let key = state.response_key();
    let input = split::InputBody {
        views: vec![arguments.into_any_element()],
        fills: false,
    };
    let panel = split::Panel {
        element: response,
        open,
    };
    Some(
        v_flex()
            .id("detail")
            .size_full()
            .min_h_0()
            .child(header)
            .children(by_agent)
            .child(toolbar)
            .child(split::render(
                workspace,
                key,
                input,
                Some(panel),
                window,
                cx,
            ))
            .into_any_element(),
    )
}

/// Draws the call's name, and what it was, how it went and when.
fn header(record: &CallRecord, cx: &App) -> impl IntoElement {
    let theme = *tokens(cx);
    let status = match record.status {
        CallStatus::Ok => "OK",
        CallStatus::ToolError => "isError",
        CallStatus::Failed => "Failed",
    };
    let elapsed = crate::clock::millis(record.elapsed_ms);
    let facts = format!(
        "{} · {status} · {elapsed} · {}",
        method(record.kind),
        when_label(record.at)
    );
    detail_header(
        mono(cx, 15., record.name.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.fg),
        mono(cx, 11., facts).text_color(theme.muted),
    )
}

/// Draws the line that names the agent whose call it was.
fn agent_line(agent: String, cx: &App) -> impl IntoElement {
    h_flex()
        .id("call-agent")
        .px(px(24.))
        .pb(px(8.))
        .gap(px(6.))
        .text_size(px(12.))
        .child(muted(cx, 12., "called by"))
        .child(div().text_color(tokens(cx).accent).child(agent))
        .test_support()
}

/// Draws what can be done with the call: open, delete and replay it.
fn toolbar(state: &AppState, record: &CallRecord, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    let connected = is_connected(state);
    let has_form = matches!(record.kind, CallKind::Tool | CallKind::Prompt);
    let delete = div()
        .id("delete-call")
        .p(px(2.))
        .text_color(theme.muted)
        .hover(|style| style.text_color(theme.err))
        .cursor_pointer()
        .tooltip(|window, cx| Tooltip::new("Delete this call").build(window, cx))
        .on_click(cx.listener(|this, _, _, cx| {
            this.state.update(cx, AppState::delete_selected_call);
        }))
        .child(Icon::new(IconName::Trash).with_size(px(12.)))
        .test_support();
    h_flex()
        .h(px(36.))
        .flex_none()
        .px(px(24.))
        .justify_between()
        .border_t_1()
        .border_b_1()
        .border_color(theme.hair)
        .child(
            h_flex()
                .gap(px(16.))
                .children(has_form.then(|| open_in_form(connected, cx)))
                .child(delete),
        )
        .child(replay(state, cx))
}

/// Whether the selected server is in session.
fn is_connected(state: &AppState) -> bool {
    state
        .server()
        .is_some_and(|server| server.status == Status::Connected)
}

/// Draws the control that opens the call's arguments in the form.
///
/// The form is the tool's or prompt's, drawn only with a session: without
/// one the pane shows the server's settings, so it says so instead.
fn open_in_form(connected: bool, cx: &Context<Workspace>) -> AnyElement {
    let label = "Open in form";
    if !connected {
        let reason = "Connect to open it in the form";
        return disabled_control(cx, "open-call", label, reason)
            .test_support()
            .into_any_element();
    }
    let theme = *tokens(cx);
    div()
        .id("open-call")
        .text_size(px(12.))
        .text_color(theme.muted)
        .hover(|style| style.text_color(theme.fg))
        .cursor_pointer()
        .on_click(cx.listener(|this, _, window, cx| this.open_call_in_form(window, cx)))
        .child(label)
        .test_support()
        .into_any_element()
}

/// Draws Replay, which needs a session and no request under way.
fn replay(state: &AppState, cx: &Context<Workspace>) -> impl IntoElement {
    let connected = is_connected(state);
    let can_replay = connected && !state.response_pending();
    h_flex()
        .gap(px(10.))
        // Say that a session is missing rather than do nothing.
        .when(!connected, |row| {
            row.child(
                muted(cx, 11., "Connect to replay")
                    .id("replay-why")
                    .test_support(),
            )
        })
        .child(kbd(cx, "⌘⏎"))
        .child(
            accent_button(cx, "Replay", 24.)
                .id("replay")
                .when(!can_replay, |button| button.opacity(0.5).cursor_default())
                .when(can_replay, |button| {
                    button
                        .on_click(cx.listener(|this, _, window, cx| this.perform_call(window, cx)))
                })
                .test_support(),
        )
}

/// Draws the arguments sent.
///
/// They take their rows, so a short call leaves the result the rest of the
/// pane.
fn arguments(record: &CallRecord, folds: &Folds<'_>, cx: &App) -> impl IntoElement {
    let sent = Rc::new(record.args.clone());
    let prefix = format!("args:{}", record.id);
    let tree = json_tree_rc(sent.clone(), folds, &prefix, Fit::Rows, cx);
    let copy_id = SharedString::from(format!("args-copy:{}", record.id));
    v_flex()
        .px(px(24.))
        .py(px(16.))
        .child(tree_section(cx, "ARGUMENTS", copy_id, sent, tree))
}
