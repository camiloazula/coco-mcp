//! The About window.
//!
//! It shows the mark, the `coco` wordmark, the build it came from, whether a
//! newer release is out, two links, and the licence line. That line opens the
//! third-party notices. The window is 320 × 400, not resizable, with the
//! platform's own window controls in the 36px header.

mod build;

use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, WindowBounds, WindowHandle,
    WindowOptions, div, px, size, svg,
};

use crate::assets;
use crate::theme::tokens;
use crate::views::{mono, muted};

use build::{build_date, build_line, notices_url};

/// Window size from the design.
const WINDOW: (f32, f32) = (320., 400.);
/// Height of the large mark; its viewBox is 32 × 31.
const MARK_SIZE: f32 = 72.;
/// Height of the mark standing in for the `o` in the wordmark.
const INLINE_MARK: f32 = 20.;

/// Where the two buttons go.
const SOURCE: &str = "https://github.com/camiloazula/coco-mcp";
const ISSUES: &str = "https://github.com/camiloazula/coco-mcp/issues";

/// The About window's contents.
#[derive(Debug)]
pub struct About {
    focus: FocusHandle,
}

impl About {
    /// Builds the view.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
        }
    }

    /// Returns the mark: outline in `fg`, eyes in `accent`, stacked as two masks.
    fn mark(&self, height: f32, bold: bool, cx: &App) -> AnyElement {
        let theme = *tokens(cx);
        let (outline, eyes) = if bold {
            (assets::MARK_BOLD, assets::EYES_BOLD)
        } else {
            (assets::MARK, assets::EYES)
        };
        let layer = |path: &'static str, color| {
            svg()
                .absolute()
                .inset_0()
                .size_full()
                .path(path)
                .text_color(color)
        };
        div()
            .relative()
            .flex_none()
            .w(px(height / assets::MARK_RATIO))
            .h(px(height))
            .child(layer(outline, theme.fg))
            .child(layer(eyes, theme.accent))
            .into_any_element()
    }

    /// Returns `c`, the mark, `co`: mono 28px, bottoms aligned.
    fn wordmark(&self, cx: &App) -> AnyElement {
        let letter = |text: &'static str| {
            mono(cx, 28., text)
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(28.))
        };
        h_flex()
            .items_end()
            .gap(px(2.))
            .child(letter("c"))
            .child(div().mb(px(1.)).child(self.mark(INLINE_MARK, true, cx)))
            .child(letter("co"))
            .into_any_element()
    }

    /// Returns the line on whether a newer release is out, once a check said.
    ///
    /// It names the release in the accent and opens its page, or says that this
    /// is the latest.
    fn update_line(&self, cx: &App) -> Option<AnyElement> {
        let theme = *tokens(cx);
        let update = cx.try_global::<crate::update::Update>()?;
        let (line, url) = update.about_line()?;
        let row = div()
            .id("about-update")
            .mt(px(8.))
            .text_size(px(12.))
            .text_color(if url.is_some() {
                theme.accent
            } else {
                theme.muted
            });
        Some(match url {
            Some(url) => row
                .cursor_pointer()
                .hover(|style| style.text_color(theme.fg))
                .on_click(move |_, _, _| {
                    if let Err(error) = open::that_detached(&url) {
                        tracing::warn!("cannot open {url}: {error}");
                    }
                })
                .child(format!("{line} · What's new"))
                .test_support()
                .into_any_element(),
            None => row.child(line).test_support().into_any_element(),
        })
    }

    /// Returns an outlined full-width button that opens `url`.
    fn link(
        &self,
        id: &'static str,
        label: &'static str,
        url: &'static str,
        cx: &App,
    ) -> AnyElement {
        let theme = *tokens(cx);
        h_flex()
            .id(id)
            .h(px(32.))
            .w_full()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.hair)
            .text_size(px(13.))
            .text_color(theme.fg)
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(move |_, _, _| {
                if let Err(error) = open::that_detached(url) {
                    tracing::warn!("cannot open {url}: {error}");
                }
            })
            .child(label)
            .test_support()
            .into_any_element()
    }

    /// Returns the licence line.
    ///
    /// It opens the notices of the crates in the binary, in the browser.
    fn licence_line(&self, cx: &App) -> AnyElement {
        let theme = *tokens(cx);
        div()
            .id("third-party-notices")
            .mt(px(14.))
            .text_size(px(11.))
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(|style| style.text_color(theme.fg))
            .on_click(|_, _, _| {
                let url = notices_url();
                if let Err(error) = open::that_detached(&url) {
                    tracing::warn!("cannot open {url}: {error}");
                }
            })
            .child("MIT OR Apache-2.0 · Third-party notices")
            .test_support()
            .into_any_element()
    }
}

impl Focusable for About {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for About {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *tokens(cx);
        let date: Option<SharedString> = build_date().map(SharedString::from);
        v_flex()
            .id("about")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.bg)
            .text_color(theme.fg)
            // The window controls live here; the design draws no separator,
            // so the component's bottom border is cleared.
            .child(
                TitleBar::new()
                    .h(px(36.))
                    .bg(theme.bg)
                    .border_b_0()
                    .flex_none(),
            )
            .child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(24.))
                    .child(self.mark(MARK_SIZE, false, cx))
                    .child(div().mt(px(22.)).child(self.wordmark(cx)))
                    .child(
                        div()
                            .mt(px(8.))
                            .child(muted(cx, 13., "Debug MCP servers in depth")),
                    )
                    .child(
                        v_flex()
                            .mt(px(16.))
                            .items_center()
                            .line_height(px(20.4))
                            .child(mono(cx, 12., build_line()).text_color(theme.muted))
                            .children(date.map(|date| mono(cx, 12., date).text_color(theme.muted))),
                    )
                    .children(self.update_line(cx))
                    .child(div().flex_1())
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(self.link("source-code", "Source code", SOURCE, cx))
                            .child(self.link("report-issue", "Report an issue", ISSUES, cx)),
                    )
                    .child(self.licence_line(cx)),
            )
    }
}

/// Options for the About window: fixed size, centred, platform window controls.
pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WINDOW.0), px(WINDOW.1)),
            cx,
        ))),
        is_resizable: false,
        is_minimizable: false,
        ..TitleBar::window_options()
    }
}

/// Opens the About window, or raises the one already open.
pub fn open(
    existing: Option<&WindowHandle<gpui_kit::component::Root>>,
    cx: &mut App,
) -> Option<WindowHandle<gpui_kit::component::Root>> {
    if let Some(handle) = existing
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return None;
    }
    match cx.open_window(window_options(cx), |window, cx| {
        window.set_window_title(&format!("About {}", crate::APP_NAME));
        let about: Entity<About> = cx.new(|cx| About::new(window, cx));
        cx.new(|cx| gpui_kit::component::Root::new(about, window, cx))
    }) {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::error!("cannot open the About window: {error}");
            None
        }
    }
}
