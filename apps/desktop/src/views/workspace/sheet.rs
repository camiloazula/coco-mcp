//! The sheets over the window, Settings and Export Docs.
//!
//! One sheet is open at a time.

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, DismissEvent, Entity, FocusHandle, Focusable as _,
    Subscription, Window,
};

use super::Workspace;
use crate::views::sheets::{export_docs, settings};

/// The sheet that is open, each kept with what closes it.
#[derive(Default)]
pub(crate) struct OpenSheets {
    settings: Option<(Entity<settings::Settings>, Subscription)>,
    export_docs: Option<(Entity<export_docs::ExportDocs>, Subscription)>,
}

impl OpenSheets {
    /// Returns where the open sheet holds the keyboard.
    pub(super) fn focus_handle(&self, cx: &App) -> Option<FocusHandle> {
        let settings = self
            .settings
            .as_ref()
            .map(|(sheet, _)| sheet.focus_handle(cx));
        settings.or_else(|| {
            let (sheet, _) = self.export_docs.as_ref()?;
            Some(sheet.focus_handle(cx))
        })
    }

    /// Returns the Export Docs sheet, while it is open.
    #[cfg(test)]
    pub(crate) fn export_docs(&self) -> Option<Entity<export_docs::ExportDocs>> {
        self.export_docs.as_ref().map(|(sheet, _)| sheet.clone())
    }

    /// Returns the open sheet, drawn over the window.
    pub(super) fn overlay(&self) -> Option<AnyElement> {
        let settings = self
            .settings
            .as_ref()
            .map(|(sheet, _)| settings::overlay(sheet));
        settings.or_else(|| {
            let (sheet, _) = self.export_docs.as_ref()?;
            Some(export_docs::overlay(sheet))
        })
    }
}

impl Workspace {
    /// Opens the Settings sheet over the window, or keeps the one already open.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_export_docs(window, cx);
        if self.sheets.settings.is_none() {
            let sheet = cx.new(|cx| settings::Settings::new(self.state.clone(), window, cx));
            let sub = cx.subscribe_in(&sheet, window, |this, _, _: &DismissEvent, window, cx| {
                this.close_settings(window, cx);
            });
            self.sheets.settings = Some((sheet, sub));
        }
        if self.palette.is_open {
            self.close_palette(window, cx);
        }
        cx.notify();
    }

    /// Closes the Settings sheet, if it is open, and gives the keyboard back.
    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheets.settings.take().is_some() {
            window.focus(&self.home_focus(cx), cx);
            cx.notify();
        }
    }

    /// Opens the Export Docs sheet for the selected server, or says why it
    /// cannot.
    ///
    /// There is nothing to document before a first connect.
    pub fn open_export_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheets.export_docs.is_none() {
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
            self.sheets.export_docs = Some((sheet, sub));
        }
        if self.palette.is_open {
            self.close_palette(window, cx);
        }
        cx.notify();
    }

    /// Closes the Export Docs sheet, if it is open, and gives the keyboard back.
    pub fn close_export_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheets.export_docs.take().is_some() {
            window.focus(&self.home_focus(cx), cx);
            cx.notify();
        }
    }
}
