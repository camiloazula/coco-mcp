//! The form's buttons, what saving said beside them, and the last failure.

use gpui_kit::component::h_flex;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::theme::tokens;
use crate::views::servers::add_server::AddServerForm;
use crate::views::servers::add_server::heading::Server;
use crate::views::{accent_button, kbd, muted};

/// Why Authorize waits while the fields differ from the saved settings.
const UNSAVED_AUTHORIZE: &str =
    "Connect saves the changes first; Authorize signs in with the saved settings";

/// Draws the button that saves and connects, labelled `action`.
///
/// Authorize comes before it for a server that refused its OAuth sign-in.
pub(super) fn connect_row(
    form: &AddServerForm,
    server: Server,
    action: &'static str,
    cx: &Context<AddServerForm>,
) -> impl IntoElement {
    let theme = *tokens(cx);
    let reauthorizes = server == (Server::Refused { oauth: true });
    let as_saved = reauthorizes && form.unchanged(cx);
    let error = form.save.error.as_ref().map(ToString::to_string);
    let is_connecting = error.is_none() && server == Server::Connecting;
    let buttons = h_flex()
        .gap(px(10.))
        .pt(px(6.))
        .when(reauthorizes, |row| {
            row.child(authorize_button(as_saved, cx))
        })
        .child(
            accent_button(cx, action, 26.)
                .when(as_saved, |button| {
                    button.bg(theme.sunk).text_color(theme.fg)
                })
                .id("connect")
                .aria_label(action)
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                .test_support(),
        )
        .child(kbd(cx, "⌘⏎"))
        .children(error.map(|error| {
            div()
                .id("form-error")
                .text_size(px(12.))
                .text_color(theme.err)
                .child(error)
                .test_support()
        }))
        .when(is_connecting, |row| {
            row.child(
                muted(cx, 12., "Connecting…")
                    .id("form-connecting")
                    .test_support(),
            )
        });
    under_fields(buttons)
}

/// Draws Authorize, which signs in with the saved settings.
///
/// With changes in the fields it waits for Connect to save them, rather
/// than dropping them.
fn authorize_button(as_saved: bool, cx: &Context<AddServerForm>) -> AnyElement {
    let button = accent_button(cx, "Authorize", 26.)
        .id("authorize")
        .aria_label("Authorize");
    let button = if as_saved {
        button.on_click(cx.listener(|this, _, _, cx| {
            if let Some(index) = this.edited(cx) {
                this.state
                    .update(cx, |state, cx| state.authorize(index, cx));
            }
        }))
    } else {
        button
            .opacity(0.5)
            .cursor_default()
            .tooltip(|window, cx| Tooltip::new(UNSAVED_AUTHORIZE).build(window, cx))
            .on_click(|_, _, cx| crate::clip::announce_nothing(UNSAVED_AUTHORIZE, cx))
    };
    button.test_support().into_any_element()
}

/// Draws the failure of the last connect, wrapped to the form's width.
pub(super) fn connect_error(text: String, cx: &App) -> impl IntoElement {
    under_fields(
        div()
            .id("connect-error")
            .flex_1()
            .min_w_0()
            .text_size(px(12.))
            .text_color(tokens(cx).err)
            .whitespace_normal()
            .child(text)
            .test_support(),
    )
}

/// Draws `content` in line with the fields, past the column of their labels.
fn under_fields(content: impl IntoElement) -> impl IntoElement {
    h_flex()
        .gap(px(16.))
        .child(div().w(px(140.)).flex_none())
        .child(content)
}
