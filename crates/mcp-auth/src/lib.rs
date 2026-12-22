//! Header auth and OAuth 2.1 (PKCE, dynamic client registration) with keyring
//! storage.
//!
//! The protocol work (discovery from a `WWW-Authenticate` challenge,
//! registration, PKCE, token exchange and refresh) is `rmcp`'s `auth` module.
//! This crate adds what an application needs around it:
//!
//! - a secret store backed by the OS keyring;
//! - a loopback redirect listener;
//! - a browser opener;
//! - [`resolve`], which turns an [`AuthRef`] into the transport options
//!   `mcp-core` connects with.
//!
//! UI-free: must never depend on `gpui` or `gpui-kit`.

#![forbid(unsafe_code)]

mod credentials;
mod error;
mod loopback;
mod oauth;
mod parts;
mod secrets;

use std::sync::Arc;

use mcp_core::AuthRef;
use mcp_core::transport::TransportOptions;

pub use credentials::KeyringCredentialStore;
pub use error::{Error, Result, SecretError};
pub use loopback::{Callback, Loopback};
pub use oauth::{
    OAuthOptions, Opener, StoredToken, authorized_client, browser_opener, forget, stored_client,
};
pub use secrets::{KeyringStore, MemoryStore, SecretStore, new_keyring_id};

/// Turns a server's [`AuthRef`] into transport options.
///
/// They hold a bearer header read from the secret store, or an OAuth client
/// with valid credentials. The browser flow runs when there are none.
pub async fn resolve(
    auth: &AuthRef,
    url: &str,
    secrets: Arc<dyn SecretStore>,
    options: &OAuthOptions,
) -> Result<TransportOptions> {
    match auth {
        AuthRef::None => Ok(TransportOptions::default()),
        AuthRef::Bearer { keyring_id } => {
            let token = secrets
                .get(keyring_id)?
                .ok_or_else(|| Error::MissingSecret(keyring_id.clone()))?;
            Ok(TransportOptions {
                bearer_token: Some(token),
                oauth: None,
            })
        }
        AuthRef::OAuth { keyring_id } => {
            let client = authorized_client(url, secrets, keyring_id, options).await?;
            Ok(TransportOptions {
                bearer_token: None,
                oauth: Some(client),
            })
        }
    }
}
