//! The drawer's text filter: its field in the header.
//!
//! It also finds where a row drawn under it matched, so the row shows why it is
//! there.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, HighlightStyle, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Window, div, px,
};

use crate::actions::FilterLog;
use crate::find::{excerpt, find, near_start};
use crate::state::{Gone, LogFilter, LogRow};
use crate::theme::{Tokens, tokens};
use crate::views::Workspace;

/// Returns the filter's field, and what hands its text to the model as typed.
pub(super) fn search_field(
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> (Entity<InputState>, Subscription) {
    let field = cx.new(|cx| InputState::new(window, cx).placeholder("Filter log"));
    let typed = cx.subscribe_in(
        &field,
        window,
        |this, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                this.state
                    .update(cx, |state, cx| state.set_log_query(text, cx));
            }
        },
    );
    (field, typed)
}

impl Workspace {
    /// Puts the keyboard in the filter's field, showing the drawer first when
    /// it is hidden.
    pub(crate) fn on_filter_log(
        &mut self,
        _: &FilterLog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        self.state.update(cx, |state, cx| {
            if !state.log_view.is_open {
                state.toggle_drawer(cx);
            }
        });
        // Once this turn is over: the palette, when the action came from
        // it, hands the keyboard to the list as it closes.
        let field = self.log_drawer.search.clone();
        window.defer(cx, move |window, cx| {
            field.update(cx, |input, cx| input.focus(window, cx));
        });
    }
}

/// The narrowest window whose header holds the field and the level's note.
///
/// The field is then at its narrowest, the deprecation note of the level is
/// beside it, and the count is the longest.
pub(super) const ROOMY: f32 = 960.;

/// What a row's body cell shows under the text filter, and the match in it.
pub(super) type Marked = (SharedString, Range<usize>);

/// The body cells of the rows drawn under the text filter, by row id.
///
/// A match past the start of the preview is looked for in the whole payload,
/// which is printed for it: once per row and filter, not on every frame.
#[derive(Debug, Default)]
pub(crate) struct Hits {
    server: Option<SharedString>,
    /// The filter the cells were made for, lowercase.
    needle: String,
    /// `None` for a row with the filter in its method or its agent alone.
    bodies: HashMap<u64, Option<Marked>>,
}

impl Hits {
    /// Returns the body cell of `row`, of `server`'s log, under the filter `needle`.
    pub(super) fn body(
        &mut self,
        server: &SharedString,
        needle: &str,
        row: &LogRow,
    ) -> Option<Marked> {
        if needle.is_empty() {
            return None;
        }
        if self.server.as_ref() != Some(server) || self.needle != needle {
            *self = Self {
                server: Some(server.clone()),
                needle: needle.to_owned(),
                bodies: HashMap::new(),
            };
        }
        self.bodies
            .entry(row.row_id)
            .or_insert_with(|| body(row, needle))
            .clone()
    }

    /// Drops the cells of rows, or of a server, that are gone.
    pub(crate) fn forget(&mut self, gone: &Gone) {
        let ours = |id: &str| self.server.as_deref() == Some(id);
        match gone {
            Gone::LogRows { server_id, before } if ours(server_id) => {
                self.bodies.retain(|id, _| id >= before);
            }
            Gone::Server { id, .. } if ours(id) => *self = Self::default(),
            _ => {}
        }
    }
}

/// Returns what the body cell of `row` shows under `needle`.
///
/// It is the preview when the match is near its start, else the payload around
/// its first match.
fn body(row: &LogRow, needle: &str) -> Option<Marked> {
    // The lowercased copy says whether the payload has it at all, before
    // the payload is printed to find where. Without it the row is there
    // for its method or its agent, and the preview's own words (a level, a
    // cut payload's size) are not what was looked for.
    if !row.search.contains(needle) {
        return None;
    }
    let previewed = find(&row.body, needle);
    if let Some(hit) = previewed.as_ref().filter(|hit| near_start(&row.body, hit)) {
        return Some((row.body.clone().into(), hit.clone()));
    }
    let text = row.text();
    if let Some(hit) = find(&text, needle) {
        let (shown, hit) = excerpt(&text, hit);
        return Some((shown.into(), hit));
    }
    previewed.map(|hit| (row.body.clone().into(), hit))
}

/// Returns `text` with `hit` in the accent, the way a selection is filled.
pub(super) fn marked(text: SharedString, hit: Option<Range<usize>>, theme: &Tokens) -> AnyElement {
    let Some(hit) = hit else {
        return text.into_any_element();
    };
    let style = HighlightStyle {
        color: Some(theme.on_accent),
        background_color: Some(theme.accent),
        ..Default::default()
    };
    StyledText::new(text)
        .with_highlights([(hit, style)])
        .into_any_element()
}

/// Returns the filter's field, between the count and the kind filters.
///
/// It gives way to them in a narrow window, and a click in it does not reach
/// the header's toggle.
pub(super) fn field(workspace: &Workspace, cx: &Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    div()
        .id("log-search")
        .w(px(200.))
        .min_w(px(112.))
        .flex_shrink(1.)
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            Input::new(&workspace.log_drawer.search)
                .id("log-filter")
                .xsmall()
                .cleanable(true)
                .prefix(
                    Icon::new(IconName::Search)
                        .with_size(px(12.))
                        .text_color(theme.muted),
                ),
        )
        .into_any_element()
}

/// Returns what the empty drawer says.
///
/// Nothing is logged, or nothing passes the kind filter, the level and the text
/// filter in force.
pub(super) fn empty_text(filter: LogFilter, min_level: Option<&str>, query: &str) -> String {
    if filter == LogFilter::All && min_level.is_none() && query.is_empty() {
        return "No messages yet".to_owned();
    }
    let mut text = match filter {
        LogFilter::All => "No messages".to_owned(),
        filter => format!("No {} messages", filter.label()),
    };
    if let Some(level) = min_level {
        let _ = write!(text, " at {level} or above");
    }
    if !query.is_empty() {
        let _ = write!(text, " matching \"{query}\"");
    }
    text
}

#[cfg(test)]
mod tests;
