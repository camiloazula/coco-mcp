//! Where every JSON tree keeps its scroll position.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{Pixels, UniformListScrollHandle};

/// The scroll handle of every tree drawn so far, by prefix.
///
/// It also holds where each was last seen. A tree that scrolls inside a
/// scrolling panel takes the wheel while it can still move; the handle is what
/// tells whether it did.
#[derive(Default)]
pub struct TreeScrolls(RefCell<HashMap<String, TreeScroll>>);

impl std::fmt::Debug for TreeScrolls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("TreeScrolls")
            .field(&self.0.borrow().len())
            .finish()
    }
}

#[derive(Clone)]
pub(super) struct TreeScroll {
    pub(super) handle: UniformListScrollHandle,
    /// The position after the last wheel event, clamped to the rows.
    seen: Rc<Cell<Pixels>>,
}

impl TreeScrolls {
    /// Returns the scroll of the tree drawn under `prefix`, made on first sight.
    pub(super) fn of(&self, prefix: &str) -> TreeScroll {
        self.0
            .borrow_mut()
            .entry(prefix.to_owned())
            .or_insert_with(|| TreeScroll {
                handle: UniformListScrollHandle::new(),
                seen: Rc::new(Cell::new(Pixels::ZERO)),
            })
            .clone()
    }
}

impl TreeScroll {
    /// Whether the tree moved on the wheel event being handled.
    ///
    /// Its own scroll listener has run by now, so a position that changed,
    /// clamped to the rows it has, means the wheel was for it. At an end the
    /// raw offset overshoots and clamps back to where it was, and the wheel
    /// goes on to the panel around it.
    pub(super) fn took_the_wheel(&self) -> bool {
        let state = self.handle.0.borrow();
        let Some(size) = state.last_item_size else {
            return false;
        };
        let lowest = (size.item.height - size.contents.height).min(Pixels::ZERO);
        let now = state.base_handle.offset().y.clamp(lowest, Pixels::ZERO);
        let moved = now != self.seen.get();
        self.seen.set(now);
        moved
    }
}
