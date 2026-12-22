//! The resources a session is subscribed to.

use std::collections::{BTreeSet, HashMap};

use gpui_kit::Context;

use super::AppState;
use crate::explain::explain;

/// The resources one session is subscribed to, and what became of them.
#[derive(Debug, Default)]
pub struct Subscriptions {
    /// The URIs subscribed to.
    ///
    /// Private so that every change bumps `rev`.
    uris: BTreeSet<String>,
    /// When each resource last reported a change, as `HH:MM:SS.mmm`.
    updates: HashMap<String, String>,
    /// The last subscribe or unsubscribe the server refused: URI and reason.
    pub error: Option<(String, String)>,
    /// Bumped whenever `uris` changes.
    pub(super) rev: u64,
}

impl Subscriptions {
    /// Whether this session is subscribed to resource `uri`.
    pub fn contains(&self, uri: &str) -> bool {
        self.uris.contains(uri)
    }

    pub(super) fn set(&mut self, uri: String, on: bool) {
        let changed = if on {
            self.uris.insert(uri)
        } else {
            self.uris.remove(&uri)
        };
        if changed {
            self.rev += 1;
        }
    }

    /// Returns when resource `uri` last reported a change.
    pub fn updated_at(&self, uri: &str) -> Option<&str> {
        self.updates.get(uri).map(String::as_str)
    }

    /// Notes that resource `uri` reported a change at `time`.
    pub(super) fn updated(&mut self, uri: String, time: String) {
        self.updates.insert(uri, time);
    }

    /// Forgets everything: a new session has no subscriptions.
    pub(super) fn clear(&mut self) {
        self.uris.clear();
        self.updates.clear();
        self.error = None;
    }
}

impl AppState {
    /// Subscribes to changes of resource `uri`, or ends the subscription it
    /// has.
    ///
    /// The session is the selected server's. A subscribed resource is marked in
    /// the list, and a change the server reports reads it again.
    pub fn toggle_subscription(&mut self, uri: String, cx: &mut Context<Self>) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let Some(entry) = self.server() else {
            return;
        };
        let Some(session) = entry.session.clone() else {
            return;
        };
        let id = entry.record.id.clone();
        let generation = entry.generation;
        let on = !entry.subscriptions.contains(&uri);
        let target = uri.clone();
        let run = bridge.run(async move {
            if on {
                session.subscribe_resource(&target).await
            } else {
                session.unsubscribe_resource(&target).await
            }
        });
        cx.spawn(async move |this, cx| {
            let result = run.await;
            let _ = this.update(cx, |state, cx| {
                let Some(entry) = state
                    .servers
                    .iter_mut()
                    .find(|server| server.record.id == id && server.generation == generation)
                else {
                    return;
                };
                match result {
                    Some(Ok(())) => {
                        entry.subscriptions.error = None;
                        entry.subscriptions.set(uri, on);
                    }
                    Some(Err(error)) => {
                        entry.subscriptions.error =
                            Some((uri, explain(&error, Some(&entry.record.spec))));
                    }
                    None => {
                        entry.subscriptions.error = Some((uri, "subscribe task failed".into()));
                    }
                }
                state.changed(cx);
            });
        })
        .detach();
    }
}
