//! The Gateway section.
//!
//! It says whether the gateway runs, where it listens, the access token, and
//! which servers it answers for under which paths.

use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};

use super::Settings;
use super::setting_row::{Standing, choice, note, row};
use super::switch::{Toggle, switch};
use crate::gateway::GatewayStatus;
use crate::state::AppState;
use crate::theme::tokens;
use crate::views::muted;

/// Returns the port input, with its error when the last entry was refused.
fn port_row(sheet: &Settings, cx: &mut Context<Settings>) -> AnyElement {
    let theme = *tokens(cx);
    let mut description = vec![note(cx, "Press Enter to apply.")];
    if let Some(error) = sheet.gateway.port_error {
        description.push(
            div()
                .text_size(px(12.))
                .text_color(theme.err)
                .child(error.to_string())
                .into_any_element(),
        );
    }
    let field = div()
        .w(px(90.))
        .child(
            Input::new(&sheet.gateway.port)
                .id("gateway-port")
                .h(px(26.)),
        )
        .into_any_element();
    row("Port", description, field, cx)
}

/// Returns the access token: its end, and what can be done with it.
fn token_row(sheet: &Settings, cx: &mut Context<Settings>) -> AnyElement {
    let theme = *tokens(cx);
    let hint = sheet.state.read(cx).gateway.token_hint();
    let control = match hint {
        Some(hint) => h_flex()
            .gap(px(16.))
            .child(
                div()
                    .font_family(crate::theme::mono(cx))
                    .text_size(px(12.))
                    .text_color(theme.fg)
                    .child(hint),
            )
            .child(choice(
                "token-copy",
                "Copy",
                Standing::Offered,
                cx,
                |this, _, cx| {
                    let token = this.state.read(cx).gateway.token().map(str::to_owned);
                    if let Some(token) = token {
                        crate::clip::copy(token, "the gateway's access token", cx);
                    }
                },
            ))
            .child(choice(
                "token-regenerate",
                "Regenerate",
                Standing::Offered,
                cx,
                |this, _, cx| {
                    this.state.update(cx, AppState::gateway_regenerate_token);
                },
            ))
            .into_any_element(),
        None => muted(cx, 12., "Made when the gateway first starts").into_any_element(),
    };
    let description = vec![note(
        cx,
        "An agent sends it as a bearer token. Regenerating turns away the agents using the old one.",
    )];
    row("Access token", description, control, cx)
}

/// Returns an address, in the row's description.
fn address(url: String, on: bool, cx: &App) -> AnyElement {
    let theme = *tokens(cx);
    div()
        .truncate()
        .font_family(crate::theme::mono(cx))
        .text_size(px(11.))
        .text_color(if on { theme.fg } else { theme.muted })
        .child(url)
        .into_any_element()
}

/// Returns how "Copy config" stands for an address that answers, or not.
fn copy_standing(answers: bool) -> Standing {
    if answers {
        Standing::Offered
    } else {
        Standing::Unavailable
    }
}

/// Returns the address that is every included server at once, and the config for it.
fn root_row(sheet: &Settings, cx: &mut Context<Settings>) -> AnyElement {
    let (url, any) = {
        let state = sheet.state.read(cx);
        let records = state.server_records();
        let any = state
            .gateway
            .settings
            .plan(&records)
            .iter()
            .any(|(_, included)| included.on);
        (
            format!("http://127.0.0.1:{}/", state.gateway.settings.port),
            any,
        )
    };
    let copied = url.clone();
    let copy = choice(
        "copy-config-root",
        "Copy config",
        copy_standing(any),
        cx,
        move |_, _, cx| {
            let entry = ("coco-mcp".to_owned(), copied.clone());
            let config = mcp_exchange::gateway_config(&[entry]);
            crate::clip::copy(config.text(), "agent config · token left out", cx);
        },
    );
    let description = vec![
        address(url, any, cx),
        note(
            cx,
            "Every server below as one: its tools and prompts are named <server>__<name>.",
        ),
    ];
    row("All servers", description, copy, cx)
}

