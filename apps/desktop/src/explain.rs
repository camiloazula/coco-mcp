//! What the window says when something fails.
//!
//! It is one sentence a person can act on, with the detail that matters kept
//! after it. The log drawer shows every error as it came and never goes through
//! here.

use mcp_core::{AuthRef, Error, ServerSpec};

/// Returns `error` as a sentence for the pane it is shown in.
///
/// `spec` is the server the failure came from, when known. It names the address
/// that could not be reached and the kind of credential the server refused.
pub fn explain(error: &Error, spec: Option<&ServerSpec>) -> String {
    match error {
        Error::InvalidSpec(what) => sentence(format!("The server settings are not valid: {what}")),
        Error::Transport(detail) => {
            let detail = tidy(detail);
            sentence(match spec {
                Some(ServerSpec::Http { url, .. }) => {
                    format!("Could not reach the server at {url}: {detail}")
                }
                Some(ServerSpec::Stdio { command, .. }) => {
                    format!("The server process `{command}` did not answer: {detail}")
                }
                None => format!("Could not reach the server: {detail}"),
            })
        }
        Error::Initialize(detail) => sentence(format!(
            "The server did not complete the handshake: {}",
            tidy(detail)
        )),
        Error::Server { code, message, .. } => {
            sentence(format!("{} (server error {code})", message.trim()))
        }
        Error::Timeout(after) => sentence(format!("The server did not answer within {after:?}")),
        Error::Closed => "The connection was closed.".to_owned(),
        Error::Cancelled => "The request was cancelled.".to_owned(),
        Error::AuthRequired { .. } => match spec {
            Some(ServerSpec::Http {
                auth: AuthRef::Bearer { .. },
                ..
            }) => "The server refused the token. Update it in the server settings.",
            Some(ServerSpec::Http {
                auth: AuthRef::OAuth { .. },
                ..
            }) => "The server refused the login.",
            _ => {
                "The server needs credentials. Add a token or authorization in the server settings."
            }
        }
        .to_owned(),
        Error::Credentials(detail) => sentence(match spec {
            Some(ServerSpec::Http {
                auth: AuthRef::OAuth { .. },
                ..
            }) => format!("The sign-in did not complete: {}", tidy(detail)),
            _ => format!("The credentials could not be read: {}", tidy(detail)),
        }),
        Error::InvalidArguments(what) => {
            sentence(format!("The arguments were not accepted: {what}"))
        }
        Error::Refused(what) => sentence(format!("Turned down: {what}")),
        Error::InputRounds(rounds) => {
            format!("The server still asked for input after {rounds} rounds.")
        }
        Error::Json(error) => sentence(format!("The answer could not be read: {error}")),
    }
}

/// Returns a transport's own account of a session that failed, as a sentence.
///
/// It is what [`explain`] keeps of a transport error's detail.
pub fn detail(text: &str) -> String {
    sentence(tidy(text))
}

/// Returns `text` as a sentence: a capital first, one full stop last.
///
/// Transports word their failures mid-sentence ("the server stopped answering:
/// …").
fn sentence(text: String) -> String {
    let text = text.trim().trim_end_matches('.');
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Returns a transport's error text without its Rust type paths and framing.
///
/// The type paths are in brackets. For example, `Send message error Transport
/// [a::B<c::D>] error: Auth required, when send initialize request` reads as
/// `Auth required, when send initialize request`.
fn tidy(detail: &str) -> String {
    let mut out = String::with_capacity(detail.len());
    let mut rest = detail;
    while let Some(open) = rest.find('[') {
        let Some(len) = bracketed(&rest[open..]) else {
            break;
        };
        out.push_str(&rest[..open]);
        if !is_type_path(&rest[open + 1..open + len - 1]) {
            out.push_str(&rest[open..open + len]);
        }
        rest = &rest[open + len..];
    }
    out.push_str(rest);
    let words: Vec<&str> = out.split_whitespace().collect();
    let text = words.join(" ");
    let mut text = text.as_str();
    for noise in [
        "Send message error Transport error: ",
        "Transport error: ",
        "Client error: ",
    ] {
        if let Some(rest) = text.strip_prefix(noise) {
            text = rest;
        }
    }
    text.to_owned()
}

/// Returns the length of the bracketed span `text` starts with.
///
/// It includes the brackets, and those nested in it. `None` when the span is
/// not closed.
fn bracketed(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, character) in text.char_indices() {
        match character {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `inner` is a Rust type path, as rmcp names a transport.
///
/// `mcp_core::transport::TracedTransport<…>` is one. An IPv6 address such as
/// `::1` is only hex digits, colons and dots, and stays.
fn is_type_path(inner: &str) -> bool {
    inner.contains("::")
        && !inner
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == ':' || character == '.')
}

#[cfg(test)]
mod tests;
