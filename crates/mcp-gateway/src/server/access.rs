//! Who may use the gateway: this machine, with the access token.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;

use super::responses::rpc_error;
use crate::rpc::INVALID_REQUEST;

/// What an agent must have right to be let in.
pub(super) struct Access {
    pub(super) token: String,
    pub(super) port: u16,
}

impl Access {
    /// Returns the answer that turns an agent away, or `None` to let it in.
    pub(super) fn refusal(&self, headers: &HeaderMap) -> Option<Response> {
        if !self.is_this_machine(headers) {
            return Some(rpc_error(
                StatusCode::FORBIDDEN,
                INVALID_REQUEST,
                "Forbidden: this gateway answers only to this machine",
            ));
        }
        if !self.has_token(headers) {
            let mut response = rpc_error(
                StatusCode::UNAUTHORIZED,
                INVALID_REQUEST,
                "Unauthorized: send the gateway's access token as a bearer token",
            );
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer realm=\"coco-mcp-gateway\""),
            );
            return Some(response);
        }
        None
    }

    /// Whether the request names this machine as its host, and as its origin.
    ///
    /// A page in a browser always names itself in `Origin`; an agent that is
    /// a program usually does not.
    fn is_this_machine(&self, headers: &HeaderMap) -> bool {
        let port = self.port;
        let hosts = [
            format!("127.0.0.1:{port}"),
            format!("localhost:{port}"),
            format!("[::1]:{port}"),
        ];
        let has_host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|given| hosts.iter().any(|host| host.eq_ignore_ascii_case(given)));
        let has_origin = headers.get(header::ORIGIN).is_none_or(|origin| {
            origin.to_str().is_ok_and(|origin| {
                hosts
                    .iter()
                    .any(|host| format!("http://{host}").eq_ignore_ascii_case(origin))
            })
        });
        has_host && has_origin
    }

    /// Whether the request carries the access token.
    fn has_token(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .is_some_and(|token| is_equal(token.as_bytes(), self.token.as_bytes()))
    }
}

/// Whether two byte strings are equal, taking as long either way.
fn is_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |different, (left, right)| different | (left ^ right))
        == 0
}
