//! Watching one resource: subscribing to it, and when it last changed.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::theme::tokens;
use crate::views::{Workspace, muted, text_tab};

/// Subscribe or Unsubscribe for the concrete resource `uri`, with when it
/// last changed and why a subscription was refused. Where subscriptions
/// cannot run, the control stays, disabled, and says why.
pub(super) fn subscription(
    ws: &Workspace,
    uri: &str,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    let t = *tokens(cx);
    let (subscribed, updated, refused, cannot) = {
        let state = ws.state.read(cx);
        let server = state.server()?;
        (
            server.subscriptions.contains(uri),
            server.subscriptions.updated_at(uri).map(str::to_owned),
            server
                .subscriptions
                .error
                .clone()
                .filter(|(failed, _)| failed == uri)
                .map(|(_, e)| e),
            server
                .features()
                .get(crate::features::Feature::Subscriptions)
                .reason(),
        )
    };
    let target = uri.to_owned();
    let control = match cannot {
        Some(reason) => crate::views::disabled_control(cx, "subscribe", "Subscribe", reason)
            .test_support()
            .into_any_element(),
        None => text_tab(
            cx,
            if subscribed {
                "Unsubscribe"
            } else {
                "Subscribe"
            },
            false,
        )
        .id("subscribe")
        .text_color(t.accent)
        .on_click(cx.listener(move |ws, _, _, cx| {
            let uri = target.clone();
            ws.state.update(cx, |s, cx| s.toggle_subscription(uri, cx));
        }))
        .test_support()
        .into_any_element(),
    };
    Some(
        h_flex()
            .gap(px(12.))
            .items_center()
            .child(control)
            .children(updated.map(|at| {
                muted(cx, 12., format!("Changed at {at}"))
                    .id("resource-updated")
                    .test_support()
            }))
            .children(refused.map(|e| div().text_size(px(12.)).text_color(t.err).child(e)))
            .into_any_element(),
    )
}
