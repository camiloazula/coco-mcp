//! Drawing the add-server form.

mod connect_row;
mod field_rows;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use super::AddServerForm;
use super::heading::{Heading, Server, heading, standing};
use crate::state::{AppState, Screen};
use crate::theme::tokens;
use crate::views::{kbd, muted};
use connect_row::{connect_error, connect_row};
use field_rows::{common_rows, http_rows, stdio_rows};

impl Render for AddServerForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Opened on purpose, the form can be left; shown because the server
        // is off, it is the pane, and there is nothing to go back to.
        let opened = self.state.read(cx).form.screen == Screen::AddServer;
        let (server, failure) = standing(self, cx);
        let Heading {
            title,
            subtitle,
            action,
        } = heading(server, opened);
        let transport_rows = if self.is_stdio {
            stdio_rows(self, cx)
        } else {
            http_rows(self, cx)
        };
        let failure = failure.filter(|_| self.save.error.is_none() && server != Server::Connecting);
        let grid = v_flex()
            .px(px(24.))
            .py(px(16.))
            .gap(px(10.))
            .max_w(px(640.))
            .border_t_1()
            .border_color(tokens(cx).hair)
            .children(common_rows(self, cx))
            .children(transport_rows)
            .child(connect_row(self, server, action, cx))
            .children(failure.map(|text| connect_error(text, cx)));
        v_flex()
            .id("add-server-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(title_row(self, title, opened, cx))
            .child(
                muted(cx, 13., subtitle)
                    .px(px(24.))
                    .pb(px(16.))
                    .max_w(px(640.)),
            )
            .child(grid)
    }
}

/// Draws the title, with Cancel beside it on a form that `opened` on purpose.
fn title_row(
    form: &AddServerForm,
    title: &'static str,
    opened: bool,
    cx: &Context<AddServerForm>,
) -> impl IntoElement {
    let state = form.state.clone();
    h_flex()
        .items_baseline()
        .justify_between()
        .pt(px(16.))
        .px(px(24.))
        .pb(px(12.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .when(opened, |row| {
            row.child(
                h_flex()
                    .id("cancel-add")
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(tokens(cx).muted)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        state.update(cx, AppState::cancel_add_server);
                    })
                    .child("Cancel")
                    .child(kbd(cx, "Esc")),
            )
        })
}
