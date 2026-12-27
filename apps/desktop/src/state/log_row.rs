//! One row of a server's log.

use std::sync::Arc;

use serde_json::Value;

use super::size_and_time::{size_label, time_label};

/// Direction column of a log row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// Client to server (`→`).
    Out,
    /// Server to client (`←`).
    In,
    /// Notification or note (`·`).
    Note,
}

impl Dir {
    /// Returns the glyph of the arrow column, which a copied line repeats.
    pub fn arrow(self) -> &'static str {
        match self {
            Self::Out => "→",
            Self::In => "←",
            Self::Note => "·",
        }
    }
}

/// One row of the log drawer.
#[derive(Debug, Clone)]
pub struct LogRow {
    /// When the event was observed.
    ///
    /// Kept alongside `time` because the drawer shows a local clock while an
    /// export writes RFC 3339.
    pub at: time::OffsetDateTime,
    /// `HH:MM:SS.mmm`.
    pub time: String,
    /// Arrow column.
    pub dir: Dir,
    /// Method or label.
    pub method: String,
    /// One-line body preview.
    pub body: String,
    /// Size of the payload the event carried, `212 B` / `2.1 KB`.
    pub size: String,
    /// Full payload for the expanded view.
    ///
    /// One over [`LOG_PAYLOAD_LIMIT`] is replaced by the marker that stands in
    /// for it.
    pub payload: Arc<Value>,
    /// Which JSON-RPC frame the row is, for rebuilding the wire message.
    ///
    /// `None` for a row that was never one (stderr, a state change).
    pub frame: Option<mcp_exchange::Frame>,
    /// The frame's JSON-RPC id, when it had one.
    pub id: Option<Value>,
    /// Whether this row is an error.
    ///
    /// It is one for a JSON-RPC error, a failure, or a server log message at
    /// `error` or above.
    pub is_error: bool,
    /// The level of a server log message (`notifications/message`).
    pub level: Option<String>,
    /// Whether this row marks where a new session starts.
    ///
    /// The rows before it belong to the connection that ended.
    pub session_break: bool,
    /// Compact bytes of the payload the event carried, when some were left out.
    ///
    /// The payload was then over [`LOG_PAYLOAD_LIMIT`], and `payload` keeps
    /// only its head.
    pub truncated: Option<usize>,
    /// Serialized bytes of what the row keeps.
    ///
    /// They are its payload or marker as compact JSON, its body and its method,
    /// counted against [`LOG_BYTE_BUDGET`](crate::state::LOG_BYTE_BUDGET). The
    /// parsed payload can take a few times that.
    pub(crate) bytes: usize,
    /// The agent whose traffic through the gateway this row is.
    ///
    /// It is the name the agent gave; `None` for what Coco itself sent and
    /// heard.
    pub agent: Option<String>,
    /// The row's [`Self::text`] lowercased, for the drawer's text filter.
    ///
    /// It is built once with the row ([`crate::find::lower`]), so a keystroke
    /// costs one pass over strings already made. Not counted in `bytes`.
    pub(crate) search: Arc<str>,
    /// Exact compact JSON of a discovery reply, including object key order.
    listing: Option<Arc<str>>,
    /// The row's id in its server's log (not the JSON-RPC `id`).
    ///
    /// It is handed out in order by
    /// [`ServerLog::push`](crate::state::ServerLog::push). An index shifts when
    /// older rows leave; this does not. So folds, list measurements, the copy
    /// menu and the expanded row key on it.
    pub row_id: u64,
}

