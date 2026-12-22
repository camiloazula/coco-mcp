//! The Protocol menu: the era a server is connected in.

use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{IndexPath, h_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};
use mcp_core::ProtocolMode;

use super::AddServerForm;
use crate::views::muted;

/// A protocol era as a row of the menu.
///
/// It shows the era's name, and beside it what choosing it does. The closed
/// field shows the name alone.
#[derive(Clone)]
pub(super) struct ProtocolChoice(ProtocolMode);

impl SearchableListItem for ProtocolChoice {
    type Value = ProtocolMode;

    fn title(&self) -> SharedString {
        self.0.label().into()
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        h_flex()
            .gap(px(12.))
            .items_baseline()
            .child(
                div()
                    .w(px(56.))
                    .flex_none()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.0.label()),
            )
            .child(muted(cx, 12., protocol_note(self.0)))
    }

    fn value(&self) -> &ProtocolMode {
        &self.0
    }
}

/// Returns what choosing `mode` does, beside its name in the menu.
fn protocol_note(mode: ProtocolMode) -> &'static str {
    match mode {
        ProtocolMode::Legacy => "Initialize handshake, 2025-11-25 or older.",
        ProtocolMode::Auto => "2026-07-28 when the server has it, else the handshake.",
        ProtocolMode::Modern => "2026-07-28 only. Fails on older servers.",
    }
}

/// The menu and what it says.
pub(super) struct ProtocolMenu {
    /// The era the server is connected in; it follows the menu's confirmations.
    pub(super) chosen: ProtocolMode,
    /// The menu's state: the three eras, one selected.
    pub(super) select: Entity<SelectState<SearchableVec<ProtocolChoice>>>,
}

impl ProtocolMenu {
    /// Returns the menu with `chosen` selected.
    pub(super) fn new(
        chosen: ProtocolMode,
        window: &mut Window,
        cx: &mut Context<AddServerForm>,
    ) -> Self {
        let select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(ProtocolMode::ALL.map(ProtocolChoice).to_vec()),
                ProtocolMode::ALL
                    .iter()
                    .position(|mode| *mode == chosen)
                    .map(IndexPath::new),
                window,
                cx,
            )
            .searchable(false)
        });
        cx.subscribe_in(
            &select,
            window,
            |form, _, event: &SelectEvent<SearchableVec<ProtocolChoice>>, _window, cx| {
                let SelectEvent::Confirm(value) = event;
                if let Some(mode) = value {
                    form.protocol.chosen = *mode;
                    cx.notify();
                }
            },
        )
        .detach();
        Self { chosen, select }
    }
}
