//! The credentials the gateway calls each server with, and its own token.

use std::sync::Arc;

use async_trait::async_trait;
use mcp_auth::SecretStore;
use mcp_core::{AuthRef, ServerSpec};
use mcp_gateway::{Authorizer, Connector, HttpConnector, NoAuth, StdioConnector};
use mcp_store::ServerRecord;

/// Where the access token is kept, in the secret store.
pub(super) const TOKEN_KEY: &str = "gateway-token";

/// A server's bearer token, read from the keyring for each request.
struct KeyringBearer {
    secrets: Arc<dyn SecretStore>,
    key: String,
}

#[async_trait]
impl Authorizer for KeyringBearer {
    async fn authorization(&self) -> Result<Option<String>, String> {
        let (secrets, key) = (self.secrets.clone(), self.key.clone());
        let token = tokio::task::spawn_blocking(move || secrets.get(&key))
            .await
            .map_err(|error| error.to_string())??;
        match token {
            Some(token) => Ok(Some(format!("Bearer {token}"))),
            None => Err("no token is stored for this server; edit it in Coco and enter one".into()),
        }
    }
}

/// A server's OAuth login as the app stored it. The gateway never signs
/// anyone in: without stored credentials it says to do that in the app.
struct StoredOAuth(mcp_auth::StoredToken);

#[async_trait]
impl Authorizer for StoredOAuth {
    async fn authorization(&self) -> Result<Option<String>, String> {
        match self.0.access_token().await {
            Ok(token) => Ok(Some(format!("Bearer {token}"))),
            Err(mcp_auth::Error::MissingSecret(_)) => {
                Err("this server is not signed in: connect it in Coco first".into())
            }
            Err(error) => Err(error.to_string()),
        }
    }
}

/// How to open `record` for an agent, with the credentials it is called with.
pub(super) fn connector(
    record: &ServerRecord,
    secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn Connector>, String> {
    match &record.spec {
        ServerSpec::Stdio {
            command,
            args,
            env,
            cwd,
        } => Ok(Arc::new(StdioConnector {
            command: command.clone(),
            args: args.clone(),
            env: env.clone(),
            cwd: cwd.clone(),
        })),
        ServerSpec::Http { url, headers, auth } => {
            let authorizer: Arc<dyn Authorizer> =
                match auth {
                    AuthRef::None => Arc::new(NoAuth),
                    AuthRef::Bearer { keyring_id } => Arc::new(KeyringBearer {
                        secrets: secrets.clone(),
                        key: keyring_id.clone(),
                    }),
                    AuthRef::OAuth { keyring_id } => Arc::new(StoredOAuth(
                        mcp_auth::StoredToken::new(url, secrets.clone(), keyring_id),
                    )),
                };
            let client = mcp_core::transport::http_client_builder(url)
                .build()
                .map_err(|error| format!("{}: {error}", record.name))?;
            Ok(Arc::new(HttpConnector {
                url: url.clone(),
                headers: headers
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
                authorizer,
                client,
            }))
        }
    }
}

/// The access token: the one in the keyring, or a new one kept there.
pub(super) fn token_from(secrets: &Arc<dyn SecretStore>) -> Result<String, String> {
    if let Some(token) = secrets.get(TOKEN_KEY)? {
        return Ok(token);
    }
    let token = new_token();
    secrets.set(TOKEN_KEY, &token)?;
    Ok(token)
}

/// Returns a new access token, too long to guess.
pub(super) fn new_token() -> String {
    format!(
        "coco_{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
