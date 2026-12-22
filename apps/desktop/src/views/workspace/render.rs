//! Drawing the window: the panes, and what is over them.

use gpui_kit::component::{Root, v_flex};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestSupportExt as _,
    Window, div, px,
};

use super::Workspace;
use super::answered_actions::with_actions;
use super::title_bar::title_bar;
use crate::actions::WORKSPACE;
use crate::theme::tokens;
use crate::views::dialogs::{confirm_dialog, copy_menu, palette, request_dialog};
use crate::views::{status_bar, update_notice};

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *tokens(cx);
        let state = self.state.read(cx);
        let (mode, min_level) = (state.listing.mode, state.log_view.min_level);
        let filter_text = state.listing.filter.clone();
        self.filter.show(mode, &filter_text, window, cx);
        self.log_drawer.level.show(min_level, window, cx);
        self.build_wanted_form(window, cx);
        let dialogs = Root::render_dialog_layer(window, cx);
        let sheets = Root::render_sheet_layer(window, cx);
        let notifications = Root::render_notification_layer(window, cx);

        let panes = self.panes(window, cx);
        let request = request_dialog::render(self, window, cx);
        let confirm = confirm_dialog::render(self, window, cx);
        let sheet = self.sheets.overlay();
        self.follow_focus(request.is_some() || confirm.is_some(), window, cx);
        let palette = palette::render(self, window, cx);
        let copy_menu = copy_menu::render(cx);
        let update_popover = update_notice::render(cx);

        let root = v_flex()
            .id("workspace")
            .test_support()
            .key_context(WORKSPACE)
            .track_focus(&self.keyboard.window);
        with_actions(root, cx)
            .relative()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.fg)
            .text_size(px(13.))
            .line_height(px(crate::views::BODY_LINE_HEIGHT))
            .child(title_bar(cx))
            .child(div().flex_1().min_h_0().child(panes))
            .child(status_bar::render(self, cx))
            .children(sheet)
            .children(request)
            .children(confirm)
            .children(palette)
            .children(copy_menu)
            .children(update_popover)
            .children(dialogs)
            .children(sheets)
            .children(notifications)
    }
}
