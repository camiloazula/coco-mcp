//! The rows of the form's fields: those every server has, and its transport's.

use gpui_kit::component::input::{Input, InputState, Textarea};
use gpui_kit::component::select::Select;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::{
    Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::views::servers::add_server::AddServerForm;
use crate::views::servers::add_server::http_fields::AuthKind;
use crate::views::text_tab;

/// Draws the name, the transport and the protocol.
pub(super) fn common_rows(form: &AddServerForm, cx: &Context<AddServerForm>) -> Vec<Div> {
    let name = Input::new(&form.name).id("name").h(px(26.));
    let transport = h_flex()
        .gap(px(16.))
        .child(
            text_tab(cx, "Stdio", form.is_stdio)
                .id("transport-stdio")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.is_stdio = true;
                    cx.notify();
                }))
                .test_support(),
        )
        .child(
            text_tab(cx, "HTTP", !form.is_stdio)
                .id("transport-http")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.is_stdio = false;
                    cx.notify();
                }))
                .test_support(),
        );
    // The closed field names the era; the open menu explains each one.
    // Sized like the inputs beside it: their default type and padding,
    // at their 26px height.
    let protocol = div()
        .id("protocol")
        .w(px(160.))
        .child(
            Select::new(&form.protocol.select)
                .h(px(26.))
                .menu_width(px(440.)),
        )
        .test_support();
    vec![
        form.field(cx, "Name", false, name),
        form.field(cx, "Transport", false, transport),
        form.field(cx, "Protocol", false, protocol),
    ]
}

/// Draws the fields of a server run as a process.
pub(super) fn stdio_rows(form: &AddServerForm, cx: &Context<AddServerForm>) -> Vec<Div> {
    let command = mono_input(&form.stdio.command, cx).id("command");
    let folder = mono_input(&form.stdio.cwd, cx).id("cwd");
    let environment = Textarea::new(&form.stdio.env);
    vec![
        form.field(cx, "Command", false, command),
        form.field(cx, "Working directory", false, folder),
        form.field(cx, "Environment", true, environment),
    ]
}

/// Draws the fields of a server reached by URL.
pub(super) fn http_rows(form: &AddServerForm, cx: &Context<AddServerForm>) -> Vec<Div> {
    let url = mono_input(&form.http.url, cx).id("url");
    let mut rows = vec![
        form.field(cx, "URL", false, url),
        form.field(cx, "Headers", true, Textarea::new(&form.http.headers)),
        form.field(cx, "Auth", false, auth_tabs(form, cx)),
    ];
    if form.http.auth == AuthKind::Bearer {
        let token = mono_input(&form.http.token.input, cx)
            .id("token")
            .mask_toggle();
        rows.push(form.field(cx, "Token", false, token));
    }
    rows
}

/// Draws one tab per way to authenticate, the chosen one highlighted.
fn auth_tabs(form: &AddServerForm, cx: &Context<AddServerForm>) -> impl IntoElement {
    let tabs = [
        ("auth-none", "None", AuthKind::None),
        ("auth-bearer", "Bearer", AuthKind::Bearer),
        ("auth-oauth", "OAuth", AuthKind::OAuth),
    ];
    h_flex()
        .gap(px(16.))
        .children(tabs.map(|(id, label, kind)| {
            text_tab(cx, label, form.http.auth == kind)
                .id(id)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.http.auth = kind;
                    cx.notify();
                }))
                .test_support()
        }))
}

/// Builds an input whose text is monospaced: a command, a path, a URL.
fn mono_input(state: &Entity<InputState>, cx: &Context<AddServerForm>) -> Input {
    Input::new(state)
        .h(px(26.))
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(12.))
}
