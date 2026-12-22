//! Where the keyboard is in the window, and where it goes next.

use gpui_kit::{App, Context, FocusHandle, Window};

use super::Workspace;

/// The parts of the window that can hold the keyboard.
pub(crate) struct Keyboard {
    /// The window itself, so its shortcuts answer while no list is drawn.
    pub(super) window: FocusHandle,
    /// The servers in the sidebar.
    pub(super) servers: FocusHandle,
    /// The middle list.
    pub(super) list: FocusHandle,
    /// The open dialog, which takes the window's keys while open.
    pub(crate) dialog: FocusHandle,
}

impl Keyboard {
    /// Returns a place for each part, none of which holds the keyboard yet.
    pub(super) fn new(cx: &App) -> Self {
        Self {
            window: cx.focus_handle(),
            servers: cx.focus_handle(),
            list: cx.focus_handle(),
            dialog: cx.focus_handle(),
        }
    }
}

impl Workspace {
    /// Returns what holds the keyboard when nothing over the window does.
    ///
    /// It is the list, or the window itself while no list is drawn, so its
    /// shortcuts still answer. No list is drawn with no server yet, or with the
    /// log zoomed over the columns.
    pub(crate) fn home_focus(&self, cx: &App) -> FocusHandle {
        let state = self.state.read(cx);
        if state.servers.is_empty() || (state.log_view.is_open && state.log_view.is_zoomed) {
            self.keyboard.window.clone()
        } else {
            self.keyboard.list.clone()
        }
    }

    /// Moves the keyboard to what is in front, once this frame is over.
    ///
    /// A dialog takes the keyboard while it is open, over a sheet too. It
    /// gives it back to the sheet, or else to the list, when it closes. A
    /// sheet holds the keyboard the same way while it is open.
    pub(super) fn follow_focus(
        &self,
        dialog_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog_focused = self.keyboard.dialog.contains_focused(window, cx);
        let target = if dialog_open {
            (!dialog_focused).then(|| self.keyboard.dialog.clone())
        } else if let Some(sheet) = self.sheets.focus_handle(cx) {
            (!sheet.contains_focused(window, cx)).then_some(sheet)
        } else {
            dialog_focused.then(|| self.home_focus(cx))
        };
        if let Some(target) = target {
            window.defer(cx, move |window, cx| window.focus(&target, cx));
        }
    }
}
