//! Which nodes of the window's JSON trees are folded.
//!
//! One set serves every tree, so the log drawer, a tool's schema and a
//! response each keep their own folds under their own prefix. What belongs to
//! a row, a server or a call that is gone is let go: [`Gone`] says what left.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Context};

use super::{Folds, Toggle, TreeScrolls};
use crate::state::Gone;
use crate::views::Workspace;
use crate::views::log::log_list::fold_row;

#[cfg(test)]
mod tests;

/// The folds and the scroll positions of every tree, by the tree's prefix.
#[derive(Debug, Default)]
pub struct TreeFolds {
    /// The folded nodes: a tree's prefix plus the node's path.
    pub collapsed: HashSet<String>,
    /// Bumped on every fold.
    ///
    /// A tree then plans its lines again, and the log drawer's list re-measures
    /// the row whose payload changed height.
    pub(crate) revision: u64,
    /// The scroll position of every tree.
    ///
    /// A tree then keeps its place across renders and takes the wheel while it
    /// can move.
    scrolls: TreeScrolls,
}

impl TreeFolds {
    /// Returns what a tree reads to draw its folds, changed by `toggle`.
    pub(crate) fn with<'a>(&'a self, toggle: &'a Toggle) -> Folds<'a> {
        Folds {
            collapsed: &self.collapsed,
            rev: self.revision,
            toggle,
            scrolls: &self.scrolls,
        }
    }

    /// Folds the node `key` when it is open, and opens it when it is folded.
    fn flip(&mut self, key: String, open: bool) {
        if open {
            self.collapsed.insert(key);
        } else {
            self.collapsed.remove(&key);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Lets go of the folds of rows, a server or calls that are gone.
    pub(crate) fn forget(&mut self, gone: &Gone) {
        retain_live(&mut self.collapsed, gone);
    }
}

impl Workspace {
    /// Returns the toggle callback shared by every JSON tree in the window.
    pub fn collapse_toggle(&self, cx: &Context<Self>) -> Toggle {
        let this = cx.entity();
        Rc::new(move |key: String, open: bool, _window, cx| {
            this.update(cx, |workspace, cx| {
                workspace.tree_folds.flip(key, open);
                cx.notify();
            });
        })
    }

    /// Returns the window's fold sets with `toggle`.
    ///
    /// They are for a tree drawn while nothing else of the workspace is
    /// borrowed mutably.
    pub fn folds<'a>(&'a self, toggle: &'a Toggle) -> Folds<'a> {
        self.tree_folds.with(toggle)
    }

    /// Returns the id of the selected server, to namespace tree keys with.
    ///
    /// Some tree keys are only unique within one server (log row ids, tool
    /// names). Namespaced, folds from one server never apply to another's
    /// payloads, and a deleted server's keys can be found and dropped.
    pub fn server_scope(&self, cx: &Context<Self>) -> String {
        self.state
            .read(cx)
            .server()
            .map_or_else(|| "none".to_owned(), |server| server.record.id.clone())
    }

    /// Returns the tree prefix of the response under the current selection.
    ///
    /// Keyed by the selection rather than by call number, so folds survive a
    /// re-run.
    pub fn response_prefix(&self, cx: &App) -> String {
        match self.state.read(cx).response_key() {
            Some((server, mode, name)) => format!("resp:{server}:{mode:?}:{name}"),
            None => "resp:none".to_owned(),
        }
    }
}

/// Keeps only the keys that do not belong to what `gone` names.
///
/// A key belongs to a server when the server's id sits between colons in it.
/// Every server-scoped prefix spells it so (`log:`, `schema:`, `resp:` and the
/// rest). It belongs to one of its recorded calls when `hist:` or `args:` is
/// followed by the call's id.
///
/// Content trees append letters straight after the id (`s`, `c0`, `m1`), so the
/// id is matched as a prefix. A call id is a fixed-length uuid, so no other
/// call's key starts with it.
fn retain_live(keys: &mut HashSet<String>, gone: &Gone) {
    match gone {
        Gone::LogRows { server_id, before } => keys.retain(|key| {
            !fold_row(key).is_some_and(|(server, id)| server == server_id && id < *before)
        }),
        Gone::Server { id, calls } => {
            let scoped = format!(":{id}:");
            keys.retain(|key| !key.contains(&scoped) && !of_calls(key, calls));
        }
        Gone::Calls { calls } => keys.retain(|key| !of_calls(key, calls)),
    }
}

/// Whether `key` belongs to one of `calls`: `hist:` or `args:` followed by
/// the call's id.
fn of_calls(key: &str, calls: &[String]) -> bool {
    key.strip_prefix("hist:")
        .or_else(|| key.strip_prefix("args:"))
        .is_some_and(|rest| calls.iter().any(|call| rest.starts_with(call.as_str())))
}
