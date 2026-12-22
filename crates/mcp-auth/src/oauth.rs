//! The OAuth 2.1 authorization flow for one server, on rmcp's
//! `AuthorizationManager`.
//!
//! Stored credentials are reused when present. Otherwise these run once, and
//! the result is saved to the secret store:
//!
//! 1. discovery;
//! 2. registration, or a pre-registered client;
//! 3. PKCE;
//! 4. the browser round trip through the loopback listener;
//! 5. the token exchange.

use std::sync::Arc;
use std::time::Duration;

use rmcp::transport::auth::{
    AuthClient, AuthorizationManager, AuthorizationRequest, AuthorizationSession,
};

use crate::{Error, KeyringCredentialStore, Loopback, Result, SecretStore};

/// Opens the authorization URL for the user.
///
/// A browser in the app, an HTTP client in tests.
pub type Opener = Arc<dyn Fn(String) + Send + Sync>;

/// Knobs for [`authorized_client`].
#[derive(Clone)]
pub struct OAuthOptions {
    /// `client_name` sent during dynamic registration.
    pub client_name: String,
    /// Requested scopes; empty lets rmcp pick from server metadata.
    pub scopes: Vec<String>,
    /// Pre-registered client id, when the user has one.
    pub client_id: Option<String>,
    /// How long to wait for the browser round trip.
    pub timeout: Duration,
    /// `WWW-Authenticate` challenge from a failed connect, when available.
    pub challenge: Option<String>,
    /// How the authorization URL is presented.
    pub open: Opener,
}

impl std::fmt::Debug for OAuthOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthOptions")
            .field("client_name", &self.client_name)
            .field("scopes", &self.scopes)
            .field("client_id", &self.client_id)
            .field("timeout", &self.timeout)
            .field("challenge", &self.challenge)
            .finish_non_exhaustive()
    }
}

impl Default for OAuthOptions {
    fn default() -> Self {
        Self {
            client_name: "Coco MCP".into(),
            scopes: Vec::new(),
            client_id: None,
            timeout: Duration::from_secs(300),
            challenge: None,
            open: browser_opener(),
        }
    }
}

/// Returns an opener that launches the system browser.
pub fn browser_opener() -> Opener {
    Arc::new(|url: String| {
        if let Err(error) = open::that_detached(&url) {
            tracing::error!("cannot open browser for {url}: {error}");
        }
    })
}

/// Returns the same client from stored credentials alone: never a browser,
/// never a prompt.
///
/// For what runs unattended (the gateway), which tells the person to sign in
/// from the app when there are none.
pub async fn stored_client(
    url: &str,
    secrets: Arc<dyn SecretStore>,
    keyring_id: &str,
) -> Result<AuthClient<reqwest::Client>> {
    let http = mcp_core::transport::http_client_builder(url).build()?;
    let mut manager = AuthorizationManager::new(url).await?;
    manager.set_credential_store(KeyringCredentialStore::new(secrets, keyring_id));
    if manager.initialize_from_store().await? {
        Ok(AuthClient::new(http, manager))
    } else {
        Err(Error::MissingSecret(keyring_id.to_owned()))
    }
}

/// A server's access token from its stored login, for what runs unattended.
///
/// It is fetched and refreshed as needed. The login is read from the secret
/// store on first use; [`Error::MissingSecret`] says there is none.
pub struct StoredToken {
    url: String,
    secrets: Arc<dyn SecretStore>,
    keyring_id: String,
    client: tokio::sync::OnceCell<AuthClient<reqwest::Client>>,
}

impl std::fmt::Debug for StoredToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredToken")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl StoredToken {
    /// Returns the login of the server at `url`, kept under `keyring_id`.
    pub fn new(url: &str, secrets: Arc<dyn SecretStore>, keyring_id: &str) -> Self {
        Self {
            url: url.to_owned(),
            secrets,
            keyring_id: keyring_id.to_owned(),
            client: tokio::sync::OnceCell::new(),
        }
    }

    /// Returns a token that is good now.
    pub async fn access_token(&self) -> Result<String> {
        let client = self
            .client
            .get_or_try_init(|| stored_client(&self.url, self.secrets.clone(), &self.keyring_id))
            .await?;
        Ok(client.get_access_token().await?)
    }
}

/// Returns an HTTP client that attaches (and refreshes) the server's token.
///
/// The browser flow runs first when the secret store holds no credentials.
pub async fn authorized_client(
    url: &str,
    secrets: Arc<dyn SecretStore>,
    keyring_id: &str,
    options: &OAuthOptions,
) -> Result<AuthClient<reqwest::Client>> {
    let http = mcp_core::transport::http_client_builder(url).build()?;
    let mut manager = AuthorizationManager::new(url).await?;
    manager.set_credential_store(KeyringCredentialStore::new(secrets, keyring_id));
    if manager.initialize_from_store().await? {
        tracing::debug!("reusing stored credentials for {url}");
        return Ok(AuthClient::new(http, manager));
    }

    let resolution = manager
        .resolve_metadata_from_challenge(options.challenge.as_deref())
        .await?;
    manager.set_metadata(resolution.metadata);

    let listener = Loopback::bind().await?;
    let mut request = AuthorizationRequest::new(listener.redirect_uri.clone())
        .with_client_name(options.client_name.clone())
        .with_scopes(options.scopes.clone());
    if let Some(client_id) = &options.client_id {
        request = request.with_preregistered_client(client_id.clone());
    }
    let session = AuthorizationSession::new(manager, request)
        .await
        .map_err(|(_, error)| Error::OAuth(error))?;
    let auth_url = browser_url(&session.auth_url)?;
    if let Some((_, state)) = auth_url.query_pairs().find(|(key, _)| key == "state") {
        listener.expect_state(state.into_owned());
    }
    (options.open)(session.auth_url.clone());
    let callback = listener.wait(options.timeout).await?;
    session
        .handle_callback_with_issuer(&callback.code, &callback.state, callback.issuer.as_deref())
        .await?;
    Ok(AuthClient::new(http, session.auth_manager))
}

/// Returns the authorization endpoint as a URL a browser may be sent to.
///
/// Only `https`, or `http` on the local machine, is let through. The endpoint
/// comes from metadata the server pointed at, so a `file:` or custom scheme
/// here would launch whatever handles it, not a sign-in page.
fn browser_url(url: &str) -> Result<reqwest::Url> {
    let failed = |message: String| {
        Error::OAuth(rmcp::transport::auth::AuthError::AuthorizationFailed(
            message,
        ))
    };
    let parsed = reqwest::Url::parse(url)
        .map_err(|error| failed(format!("authorization endpoint is not a URL: {error}")))?;
    let local = matches!(
        parsed.host_str(),
        Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
    );
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if local => Ok(parsed),
        scheme => Err(failed(format!(
            "authorization endpoint must be https, not `{scheme}:` ({url})"
        ))),
    }
}

/// Removes stored credentials for a server.
pub fn forget(secrets: &dyn SecretStore, keyring_id: &str) -> Result<()> {
    secrets.delete(keyring_id).map_err(Error::Secrets)
}