/// Returns the Gateway row's note: whether it is up, and who is connected.
fn status_note(sheet: &Settings, cx: &App) -> (String, bool) {
    let state = sheet.state.read(cx);
    match &state.gateway.status {
        GatewayStatus::Off => (
            "Agents reach your servers through one local address while this is on.".into(),
            false,
        ),
        GatewayStatus::Starting => ("Starting…".into(), false),
        GatewayStatus::Running(addr) => {
            let agents = state.gateway.agent_count();
            let who = match agents {
                0 => "no agent connected".to_owned(),
                1 => "1 agent connected".to_owned(),
                n => format!("{n} agents connected"),
            };
            (format!("Listening on {addr} · {who}"), false)
        }
        GatewayStatus::Failed(error) => (error.clone(), true),
    }
}

/// Returns the Gateway section.
pub(super) fn gateway_section(
    sheet: &mut Settings,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    let theme = *tokens(cx);
    let on = sheet.state.read(cx).gateway.settings.on;
    let (note, failed) = status_note(sheet, cx);
    let state = sheet.state.clone();
    let switch = switch(
        "gateway",
        "Gateway",
        Toggle::enabled(on),
        cx,
        move |next, _, cx| {
            state.update(cx, |state, cx| state.gateway_set_on(next, cx));
        },
    );
    let status = div()
        .text_size(px(12.))
        .text_color(if failed { theme.err } else { theme.muted })
        .whitespace_normal()
        .child(note)
        .into_any_element();
    let servers = servers_table(sheet, window, cx);
    v_flex()
        .child(row("Gateway", vec![status], switch, cx))
        .child(port_row(sheet, cx))
        .child(token_row(sheet, cx))
        .child(root_row(sheet, cx))
        .child(servers)
        .into_any_element()
}

/// Returns one row per server.
///
/// Its name and address are at the left. Its path, the config to paste into an
/// agent and whether it is included are at the right.
fn servers_table(
    sheet: &mut Settings,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> AnyElement {
    let theme = *tokens(cx);
    let (plan, port, names) = {
        let state = sheet.state.read(cx);
        let records = state.server_records();
        let plan = state.gateway.settings.plan(&records);
        let names: Vec<String> = records.iter().map(|record| record.name.clone()).collect();
        (plan, state.gateway.settings.port, names)
    };
    if plan.is_empty() {
        return div()
            .pt(px(16.))
            .child(muted(cx, 12., "Add a server to answer for it here."))
            .into_any_element();
    }
    let mut rows: Vec<AnyElement> = Vec::new();
    for ((id, included), name) in plan.into_iter().zip(names) {
        let input = sheet.namespace_input(&id, &included.namespace, window, cx);
        let input = Input::new(&input)
            .id(SharedString::from(format!("namespace-{id}")))
            .h(px(26.));
        let url = format!("http://127.0.0.1:{port}/{}", included.namespace);
        let copied = (included.namespace.clone(), url.clone());
        let (state, included_id) = (sheet.state.clone(), id.clone());
        let mut description = vec![address(url, included.on, cx)];
        if let Some((_, error)) = sheet
            .gateway
            .path_error
            .clone()
            .filter(|(key, _)| *key == id)
        {
            description.push(
                div()
                    .text_size(px(12.))
                    .text_color(theme.err)
                    .child(error.to_string())
                    .into_any_element(),
            );
        }
        let control = h_flex()
            .gap(px(16.))
            .child(div().w(px(120.)).child(input))
            .child(choice(
                SharedString::from(format!("copy-config-{id}")),
                "Copy config",
                copy_standing(included.on),
                cx,
                move |_, _, cx| {
                    let config = mcp_exchange::gateway_config(std::slice::from_ref(&copied));
                    crate::clip::copy(config.text(), "agent config · token left out", cx);
                },
            ))
            .child(switch(
                SharedString::from(format!("included-{id}")),
                format!("Include {name}"),
                Toggle::enabled(included.on),
                cx,
                move |next, _, cx| {
                    state.update(cx, |state, cx| {
                        let _ = state.gateway_set_server(&included_id, Some(next), None, cx);
                    });
                },
            ))
            .into_any_element();
        rows.push(row(name, description, control, cx));
    }
    v_flex()
        .pt(px(20.))
        .child(
            div()
                .pb(px(2.))
                .text_size(px(11.))
                .text_color(theme.muted)
                .child("Servers"),
        )
        .children(rows)
        .into_any_element()
}
