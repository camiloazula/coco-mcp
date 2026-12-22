//! Command palette (⌘K) on gpui-component's `Command`.
//!
//! It offers servers, views and actions, filtered as you type. Confirming
//! dispatches the item's action through the workspace's handlers, so every
//! entry is also a key binding, and the hint column shows it.

use gpui_kit::component::command::{Command, CommandState};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, hsla, px,
};

use crate::theme::tokens;
use crate::views::Workspace;

mod entries;

/// The palette, and whether it is over the window.
#[derive(Debug, Default)]
pub struct Palette {
    /// Whether it is shown.
    pub is_open: bool,
    /// What is typed and which entry is marked, created on first ⌘K.
    commands: Option<Entity<CommandState>>,
}

impl Workspace {
    /// Open the palette (creating its state on first use) and focus its query.
    pub fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Asked for over the Settings sheet (from the menu), it takes its place.
        self.close_settings(window, cx);
        let state = if let Some(state) = &self.palette.commands {
            state.clone()
        } else {
            let state = cx.new(|cx| CommandState::new(window, cx));
            self.palette.commands = Some(state.clone());
            state
        };
        self.palette.is_open = true;
        state.update(cx, |s, cx| s.set_query("", window, cx));
        // The palette is created inside this render pass; focusing must wait
        // until it has laid out once.
        window.defer(cx, move |window, cx| {
            state.update(cx, |s, cx| s.focus(window, cx));
        });
        cx.notify();
    }

    /// Close the palette and return focus to the list.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_open {
            self.palette.is_open = false;
            window.focus(&self.home_focus(cx), cx);
            cx.notify();
        }
    }
}

/// The palette overlay, when open.
pub(crate) fn render(
    ws: &mut Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    if !ws.palette.is_open {
        return None;
    }
    let state = ws.palette.commands.clone()?;
    let t = *tokens(cx);
    let entries = entries::groups(ws.state.read(cx), cx);
    let close_confirm = cx.entity();
    let close_cancel = cx.entity();
    let command = entries.into_iter().fold(
        Command::new(&state)
            .bordered(false)
            .placeholder("Type a command…")
            .max_h(px(360.)),
        Command::group,
    );
    let card = div()
        .id("command-palette")
        .on_click(|_, _, cx| cx.stop_propagation())
        .w(px(560.))
        .bg(t.bg)
        .border_1()
        .border_color(t.hair)
        .rounded(px(3.))
        .overflow_hidden()
        .child(
            command
                .on_confirm(move |_, window, cx| {
                    close_confirm.update(cx, |ws, cx| ws.close_palette(window, cx));
                })
                .on_cancel(move |window, cx| {
                    close_cancel.update(cx, |ws, cx| ws.close_palette(window, cx));
                }),
        )
        .test_support();
    let backdrop = cx.entity();
    Some(
        div()
            .id("palette-overlay")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(96.))
            .bg(hsla(0., 0., 0., 0.4))
            .on_click(move |_, window, cx| {
                backdrop.update(cx, |ws, cx| ws.close_palette(window, cx));
            })
            .child(card)
            .into_any_element(),
    )
}
