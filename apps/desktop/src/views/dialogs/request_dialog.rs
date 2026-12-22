//! Modal for server-initiated requests: `elicitation/create`,
//! `sampling/createMessage` and `roots/list` (the answers are built in
//! `request_answers.rs`).
//!
//! Hand-written overlay rather than gpui-component's `Dialog`: the design's
//! dialog chrome (hairline card, text buttons, accent primary) does not match
//! the component's styling, and the overlay is a few dozen lines.

use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, hsla, px,
};
use mcp_core::{ElicitationMode, ServerRequestKind};

use crate::actions::{DIALOG, DialogAccept};
use crate::features::{DEPRECATED, Feature};
use crate::state::AppState;
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree_rc};
use crate::views::{Workspace, accent_button, mono, muted, tree_section};
use kinds::kind_body;

mod kinds;

/// Tree prefix of the dialog's request payload.
///
/// One dialog is open at a time, so a single key is enough.
pub const REQUEST_TREE: &str = "req:request";

/// The request the dialog asks about, copied out of the model.
struct Question {
    server_name: String,
    kind: ServerRequestKind,
    /// How many more requests wait behind it.
    queued: usize,
    /// Whether the server's revision deprecates what it asks for.
    is_deprecated: bool,
}

/// Returns the request at the head of the queue.
fn question(state: &AppState) -> Option<Question> {
    let head = state.current_request()?;
    // Sampling and roots still work on a 2026-07-28 server, which asks
    // for them inside a request, but the revision deprecates both.
    let feature = match &head.request.kind {
        ServerRequestKind::Sampling(_) => Some(Feature::Sampling),
        ServerRequestKind::ListRoots => Some(Feature::Roots),
        ServerRequestKind::Elicitation { .. } => None,
    };
    let is_deprecated = feature
        .zip(state.server_by_id(&head.server_id))
        .is_some_and(|(feature, server)| server.features().get(feature).is_deprecated());
    Some(Question {
        server_name: head.server_name.clone(),
        kind: head.request.kind.clone(),
        queued: state.pending.len() - 1,
        is_deprecated,
    })
}

/// The dialog's title and the labels of its two answers.
struct Wording {
    title: &'static str,
    accept: &'static str,
    decline: &'static str,
}

/// Returns how a request of `kind` is put to the person answering it.
fn wording(kind: &ServerRequestKind) -> Wording {
    let (title, accept, decline) = match kind {
        ServerRequestKind::Elicitation {
            mode: ElicitationMode::Form { .. },
            ..
        } => ("Elicitation request", "Accept", "Decline"),
        ServerRequestKind::Elicitation { .. } => {
            ("Elicitation request", "Open in browser", "Decline")
        }
        ServerRequestKind::Sampling(_) => ("Sampling request", "Reply", "Reject"),
        ServerRequestKind::ListRoots => ("Roots request", "Send", "Send none"),
    };
    Wording {
        title,
        accept,
        decline,
    }
}

/// Draws the overlay, when a request is waiting.
pub fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    workspace.sync_request_ui(window, cx);
    let theme = *tokens(cx);
    let question = question(workspace.state.read(cx))?;
    let wording = wording(&question.kind);
    let deprecated = question.is_deprecated.then(|| {
        muted(cx, 11., DEPRECATED)
            .id("request-deprecated")
            .test_support()
    });
    let content = v_flex()
        .id("request-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(16.))
        .py(px(12.))
        .gap(px(10.))
        .children(deprecated)
        .child(body(workspace, &question.kind, window, cx));
    let card = v_flex()
        .id("request-dialog")
        .key_context(DIALOG)
        .track_focus(&workspace.keyboard.dialog)
        .on_action(cx.listener(|this, _: &DialogAccept, _, cx| this.accept_request(cx)))
        .w(px(520.))
        .max_h(px(600.))
        .bg(theme.bg)
        .border_1()
        .border_color(theme.hair)
        .rounded(px(3.))
        .child(title_bar(&question, wording.title, cx))
        .child(content)
        .child(answers(&wording, cx))
        .test_support();
    Some(
        div()
            .id("request-overlay")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.5))
            .child(card)
            .into_any_element(),
    )
}

/// Draws the title, with who asks and how many more requests wait.
fn title_bar(question: &Question, title: &'static str, cx: &App) -> impl IntoElement {
    let theme = *tokens(cx);
    let mut meta = format!("{} · {}", question.server_name, question.kind.method());
    if question.queued > 0 {
        meta = format!("{meta} · +{} queued", question.queued);
    }
    h_flex()
        .h(px(36.))
        .flex_none()
        .px(px(16.))
        .justify_between()
        .border_b_1()
        .border_color(theme.hair)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.fg)
                .child(title),
        )
        .child(mono(cx, 11., meta).text_color(theme.muted))
}

/// Draws the ways to answer: cancel, decline and accept.
fn answers(wording: &Wording, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    let text_button = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .text_size(px(12.))
            .text_color(theme.muted)
            .hover(|style| style.text_color(theme.fg))
            .cursor_pointer()
            .child(label)
    };
    h_flex()
        .h(px(44.))
        .flex_none()
        .px(px(16.))
        .gap(px(16.))
        .justify_end()
        .border_t_1()
        .border_color(theme.hair)
        .child(
            text_button("req-cancel", "Cancel")
                .on_click(cx.listener(|this, _, _, cx| this.cancel_request(cx)))
                .test_support(),
        )
        .child(
            text_button("req-decline", wording.decline)
                .on_click(cx.listener(|this, _, _, cx| this.decline_request(cx)))
                .test_support(),
        )
        .child(
            accent_button(cx, wording.accept, 24.)
                .id("req-accept")
                .on_click(cx.listener(|this, _, _, cx| this.accept_request(cx)))
                .test_support(),
        )
}

/// Returns the kind-specific body, followed by the whole request.
///
/// The request is a folded tree, so nothing the server sent is hidden from the
/// person answering it.
fn body(
    workspace: &mut Workspace,
    kind: &ServerRequestKind,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let detail = kind_body(workspace, kind, window, cx);
    let payload = Rc::new(crate::state::server_request_payload(kind));
    let toggle = workspace.collapse_toggle(cx);
    let tree = json_tree_rc(
        payload.clone(),
        &workspace.folds(&toggle),
        REQUEST_TREE,
        Fit::Rows,
        cx,
    );
    v_flex()
        .gap(px(10.))
        .child(detail)
        .child(tree_section(cx, "Request", "req-copy", payload, tree))
        .into_any_element()
}
