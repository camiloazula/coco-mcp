//! How far the servers and the middle list are scrolled.

use gpui_kit::{ScrollHandle, ScrollStrategy, UniformListScrollHandle};

/// The scroll state of the two lists, and the selection they last followed.
#[derive(Debug, Clone, Default)]
pub(crate) struct ListScrolls {
    /// Scroll state of the middle list's rows.
    pub(crate) items: UniformListScrollHandle,
    /// Scroll state of the sidebar's server rows.
    pub(crate) servers: ScrollHandle,
    /// The server and item last scrolled into view.
    ///
    /// A selection moved from anywhere (a key, the palette, a history row) is
    /// then followed once.
    followed: (Option<usize>, Option<usize>),
}

impl ListScrolls {
    /// Scrolls a selection that moved into view, whatever moved it.
    pub(super) fn follow(&mut self, server: Option<usize>, item: Option<usize>) {
        if let Some(index) = server
            && server != self.followed.0
        {
            self.servers.scroll_to_item(index);
        }
        if let Some(index) = item
            && (server, item) != self.followed
        {
            self.items.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        self.followed = (server, item);
    }
}
