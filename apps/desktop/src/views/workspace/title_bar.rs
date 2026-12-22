//! The 36px title bar.
//!
//! The name is centred, and the way into Settings is at the right, where the
//! platform's own controls are not.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, TitleBar, h_flex};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use super::Workspace;
use crate::theme::tokens;

/// The width the platform keeps at the left of the bar, for its traffic lights.
///
/// It is gpui-component's own padding. The right slot repeats it, so the name
/// stays in the middle of the window. Elsewhere the bar has a 12px margin and
/// the platform's controls sit past its right end.
const SLOT: f32 = if cfg!(target_os = "macos") { 80. } else { 28. };
const LEFT_MARGIN: f32 = if cfg!(target_os = "macos") { 80. } else { 12. };

/// Returns the bar, with the button that opens Settings.
pub(super) fn title_bar(cx: &Context<Workspace>) -> impl IntoElement {
    let theme = *tokens(cx);
    // Muted until hovered like the log drawer's buttons. A press on it
    // is not the start of a window drag.
    let settings = div()
        .id("open-settings")
        .p(px(2.))
        .text_color(theme.muted)
        .hover(move |style| style.text_color(theme.fg))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new("Settings  ⌘,").build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
        .child(Icon::new(gpui_kit::assets::IconName::Settings).with_size(px(16.)))
        .test_support();
    TitleBar::new()
        .h(px(36.))
        .bg(theme.sunk)
        .child(div().w(px(SLOT - LEFT_MARGIN)).flex_none())
        .child(
            div()
                .flex_1()
                .text_center()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(crate::APP_NAME),
        )
        .child(
            h_flex()
                .w(px(SLOT))
                .flex_none()
                .justify_end()
                .pr(px(12.))
                .child(settings),
        )
}
