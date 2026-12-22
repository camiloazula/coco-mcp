//! What right-clicking a log row offers.
//!
//! A row is one frame of the session. It copies as the payload the drawer
//! shows, or as the whole JSON-RPC message. Something the app sent to an HTTP
//! server also copies as the `curl` that would send it again. A row whose
//! payload was cut keeps only its head, which would not send the same request,
//! so it offers no `curl`.
//!
//! The entries are built from the model when the menu opens. Printing every
//! drawn row's payload on every frame, in case someone right-clicks it, is more
//! than a long log can afford.

use mcp_core::ServerSpec;

use crate::clip::MenuEntry;
use crate::state::{Dir, LogRow};

/// Returns the entries for `row`, logged by the server `spec` describes.
pub(crate) fn row_entries(row: &LogRow, spec: &ServerSpec) -> Vec<MenuEntry> {
    let mut entries = vec![MenuEntry::new(
        "Copy message",
        "message",
        mcp_exchange::pretty(&row.payload),
    )];
    if let Some(message) = row.message() {
        entries.push(MenuEntry::new(
            "Copy as JSON-RPC",
            "message",
            mcp_exchange::pretty(&message),
        ));
        if let (Dir::Out, None, ServerSpec::Http { url, headers, auth }) =
            (row.dir, row.truncated, spec)
        {
            entries.push(MenuEntry::new(
                "Copy as curl",
                "curl command",
                mcp_exchange::curl(mcp_exchange::Curl {
                    url,
                    headers,
                    auth,
                    body: &message,
                }),
            ));
        }
    }
    entries.push(MenuEntry::new(
        "Copy line",
        "line",
        format!(
            "{} {} {} {}",
            row.time,
            row.dir.arrow(),
            row.method,
            row.body
        ),
    ));
    entries
}

#[cfg(test)]
mod tests;
