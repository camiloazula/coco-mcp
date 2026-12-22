//! What is typed in the Gateway section, and why it was refused.

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use super::Settings;
use crate::gateway::MIN_PORT;

/// The fields of the section, each applied with Enter.
pub(super) struct GatewayFields {
    /// The port being typed.
    pub(super) port: Entity<InputState>,
    pub(super) port_error: Option<String>,
    /// The path being typed for each server, by id, made as they are shown.
    paths: HashMap<String, Entity<InputState>>,
    /// A path that was refused, and for which server.
    pub(super) path_error: Option<(String, String)>,
    typing: Vec<Subscription>,
}

impl GatewayFields {
    /// Returns the fields, with `port` in the port's.
    pub(super) fn new(port: u16, window: &mut Window, cx: &mut Context<Settings>) -> Self {
        let port = cx.new(|cx| InputState::new(window, cx).default_value(port.to_string()));
        let entered = cx.subscribe_in(&port, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.apply_port(cx);
            }
        });
        Self {
            port,
            port_error: None,
            paths: HashMap::new(),
            path_error: None,
            typing: vec![entered],
        }
    }
}

impl Settings {
    /// The input for server `id`'s path, made on first use.
    pub(super) fn namespace_input(
        &mut self,
        id: &str,
        namespace: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(input) = self.gateway.paths.get(id) {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(namespace.to_owned()));
        let key = id.to_owned();
        self.gateway.typing.push(cx.subscribe_in(
            &input,
            window,
            move |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let wanted = input.read(cx).value().trim().to_owned();
                    this.apply_namespace(&key, &wanted, cx);
                }
            },
        ));
        self.gateway.paths.insert(id.to_owned(), input.clone());
        input
    }

    fn apply_namespace(&mut self, id: &str, wanted: &str, cx: &mut Context<Self>) {
        let result = self.state.update(cx, |state, cx| {
            state.gateway_set_server(id, None, Some(wanted), cx)
        });
        self.gateway.path_error = result.err().map(|error| (id.to_owned(), error));
        cx.notify();
    }

    /// Apply the port typed in its input.
    pub(super) fn apply_port(&mut self, cx: &mut Context<Self>) {
        let typed = self.gateway.port.read(cx).value().trim().to_owned();
        let result = match typed.parse::<u16>() {
            Ok(port) => self
                .state
                .update(cx, |state, cx| state.gateway_set_port(port, cx)),
            Err(_) => Err(format!("a port is a number from {MIN_PORT} to 65535")),
        };
        self.gateway.port_error = result.err();
        cx.notify();
    }
}