impl LogRow {
    /// Returns a row carrying `payload`, printed once for both its size and its
    /// body.
    ///
    /// A payload over [`LOG_PAYLOAD_LIMIT`] is replaced by a marker holding its
    /// head and its original size. The row, its copy menu and a log export then
    /// all say what was left out.
    pub(crate) fn new(
        at: time::OffsetDateTime,
        dir: Dir,
        method: String,
        payload: Value,
        is_error: bool,
    ) -> Self {
        let (head, total) = mcp_exchange::json_head(&payload, LOG_PAYLOAD_LIMIT);
        let body = preview(&payload, &head);
        let search = match &payload {
            Value::Null => String::new(),
            Value::String(text) if total <= LOG_PAYLOAD_LIMIT => crate::find::lower(text),
            _ => crate::find::lower(&head),
        };
        let (payload, body, kept, truncated) = if total > LOG_PAYLOAD_LIMIT {
            let note = format!(
                "{} payload, first {} kept",
                size_label(total),
                size_label(head.len())
            );
            let body = format!("truncated {} · {body}", size_label(total));
            let kept = head.len() + note.len();
            let marker = serde_json::json!({
                "truncated": note,
                "originalBytes": total,
                "head": head,
            });
            (marker, body, kept, Some(total))
        } else {
            (payload, body, total, None)
        };
        let listing = (dir == Dir::In
            && payload.is_object()
            && truncated.is_none()
            && matches!(
                method.as_str(),
                "initialize"
                    | "tools/list"
                    | "prompts/list"
                    | "resources/list"
                    | "resources/templates/list"
            ))
        .then(|| Arc::from(head));
        let bytes = kept + body.len() + method.len();
        Self {
            at,
            time: time_label(at),
            dir,
            method,
            body,
            size: size_label(total),
            payload: Arc::new(payload),
            frame: None,
            id: None,
            is_error,
            level: None,
            session_break: false,
            truncated,
            bytes,
            agent: None,
            search: Arc::from(search),
            listing,
            row_id: 0,
        }
    }

    /// Shares identical discovery replies while keeping each row's own frame and id.
    pub(super) fn share_listing(&mut self, rows: &[Self]) {
        let Some(listing) = self.listing.as_ref() else {
            return;
        };
        // Look back only through a short handshake, even in a full log.
        // Value equality alone would silently reorder a server's object keys.
        if let Some(previous) = rows
            .iter()
            .rev()
            .take(32)
            .find(|row| row.method == self.method && row.listing.as_ref() == Some(listing))
        {
            self.payload.clone_from(&previous.payload);
            self.search.clone_from(&previous.search);
            self.listing.clone_from(&previous.listing);
        }
    }

    /// Returns the payload as the text filter reads it, in its own case.
    ///
    /// - A string is its own text.
    /// - A payload over [`LOG_PAYLOAD_LIMIT`] is its kept head.
    /// - Anything else is the compact JSON the row's preview starts.
    pub(crate) fn text(&self) -> std::borrow::Cow<'_, str> {
        use std::borrow::Cow;
        if let Some(listing) = &self.listing {
            return Cow::Borrowed(listing);
        }
        match self.payload.as_ref() {
            marker if self.truncated.is_some() => {
                Cow::Borrowed(marker["head"].as_str().unwrap_or_default())
            }
            Value::Null => Cow::Borrowed(""),
            Value::String(text) => Cow::Borrowed(text),
            other => Cow::Owned(mcp_exchange::json_head(other, LOG_PAYLOAD_LIMIT).0),
        }
    }

    /// Whether the row has the text filter `needle`, lowercase, in it.
    ///
    /// It is looked for in the row's method, its agent's name and its payload,
    /// whatever their case.
    pub(crate) fn matches(&self, needle: &str) -> bool {
        let named = |text: &str| crate::find::find(text, needle).is_some();
        named(&self.method)
            || self.agent.as_deref().is_some_and(named)
            || self.search.contains(needle)
    }

    /// Returns the separator a reconnect leaves between the previous session's
    /// rows and the new ones.
    ///
    /// It is a note, so an export writes it as one.
    pub fn session_break(at: time::OffsetDateTime) -> Self {
        let payload =
            Value::String("new session · earlier rows are from the previous connection".into());
        Self {
            session_break: true,
            ..Self::new(at, Dir::Note, "session".into(), payload, false)
        }
    }

    /// Returns the message as it went over the wire, for a row that was one.
    pub fn message(&self) -> Option<Value> {
        Some(mcp_exchange::wire_message(
            self.frame?,
            self.id.as_ref(),
            &self.method,
            &self.payload,
        ))
    }
}

/// Payload bytes one log row keeps.
///
/// A row is for reading a message's shape, and a call's whole result stays in
/// its response pane.
pub const LOG_PAYLOAD_LIMIT: usize = 64 * 1024;

/// Returns the one-line body of a row.
///
/// It is a string payload's own text. For anything else it is the compact JSON
/// `head` already printed for it.
fn preview(value: &Value, head: &str) -> String {
    let text = match value {
        Value::Null => "",
        Value::String(text) => text.as_str(),
        _ => head,
    };
    let mut out: String = text.chars().take(200).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}
