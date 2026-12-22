//! The drawer's level dropdown: the lowest level of server message shown.

use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::{AppContext as _, Context, Entity, SharedString, Subscription, Window};

use crate::views::{Workspace, capitalized};

/// The state of the dropdown.
type LevelSelect = SelectState<SearchableVec<SharedString>>;

/// The dropdown's first entry, which shows every level.
const ALL_LEVELS: &str = "all levels";

/// The levels the dropdown offers.
///
/// The protocol has eight; these four are the ones a person switches between
/// while watching a server.
const LEVEL_CHOICES: [&str; 4] = ["debug", "info", "warning", "error"];

/// The dropdown, which follows the model's lowest level.
pub(crate) struct LevelDropdown {
    pub(super) select: Entity<LevelSelect>,
}

impl LevelDropdown {
    /// Returns the dropdown, and what hands the chosen level to the model.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> (Self, Subscription) {
        let labels: Vec<SharedString> = std::iter::once(ALL_LEVELS)
            .chain(LEVEL_CHOICES)
            .map(|label| SharedString::from(capitalized(label)))
            .collect();
        let select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let chosen = cx.subscribe_in(
            &select,
            window,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, _window, cx| {
                let SelectEvent::Confirm(value) = event;
                let level = value.as_ref().and_then(|value| {
                    LEVEL_CHOICES
                        .iter()
                        .copied()
                        .find(|level| level.eq_ignore_ascii_case(value.as_ref()))
                });
                this.state
                    .update(cx, |state, cx| state.choose_log_level(level, cx));
            },
        );
        (Self { select }, chosen)
    }

    /// Shows the model's lowest level, whoever set it; `None` is every level.
    ///
    /// Setting the dropdown's value emits nothing, so this cannot loop.
    pub(crate) fn show(
        &self,
        min_level: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let wanted = capitalized(min_level.unwrap_or(ALL_LEVELS));
        let shown = self
            .select
            .read(cx)
            .selected_value()
            .map(ToString::to_string);
        if shown.as_deref() != Some(wanted.as_str()) {
            let value = SharedString::from(wanted);
            self.select.update(cx, |select, cx| {
                select.set_selected_value(&value, window, cx);
            });
        }
    }
}
