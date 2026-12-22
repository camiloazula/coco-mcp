//! Bottom log drawer.
//!
//! Its 28px header is always visible. Its body is 260px when open, or the whole
//! space between the title bar and the status bar when zoomed. Rows: `90 | 20 |
//! 200 | 1fr | 60`, gap 12, height 24, mono 12px.
//!
//! The rows that pass the filter are indexed once per frame; each row drawn is
//! borrowed from the model, and its copy menu is built when it opens.

mod header;
mod level_select;
mod log_line;
mod log_search;

use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Subscription, TestSupportExt as _, Window, div, list, px,
};

use super::log_list::{LogList, LogRows};
use crate::theme::tokens;
use crate::views::Workspace;
use level_select::LevelDropdown;
use log_line::{Drawn, row};
use log_search::search_field;

pub(crate) use header::header;
pub(crate) use log_search::Hits;

/// What the drawer keeps between frames.
pub struct LogDrawer {
    /// The level dropdown.
    pub(crate) level: LevelDropdown,
    /// Scroll and measurement state of the rows.
    pub list: LogList,
    /// The field of the text filter.
    search: Entity<InputState>,
    /// Where the rows drawn under the text filter matched.
    pub(crate) hits: Hits,
}

impl std::fmt::Debug for LogDrawer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogDrawer")
            .field("list", &self.list)
            .finish_non_exhaustive()
    }
}

impl LogDrawer {
    /// Returns an empty drawer, and what hands the model what is chosen in it.
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> (Self, [Subscription; 2]) {
        let (level, chosen) = LevelDropdown::new(window, cx);
        let (search, typed) = search_field(window, cx);
        let drawer = Self {
            level,
            list: LogList::default(),
            search,
            hits: Hits::default(),
        };
        (drawer, [chosen, typed])
    }
}

/// Returns the scrollable body (only rendered when open).
pub(crate) fn body(
    workspace: &mut Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let state = workspace.state.read(cx);
    let server: Option<SharedString> = state.server().map(|server| server.record.id.clone().into());
    workspace
        .log_drawer
        .list
        .sync(LogRows::of(state), workspace.tree_folds.revision);
    if workspace.log_drawer.list.is_empty() {
        let text = if server.is_some() {
            log_search::empty_text(
                state.log_view.filter,
                state.log_view.min_level,
                state.log_query(),
            )
        } else {
            "No server selected".to_owned()
        };
        return v_flex()
            .id("log-body")
            .size_full()
            .bg(theme.sunk)
            .border_t_1()
            .border_color(theme.hair)
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("log-empty")
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(text)
                    .test_support(),
            )
            .into_any_element();
    }
    let list = list(
        workspace.log_drawer.list.state(),
        cx.processor(move |this, index: usize, _window, cx| {
            let state = this.state.read(cx);
            let drawn = server
                .as_ref()
                .zip(this.log_drawer.list.row_at(index))
                .and_then(|(server, log_index)| {
                    Some((
                        server,
                        log_index,
                        state.server()?.log.rows().get(log_index)?,
                    ))
                });
            match drawn {
                Some((server, log_index, log_row)) => {
                    let needle = state.log_needle();
                    let drawn = Drawn {
                        index: log_index,
                        row: log_row,
                        expanded: state.log_view.expanded.contains(&log_row.row_id),
                        with_agent: state.server().is_some_and(|entry| entry.log.has_agents()),
                        needle,
                        body: this.log_drawer.hits.body(server, needle, log_row),
                    };
                    row(drawn, server, this, cx)
                }
                None => div().into_any_element(),
            }
        }),
    )
    .size_full();
    v_flex()
        .id("log-body")
        .size_full()
        .bg(theme.sunk)
        .border_t_1()
        .border_color(theme.hair)
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(12.))
        .child(list)
        .into_any_element()
}
