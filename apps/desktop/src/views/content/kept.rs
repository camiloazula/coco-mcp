//! What a selected response keeps between frames.
//!
//! A response is drawn on every frame for as long as it is selected. So a blob
//! is decoded once, and a text block parsed and copied once. Each is kept by
//! the id it is drawn under until a frame no longer draws it.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat, SharedString};
use serde_json::Value;

use super::blob::decode;

/// Bytes read from each end of a blob's base64 text.
///
/// They tell it from another of the same length at the same address, without
/// hashing all of it.
const EDGE_BYTES: usize = 64;

/// What a blob decoded to, or why the base64 would not decode.
///
/// It is the image, when its type is one GPUI draws, and the bytes a save
/// writes.
pub(super) type Contents = Result<(Option<Arc<Image>>, Arc<[u8]>), InvalidBase64>;

/// A blob whose text is not base64.
#[derive(Debug, thiserror::Error)]
#[error("invalid base64: {0}")]
pub struct InvalidBase64(#[from] base64::DecodeError);

/// Tells whether a text is still the one it was decoded from.
///
/// It holds the answer the text arrived in, where the text lives, its length,
/// its two ends, and the format it was drawn as. The answer settles it for a
/// response run again. Its new text may land where the old one lived, with the
/// same length and ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    answer: u64,
    at: usize,
    len: usize,
    edges: u64,
    format: Option<ImageFormat>,
}

impl Fingerprint {
    fn of(answer: u64, text: &str, format: Option<ImageFormat>) -> Self {
        let bytes = text.as_bytes();
        let mut hasher = DefaultHasher::new();
        bytes[..bytes.len().min(EDGE_BYTES)].hash(&mut hasher);
        bytes[bytes.len().saturating_sub(EDGE_BYTES)..].hash(&mut hasher);
        Self {
            answer,
            at: bytes.as_ptr() as usize,
            len: bytes.len(),
            edges: hasher.finish(),
            format,
        }
    }
}

struct Blob {
    fingerprint: Fingerprint,
    contents: Contents,
}

/// What reading a text as JSON gave.
#[derive(Clone)]
enum Parsed {
    /// It has not been read yet.
    Unread,
    /// It is not JSON.
    NotJson,
    /// It is this value.
    Json(Rc<Value>),
}

/// A text block, and what drawing it has needed so far.
struct Text {
    fingerprint: Fingerprint,
    /// The text shared with the elements and copy buttons that show it.
    shared: Option<SharedString>,
    /// The text parsed as JSON.
    json: Parsed,
    /// Whether the text is the JSON of the result's structuredContent.
    mirrors: Option<bool>,
}

/// Which value of which answer a tree's `Rc` was cloned from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ValueStamp {
    answer: u64,
    at: usize,
}

/// The decoded blobs and parsed text blocks of the responses on screen, by
/// element id.
///
/// The workspace calls [`Decoded::begin_frame`] before drawing its columns
/// and [`Decoded::end_frame`] after, which drops everything the frame did not
/// draw, so a selection left behind does not keep its images.
#[derive(Default)]
pub struct Decoded {
    blobs: HashMap<String, Blob>,
    texts: HashMap<String, Text>,
    /// Values drawn as trees, each with what it was cloned from.
    ///
    /// Each is cloned once into the `Rc` its tree and copy button share.
    values: HashMap<String, (ValueStamp, Rc<Value>)>,
    drawn: HashSet<String>,
    /// The answer the texts drawn next belong to (`Response::answer`).
    answer: u64,
}

impl std::fmt::Debug for Decoded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The blobs themselves are megabytes of bytes; their count is enough.
        f.debug_struct("Decoded")
            .field("blobs", &self.blobs.len())
            .field("texts", &self.texts.len())
            .finish_non_exhaustive()
    }
}

impl Decoded {
    /// Starts marking what a frame draws.
    pub fn begin_frame(&mut self) {
        self.drawn.clear();
    }

    /// Drops what the frame did not draw.
    pub fn end_frame(&mut self) {
        let drawn = &self.drawn;
        self.blobs.retain(|id, _| drawn.contains(id));
        self.texts.retain(|id, _| drawn.contains(id));
        self.values.retain(|id, _| drawn.contains(id));
    }

    /// Takes the stamp of the answer whose texts are drawn next.
    ///
    /// A text under an id is only kept for the answer it was decoded from.
    pub fn answer(&mut self, answer: u64) {
        self.answer = answer;
    }

    fn mark(&mut self, id: &str) {
        if !self.drawn.contains(id) {
            self.drawn.insert(id.to_owned());
        }
    }

