//! What servers ask of the person, waiting for an answer.

use gpui_kit::Context;
use mcp_core::Root;

use super::AppState;
use crate::features::Feature;

/// A server-initiated request the UI must answer.
#[derive(Debug, Clone)]
pub struct PendingRequest {
    /// Server the request came from.
    pub server_id: String,
    /// Its display name.
    pub server_name: String,
    /// The request and its answer slot.
    pub request: mcp_core::ServerRequest,
}

/// Settings key of the roots offered to server `server_id`.
pub(crate) fn roots_setting(server_id: &str) -> String {
    format!("roots.{server_id}")
}

impl AppState {
    /// The request the dialog shows: the oldest unanswered one.
    pub fn current_request(&self) -> Option<&PendingRequest> {
        self.pending.first()
    }

    /// Deliver `response` to the request at the head of the queue.
    pub fn answer_request(&mut self, response: mcp_core::ServerResponse, cx: &mut Context<Self>) {
        if self.pending.is_empty() {
            return;
        }
        let pending = self.pending.remove(0);
        if let (mcp_core::ServerRequestKind::ListRoots, mcp_core::ServerResponse::Roots(roots)) =
            (&pending.request.kind, &response)
        {
            self.keep_roots(&pending.server_id, roots.clone(), false, cx);
        }
        pending.request.respond(response);
        self.changed(cx);
    }

    /// Remember `roots` as the ones offered to server `server_id` and store
    /// them. With `notify`, a connected server is told they changed, so it
    /// asks again; an answer to its own request needs no such notice.
    pub fn keep_roots(
        &mut self,
        server_id: &str,
        roots: Vec<Root>,
        notify: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.server_by_id_mut(server_id) else {
            return;
        };
        if entry.roots.as_ref() == Some(&roots) {
            return;
        }
        entry.roots = Some(roots.clone());
        let name = entry.record.name.clone();
        // A 2026-07-28 server has no change notice; it gets the roots when it
        // asks during a request.
        if notify
            && entry.features().get(Feature::RootsChanged).is_available()
            && let (Some(session), Some(bridge)) = (entry.session.clone(), self.bridge.clone())
        {
            let told = bridge.run(async move { session.notify_roots_changed().await });
            cx.spawn(async move |_, _| {
                let _ = told.await;
            })
            .detach();
        }
        if let Some(store) = self.store.clone() {
            let key = roots_setting(server_id);
            self.in_background(
                move || {
                    store
                        .set_setting(&key, &roots)
                        .map_err(|error| error.to_string())
                },
                move |state, saved, cx| {
                    let saved = saved.unwrap_or_else(|| Err("roots task failed".into()));
                    if state
                        .note_write(&format!("roots of `{name}` were not saved"), saved)
                        .is_none()
                    {
                        state.changed(cx);
                    }
                },
                cx,
            );
        }
        self.changed(cx);
    }
}
