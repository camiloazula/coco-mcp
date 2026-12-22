//! The sheets over the window, Settings and Export Docs: opening them,
//! closing them, and where the keyboard goes when nothing over the window
//! holds it. One sheet is open at a time.

use gpui_kit::{App, AppContext as _, Context, DismissEvent, FocusHandle, Window};

use super::Workspace;
use crate::views::sheets::{export_docs, settings};

impl Workspace {
    /// Open the Settings sheet over the window, or keep the one already open.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_export_docs(window, cx);
        if self.settings.is_none() {
            let sheet = cx.new(|cx| settings::Settings::new(self.state.clone(), window, cx));
            let sub = cx.subscribe_in(&sheet, window, |this, _, _: &DismissEvent, window, cx| {
                this.close_settings(window, cx);
            });
            self.settings = Some((sheet, sub));
        }
        if self.palette_open {
            self.close_palette(window, cx);
        }
        cx.notify();
    }

    /// Close the Settings sheet, if it is open, and give the keyboard back.
    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            window.focus(&self.home_focus(cx), cx);
            cx.notify();
        }
    }

    /// Open the Export Docs sheet for the selected server, or say why it
    /// cannot: there is nothing to document before a first connect.
    pub fn open_export_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_docs.is_none() {
            let Some(target) = export_docs::Target::of(self.state.read(cx)) else {
                crate::clip::announce_nothing(
                    "No snapshot to document: connect the server first",
                    cx,
                );
                return;
            };
            self.close_settings(window, cx);
            let sheet = cx.new(|cx| export_docs::ExportDocs::new(target, cx));
            let sub = cx.subscribe_in(&sheet, window, |this, _, _: &DismissEvent, window, cx| {
                this.close_export_docs(window, cx);
            });
            self.export_docs = Some((sheet, sub));
        }
        if self.palette_open {
            self.close_palette(window, cx);
        }
        cx.notify();
    }

    /// Close the Export Docs sheet, if it is open, and give the keyboard back.
    pub fn close_export_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_docs.take().is_some() {
            window.focus(&self.home_focus(cx), cx);
            cx.notify();
        }
    }

    /// What holds the keyboard when nothing over the window does: the list,
    /// or the window itself while no list is drawn (no server yet, or the
    /// log zoomed over the columns), so its shortcuts still answer.
    pub(crate) fn home_focus(&self, cx: &App) -> FocusHandle {
        let s = self.state.read(cx);
        if s.servers.is_empty() || (s.log_view.is_open && s.log_view.is_zoomed) {
            self.focus.clone()
        } else {
            self.list_focus.clone()
        }
    }
}
