//! What can go wrong while authorizing a client.

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The secret store failed.
    #[error("secret store: {0}")]
    Secrets(String),
    /// No secret is stored under the keyring id the spec refers to.
    #[error("no secret stored for `{0}`")]
    MissingSecret(String),
    /// The OAuth flow failed.
    #[error("oauth: {0}")]
    OAuth(#[from] rmcp::transport::auth::AuthError),
    /// The user did not finish the browser flow in time.
    #[error("authorization timed out after {0:?}")]
    Timeout(std::time::Duration),
    /// The loopback listener could not start.
    #[error("loopback listener: {0}")]
    Loopback(#[from] std::io::Error),
    /// The HTTP client could not be built.
    #[error("http client: {0}")]
    Http(#[from] reqwest::Error),
}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, Error>;
