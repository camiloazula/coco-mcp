//! An on/off choice as a switch: a pill with a round thumb.
//!
//! Beside it is "on" or "off" in the track's colour, as the reference draws it.

use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Toggled, Window, div, px,
};

use crate::theme::tokens;

/// What a switch shows.
#[derive(Debug, Clone, Copy)]
pub(super) struct Toggle {
    pub(super) on: bool,
    /// Whether it can be changed; one that cannot is drawn dimmed.
    pub(super) enabled: bool,
}

impl Toggle {
    /// Returns a switch that can be changed, showing `on`.
    pub(super) fn enabled(on: bool) -> Self {
        Self { on, enabled: true }
    }
}

/// Draws a switch, named `name` for a screen reader.
///
/// `change` is given the value the person asked for. The model it writes is
/// read back on the next frame, so nothing is kept here. The word beside
/// the track takes the click too.
pub(super) fn switch(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    Toggle { on, enabled }: Toggle,
    cx: &App,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = *tokens(cx);
    let id: ElementId = id.into();
    let change = Rc::new(change);
    let (track_change, word_change) = (change.clone(), change);
    let thumb = div()
        .absolute()
        .top(px(2.))
        .when(on, |element| element.right(px(2.)))
        .when(!on, |element| element.left(px(2.)))
        .size(px(16.))
        .rounded_full()
        .bg(theme.sunk);
    // Dimmed by its track colour, not by the element's opacity: opacity
    // multiplies down the subtree and would show the track through the thumb.
    let track_bg = if on { theme.accent } else { theme.hair };
    let track = div()
        .id(id.clone())
        .relative()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .rounded_full()
        .bg(if enabled {
            track_bg
        } else {
            track_bg.opacity(0.5)
        })
        .role(Role::Switch)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .aria_label(name)
        .when(enabled, |element| {
            element
                .cursor_pointer()
                .on_click(move |_, window, cx| track_change(!on, window, cx))
        })
        .child(thumb)
        .test_support();
    // As wide as "off", so the track stays put at the row's right edge.
    let word = div()
        .id((id, "word"))
        .w(px(22.))
        .text_size(px(13.))
        .text_color(if on { theme.accent } else { theme.muted })
        .when(!enabled, |element| element.opacity(0.5))
        .when(enabled, |element| {
            element
                .cursor_pointer()
                .on_click(move |_, window, cx| word_change(!on, window, cx))
        })
        .child(if on { "on" } else { "off" })
        .test_support();
    h_flex()
        .gap(px(8.))
        .items_center()
        .child(track)
        .child(word)
        .into_any_element()
}