    /// Returns the contents of the blob drawn as `id` from `text`.
    ///
    /// It is decoded again only when `id` last showed a different text.
    pub fn blob(&mut self, id: &str, text: &str, format: Option<ImageFormat>) -> &Contents {
        self.mark(id);
        let fingerprint = Fingerprint::of(self.answer, text, format);
        let blob = match self.blobs.entry(id.to_owned()) {
            Entry::Occupied(mut entry) => {
                if entry.get().fingerprint != fingerprint {
                    entry.insert(Blob {
                        fingerprint,
                        contents: decode(text, format),
                    });
                }
                entry.into_mut()
            }
            Entry::Vacant(entry) => entry.insert(Blob {
                fingerprint,
                contents: decode(text, format),
            }),
        };
        &blob.contents
    }

    /// Returns the entry of the text drawn as `id`.
    ///
    /// It is emptied when `id` last showed a different text.
    fn text(&mut self, id: &str, text: &str) -> &mut Text {
        self.mark(id);
        let fingerprint = Fingerprint::of(self.answer, text, None);
        let fresh = Text {
            fingerprint,
            shared: None,
            json: Parsed::Unread,
            mirrors: None,
        };
        match self.texts.entry(id.to_owned()) {
            Entry::Occupied(mut entry) => {
                if entry.get().fingerprint != fingerprint {
                    entry.insert(fresh);
                }
                entry.into_mut()
            }
            Entry::Vacant(entry) => entry.insert(fresh),
        }
    }

    /// Returns `text`, drawn as `id`, copied once into a string elements can share.
    pub fn shared(&mut self, id: &str, text: &str) -> SharedString {
        self.text(id, text)
            .shared
            .get_or_insert_with(|| SharedString::from(text.to_owned()))
            .clone()
    }

    /// Returns a number that changes when `id` shows another text than it did.
    ///
    /// An element keeping its own copy of the text (a text area) can then tell
    /// without comparing them.
    pub fn stamp(&mut self, id: &str, text: &str) -> u64 {
        let fingerprint = self.text(id, text).fingerprint;
        let mut hasher = DefaultHasher::new();
        (
            fingerprint.answer,
            fingerprint.at,
            fingerprint.len,
            fingerprint.edges,
        )
            .hash(&mut hasher);
        hasher.finish()
    }

    /// Returns `value`, drawn as the tree `id`, cloned once into an `Rc`.
    ///
    /// The clone lasts as long as `id` shows this value of this answer, so the
    /// tree plans it once.
    pub fn value(&mut self, id: &str, value: &Value) -> Rc<Value> {
        self.mark(id);
        let stamp = ValueStamp {
            answer: self.answer,
            at: std::ptr::from_ref(value) as usize,
        };
        match self.values.entry(id.to_owned()) {
            Entry::Occupied(mut entry) => {
                if entry.get().0 != stamp {
                    entry.insert((stamp, Rc::new(value.clone())));
                }
                entry.get().1.clone()
            }
            Entry::Vacant(entry) => entry.insert((stamp, Rc::new(value.clone()))).1.clone(),
        }
    }

    /// Returns `value`, built for this frame and drawn as the tree `id`.
    ///
    /// The one from the frame that first built it is kept while it comes out
    /// the same.
    pub fn owned(&mut self, id: &str, value: Value) -> Rc<Value> {
        self.mark(id);
        let stamp = ValueStamp {
            answer: self.answer,
            at: 0,
        };
        match self.values.entry(id.to_owned()) {
            Entry::Occupied(mut entry) => {
                if entry.get().0 != stamp || *entry.get().1 != value {
                    entry.insert((stamp, Rc::new(value)));
                }
                entry.get().1.clone()
            }
            Entry::Vacant(entry) => entry.insert((stamp, Rc::new(value))).1.clone(),
        }
    }

    /// Returns `text`, drawn as `id`, parsed once as JSON; `None` when it is not.
    pub fn json(&mut self, id: &str, text: &str) -> Option<Rc<Value>> {
        let entry = self.text(id, text);
        if matches!(entry.json, Parsed::Unread) {
            entry.json = serde_json::from_str(text)
                .map_or(Parsed::NotJson, |value| Parsed::Json(Rc::new(value)));
        }
        match &entry.json {
            Parsed::Json(value) => Some(value.clone()),
            Parsed::Unread | Parsed::NotJson => None,
        }
    }

    /// Whether `text`, drawn as `id`, is the JSON of `structured`, compared
    /// once.
    ///
    /// The text lives in the same result as `structured`, so while the text is
    /// unchanged so is the answer.
    pub fn mirrors(&mut self, id: &str, text: &str, structured: &Value) -> bool {
        if let Some(mirrors) = self.text(id, text).mirrors {
            return mirrors;
        }
        let mirrors = self
            .json(id, text)
            .is_some_and(|value| *value == *structured);
        self.text(id, text).mirrors = Some(mirrors);
        mirrors
    }
}

#[cfg(test)]
mod tests;
