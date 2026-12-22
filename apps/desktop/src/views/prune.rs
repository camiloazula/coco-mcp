//! Letting go of what the workspace keeps beside the model once its subject
//! is gone: the folds of log rows that left their server's log, every fold
//! and reveal kept for a deleted server, and those of calls a cleared history
//! let go. The model says what left with [`Gone`].

use std::collections::HashSet;

use crate::state::Gone;
use crate::views::Workspace;
use crate::views::log_list::fold_row;

impl Workspace {
    /// Drop what the workspace kept for rows or a server that are gone.
    pub(crate) fn forget(&mut self, gone: &Gone) {
        retain_live(&mut self.collapsed, gone);
        self.splits.forget(gone);
        self.log_hits.forget(gone);
    }
}

/// Keep only the keys that do not belong to what `gone` names.
///
/// A key belongs to a server when the server's id sits between colons in it,
/// the way every server-scoped prefix spells it (`log:`, `schema:`, `resp:`
/// and the rest), and to one of its recorded calls when `hist:` or `args:` is
/// followed by the call's id. Content trees append letters straight after the
/// id (`s`, `c0`, `m1`), so the id is matched as a prefix; a call id is a
/// fixed-length uuid, so no other call's key starts with it.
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
        .is_some_and(|rest| calls.iter().any(|c| rest.starts_with(c.as_str())))
}

#[cfg(test)]
mod tests;
