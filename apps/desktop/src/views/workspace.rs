//! Root view: title bar, three resizable columns, log drawer, status bar.

use gpui_kit::component::input::TextareaState;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable, Subscription, Window};

use crate::actions::{Call, Cancel};
use crate::state::{AppState, Changed, Gone, Screen};
use crate::theme::{self, tokens};
use crate::views::content::kept::Decoded;
use crate::views::detail::split::Splits;
use crate::views::dialogs::palette::Palette;
use crate::views::json::tree_folds::TreeFolds;
use crate::views::log::log_drawer::LogDrawer;
use crate::views::{RequestUi, Selection};
use keyboard::Keyboard;
use list_filter::ListFilter;
use panes::PaneSizes;
use scrolls::ListScrolls;
use sheet::OpenSheets;
use shown_form::ShownForm;

mod answered_actions;
mod keyboard;
mod list_filter;
mod panes;
mod render;
mod scrolls;
mod sheet;
mod shown_form;
mod title_bar;

/// The window's content.
pub struct Workspace {
    /// The model.
    pub state: Entity<AppState>,
    /// Where the keyboard can be.
    pub(crate) keyboard: Keyboard,
    /// The field over the middle list.
    filter: ListFilter,
    /// How wide and high each pane is.
    panes: PaneSizes,
    /// The server form on screen.
    shown_form: ShownForm,
    /// Per-selection entities (form, argument inputs, suggestions).
    pub selection: Selection,
    /// Entities of the server-request dialog, while one is open.
    pub request_ui: Option<RequestUi>,
    /// The command palette.
    pub palette: Palette,
    /// How far the lists are scrolled.
    pub(crate) scrolls: ListScrolls,
    /// Settings or Export Docs, while one is open.
    pub(crate) sheets: OpenSheets,
    /// The log drawer.
    pub log_drawer: LogDrawer,
    /// Folded nodes of every JSON tree in the window.
    pub tree_folds: TreeFolds,
    /// Decoded blobs and parsed text of the responses on screen, dropped
    /// once not drawn.
    pub decoded: Decoded,
    /// Where the separator between input and response sits, per selection.
    pub(crate) splits: Splits,
    /// The diff-banner row whose before/after values are open.
    ///
    /// It is identified by the change itself, so it cannot follow an index onto
    /// another server.
    pub expanded_change: Option<String>,
    /// The Server view's roots editor.
    ///
    /// It holds the server it edits, whether its stored roots were read when it
    /// was filled, and the field.
    pub roots_editor: Option<(String, bool, Entity<TextareaState>)>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workspace")
            .field("filter_mode", &self.filter.mode)
            .finish_non_exhaustive()
    }
}

impl Workspace {
    /// Builds the root view over `state`.
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        sync_theme(state.read(cx).preferences.dark, cx);
        let (filter, filter_typed) = ListFilter::new(window, cx);
        let (log_drawer, [level_chosen, log_typed]) = LogDrawer::new(window, cx);
        let subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe(&state, |this, _, _: &Changed, cx| {
                this.sync_after_change(cx);
            }),
            cx.subscribe(&state, |this, _, gone: &Gone, _| this.forget(gone)),
            filter_typed,
            level_chosen,
            log_typed,
        ];
        let workspace = Self {
            state,
            keyboard: Keyboard::new(cx),
            filter,
            panes: PaneSizes::new(cx),
            shown_form: ShownForm::default(),
            selection: Selection::default(),
            request_ui: None,
            palette: Palette::default(),
            scrolls: ListScrolls::default(),
            sheets: OpenSheets::default(),
            log_drawer,
            tree_folds: TreeFolds::default(),
            decoded: Decoded::default(),
            splits: Splits::default(),
            expanded_change: None,
            roots_editor: None,
            _subscriptions: subscriptions,
        };
        window.focus(&workspace.keyboard.list, cx);
        workspace
    }

    /// Keeps the theme, the menus and the form in step with the model.
    fn sync_after_change(&mut self, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let dark = state.preferences.dark;
        self.scrolls
            .follow(state.selected_server, state.listing.selected);
        let available = crate::menus::Available::of(state);
        self.drop_stale_form(cx);
        crate::menus::refresh(available, cx);
        // Servers added, edited or removed reach a running gateway.
        self.state.update(cx, AppState::gateway_sync);
        sync_theme(dark, cx);
        cx.notify();
    }

    /// Drops what the window kept for rows, a server or calls that are gone.
    fn forget(&mut self, gone: &Gone) {
        self.tree_folds.forget(gone);
        self.splits.forget(gone);
        self.log_drawer.hits.forget(gone);
    }

    /// Shows the add-server form; render creates and focuses it.
    pub fn open_add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(window, cx);
        self.state.update(cx, AppState::show_add_server);
        cx.notify();
    }

    /// Sends the call, or submits the form on screen.
    pub(super) fn on_call(&mut self, _: &Call, window: &mut Window, cx: &mut Context<Self>) {
        // A form on screen, opened or shown for an off server, is what ⌘⏎
        // submits.
        if let Some(form) = &self.shown_form.form {
            form.update(cx, |form, cx| {
                form.submit(cx);
            });
            return;
        }
        self.perform_call(window, cx);
    }

    /// Switches the tool form between `Form` and `Raw`.
    pub fn set_raw(&mut self, raw: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.schema_tab = false;
        if let Some(form) = &self.selection.form {
            form.update(cx, |form, cx| form.set_raw_mode(raw, window, cx));
        }
        cx.notify();
    }

    /// Shows a resource's, template's or prompt's detail again instead of its
    /// declaration.
    pub fn set_detail_tab(&mut self, cx: &mut Context<Self>) {
        self.selection.schema_tab = false;
        cx.notify();
    }

    /// Shows the tool's declared schemas instead of the argument editor.
    pub fn set_schema_tab(&mut self, cx: &mut Context<Self>) {
        self.selection.schema_tab = true;
        cx.notify();
    }

    /// Closes what is in front, one thing at a time.
    pub(super) fn on_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if crate::clip::menu(cx).is_some() {
            crate::clip::close_menu(cx);
            return;
        }
        if self.palette.is_open {
            self.close_palette(window, cx);
            return;
        }
        if self.state.read(cx).confirm.is_some() {
            self.state.update(cx, AppState::cancel_confirm);
            return;
        }
        if self.state.read(cx).current_request().is_some() {
            self.cancel_request(cx);
            return;
        }
        // The drawer is not on this list: it opens and closes only by its
        // own buttons, ⌘J and ⌘⇧J, so reading a log never ends by accident.
        if self.state.read(cx).form.screen == Screen::AddServer {
            self.state.update(cx, AppState::cancel_add_server);
            window.focus(&self.keyboard.list, cx);
        }
    }
}

/// Applies the saved theme before building controls and whenever the preference changes.
fn sync_theme(dark: bool, cx: &mut App) {
    if dark != tokens(cx).dark {
        theme::set_dark(dark, None, cx);
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.keyboard.window.clone()
    }
}
