//! The panes between the title bar and the status bar.

use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Styled, TestSupportExt as _, Window, div, px,
};

use super::Workspace;
use crate::state::Screen;
use crate::theme::tokens;
use crate::views::detail;
use crate::views::detail::banner;
use crate::views::lists::{item_list, sidebar};
use crate::views::log::log_drawer;

/// The sizes of the panes, as the person dragged them.
pub(crate) struct PaneSizes {
    columns: Entity<ResizableState>,
    rows: Entity<ResizableState>,
}

impl PaneSizes {
    /// Returns the sizes of the design.
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        Self {
            columns: cx.new(|_| ResizableState::default()),
            rows: cx.new(|_| ResizableState::default()),
        }
    }
}

impl Workspace {
    /// Returns the sidebar, the middle list and the detail pane, side by side.
    fn columns(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = *tokens(cx);
        let (has_servers, is_form) = {
            let state = self.state.read(cx);
            (
                !state.servers.is_empty(),
                state.form.screen == Screen::AddServer,
            )
        };
        let detail: AnyElement = match (&self.shown_form.form, is_form) {
            (Some(form), true) => form.clone().into_any_element(),
            _ => detail::render(self, window, cx),
        };
        let sidebar = sidebar::render(self, &self.keyboard.servers.clone(), window, cx);
        let banner = (!is_form).then(|| banner::render(self, cx)).flatten();
        let detail_pane = v_flex()
            .size_full()
            .min_w_0()
            .bg(theme.bg)
            .children(banner)
            .child(detail);
        if !has_servers {
            // No list column yet: a plain two-column layout, so the resizable
            // group below is created with the design sizes once servers exist.
            return h_flex()
                .size_full()
                .items_start()
                .child(div().w(px(200.)).h_full().flex_none().child(sidebar))
                .child(div().w(px(1.)).h_full().flex_none().bg(theme.hair))
                .child(div().flex_1().h_full().min_w_0().child(detail_pane))
                .into_any_element();
        }
        let list = item_list::render(
            self,
            &self.filter.field.clone(),
            &self.keyboard.list.clone(),
            window,
            cx,
        );
        h_resizable("columns")
            .with_state(&self.panes.columns)
            .child(
                resizable_panel()
                    .size(px(200.))
                    .size_range(px(160.)..px(400.))
                    .child(sidebar),
            )
            .child(
                resizable_panel()
                    .size(px(280.))
                    .size_range(px(200.)..px(600.))
                    .child(list),
            )
            .child(resizable_panel().child(detail_pane))
            .into_any_element()
    }

    /// Returns the columns with the log drawer below them, or over them.
    pub(super) fn panes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (drawer_open, drawer_zoomed) = {
            let drawer = &self.state.read(cx).log_view;
            (drawer.is_open, drawer.is_zoomed)
        };
        // Every blob drawn by the columns is marked, and the rest dropped.
        self.decoded.begin_frame();
        let main = self.columns(window, cx);
        self.decoded.end_frame();
        let header = log_drawer::header(self, window, cx);
        if drawer_open && drawer_zoomed {
            // The drawer alone between the title bar and the status bar; the
            // columns keep their state and come back at the same sizes.
            let body = log_drawer::body(self, window, cx);
            v_flex()
                .id("log-zoomed")
                .size_full()
                .child(header)
                .child(body)
                .test_support()
                .into_any_element()
        } else if drawer_open {
            let body = log_drawer::body(self, window, cx);
            v_resizable("rows")
                .with_state(&self.panes.rows)
                .child(resizable_panel().child(main))
                .child(
                    resizable_panel()
                        .size(px(260.))
                        .size_range(px(80.)..px(600.))
                        .child(v_flex().size_full().child(header).child(body)),
                )
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .child(div().flex_1().min_h_0().child(main))
                .child(header)
                .into_any_element()
        }
    }
}
