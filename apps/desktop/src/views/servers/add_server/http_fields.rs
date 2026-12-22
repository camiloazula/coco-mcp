//! The fields of a server reached over HTTP, and how it is signed in to.

use std::collections::BTreeMap;

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use mcp_core::{AuthRef, ServerSpec};

use super::AddServerForm;
use crate::state::AppState;
use crate::views::servers::server_fields::{KeptText, join_pairs, parse_pairs, resolve};

/// Why a save waits: the stored bearer token is still being read.
const READING_TOKEN: &str = "Reading the stored token…";

/// Auth choice for HTTP servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthKind {
    /// No credentials.
    None,
    /// Bearer token kept in the keyring.
    Bearer,
    /// OAuth 2.1 with PKCE; the browser opens on first connect.
    OAuth,
}

/// The inputs, and the edited server's headers as stored.
pub(super) struct HttpFields {
    pub(super) url: Entity<InputState>,
    pub(super) headers: Entity<TextareaState>,
    pub(super) auth: AuthKind,
    pub(super) token: TokenField,
    /// Saved again unchanged while the field's text is.
    headers_kept: Option<KeptText<BTreeMap<String, String>>>,
}

/// The bearer token's input, and what the keyring says of it.
pub(super) struct TokenField {
    pub(super) input: Entity<InputState>,
    /// The edited server's token as stored, once read: the form holds the
    /// saved settings while its field still says this.
    pub(super) stored: Option<String>,
    /// Whether the stored token is still being read from the keyring.
    is_pending: bool,
}

impl HttpFields {
    /// Returns the fields, holding `saved` when it is an HTTP server.
    pub(super) fn new(
        saved: Option<&ServerSpec>,
        window: &mut Window,
        cx: &mut Context<AddServerForm>,
    ) -> Self {
        let stored = match saved {
            Some(ServerSpec::Http { url, headers, auth }) => Some((url, headers, auth)),
            _ => None,
        };
        let address = stored.map(|(url, _, _)| url.clone()).unwrap_or_default();
        let pairs = stored.map(|(_, headers, _)| join_pairs(headers, ':'));
        let headers = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("X-Api-Version: 1")
                .rows(3)
                .default_value(pairs.unwrap_or_default())
        });
        let auth = match stored {
            Some((_, _, AuthRef::Bearer { .. })) => AuthKind::Bearer,
            Some((_, _, AuthRef::OAuth { .. })) => AuthKind::OAuth,
            Some((_, _, AuthRef::None)) | None => AuthKind::None,
        };
        let headers_kept =
            stored.map(|(_, map, _)| KeptText::new(headers.read(cx).value(), map.clone()));
        Self {
            url: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("http://localhost:3000/mcp")
                    .default_value(address)
            }),
            headers,
            auth,
            token: TokenField::new(window, cx),
            headers_kept,
        }
    }

    /// Returns how to reach the server the fields describe, and its token.
    ///
    /// The token is only read here. The model stores it under `keyring_id`
    /// once the server is saved.
    pub(super) fn spec(
        &self,
        keyring_id: impl FnOnce() -> String,
        cx: &App,
    ) -> Result<(ServerSpec, Option<String>), String> {
        let url = self.url.read(cx).value().trim().to_owned();
        if url.is_empty() {
            return Err("URL is required".into());
        }
        let headers = resolve(
            self.headers_kept.as_ref(),
            &self.headers.read(cx).value(),
            |text| parse_pairs(text, ':'),
        )?;
        let (auth, token) = match self.auth {
            AuthKind::None => (AuthRef::None, None),
            AuthKind::Bearer => {
                let token = self.token.typed(cx)?;
                let keyring_id = keyring_id();
                (AuthRef::Bearer { keyring_id }, Some(token))
            }
            AuthKind::OAuth => {
                let keyring_id = keyring_id();
                (AuthRef::OAuth { keyring_id }, None)
            }
        };
        Ok((ServerSpec::Http { url, headers, auth }, token))
    }
}

impl TokenField {
    /// Returns the field, empty until [`AddServerForm::read_token`] fills it.
    fn new(window: &mut Window, cx: &mut Context<AddServerForm>) -> Self {
        Self {
            input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Token (stored in the keyring)")),
            stored: None,
            is_pending: false,
        }
    }

    /// Returns the token in the field, or why a save must wait for one.
    fn typed(&self, cx: &App) -> Result<String, String> {
        let token = self.input.read(cx).value().trim().to_owned();
        if token.is_empty() && self.is_pending {
            return Err(READING_TOKEN.into());
        }
        if token.is_empty() {
            return Err("Token is required for bearer auth".into());
        }
        Ok(token)
    }
}

impl AddServerForm {
    /// Puts the token stored under `key` in its field, once it is read.
    ///
    /// A keyring can block (a locked keychain asks the user), so the token is
    /// read on the blocking pool and filled in when it arrives. A model
    /// without a bridge reads it in place.
    pub(super) fn read_token(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        let state: &AppState = self.state.read(cx);
        let secrets = state.secrets.clone();
        let Some(bridge) = state.bridge.clone() else {
            let token = secrets.get(&key).ok().flatten().unwrap_or_default();
            self.fill_token(token, window, cx);
            return;
        };
        let read = bridge.run_blocking(move || secrets.get(&key));
        self.http.token.is_pending = true;
        cx.spawn_in(window, async move |this, cx| {
            let token = read.await.and_then(Result::ok).flatten();
            let _ = this.update_in(cx, |form, window, cx| {
                form.fill_token(token.unwrap_or_default(), window, cx);
            });
        })
        .detach();
    }

    /// Puts the stored token in its field, unless one was typed meanwhile.
    fn fill_token(&mut self, token: String, window: &mut Window, cx: &mut Context<Self>) {
        // A save refused while the read was out is not refused any more.
        if self.save.error.as_deref() == Some(READING_TOKEN) {
            self.save.error = None;
        }
        let field = &mut self.http.token;
        field.is_pending = false;
        field.stored = Some(token.clone()).filter(|token| !token.is_empty());
        if field.input.read(cx).value().is_empty() {
            field
                .input
                .update(cx, |input, cx| input.set_value(token, window, cx));
        }
        cx.notify();
    }
}
