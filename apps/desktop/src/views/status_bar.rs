//! The 24px line under everything.
//!
//! It shows what the selected server is doing, whether changes are being saved,
//! a newer release, and the way into the command palette.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};

use crate::theme::tokens;
use crate::views::{Workspace, kbd};

/// Renders the status bar.
pub(crate) fn render(workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    // A confirmation takes the line for a few seconds: the status bar is
    // already where the app says what just happened.
    let copied = crate::clip::note(cx);
    let (text, unsaved) = {
        let state = workspace.state.read(cx);
        // The selected server's failure is on screen when the form drawn in
        // the pane writes it, and the zoomed log does not cover the pane.
        let covered = state.log_view.is_open && state.log_view.is_zoomed;
        let failure_shown = !covered
            && state.selected_server.is_some()
            && workspace
                .server_form()
                .is_some_and(|form| form.read(cx).failure_shown(cx) == state.selected_server);
        let text = match &copied {
            // A note is worded mid-sentence where it is built; the line
            // starts it with a capital.
            Some(note) => crate::views::capitalized(note),
            None => state.status_text(failure_shown),
        };
        (text, state.persistence.note())
    };
    h_flex()
        .h(px(24.))
        .flex_none()
        .px(px(12.))
        .gap(px(8.))
        .border_t_1()
        .border_color(theme.hair)
        .bg(theme.sunk)
        .text_size(px(11.))
        .text_color(if copied.is_some() {
            theme.fg
        } else {
            theme.muted
        })
        .child(
            div()
                .id("status-text")
                .aria_label(text.clone())
                .child(text)
                .test_support(),
        )
        .children(written_links(cx))
        .child(div().flex_1())
        // Stays up next to a copy confirmation: losing changes outranks it.
        .children(unsaved.map(|note| {
            div()
                .id("persistence")
                .min_w_0()
                .truncate()
                .text_color(theme.err)
                .child(crate::views::capitalized(&note))
                .test_support()
        }))
        .children(crate::views::update_notice::note(cx))
        .child(
            h_flex()
                .id("commands")
                .flex_none()
                .gap(px(8.))
                .cursor_pointer()
                .hover(|style| style.text_color(theme.fg))
                .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx)))
                .child(kbd(cx, "⌘K"))
                .child("Commands")
                .test_support(),
        )
        .into_any_element()
}

/// What the file manager is called here, for the link that opens a folder.
const SHOW_FOLDER: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else if cfg!(target_os = "windows") {
    "Show in Explorer"
} else {
    "Show folder"
};

/// Returns "Open" and "Show in Finder", after a note that files were written.
fn written_links(cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let theme = *tokens(cx);
    let Some((folder, page)) = crate::clip::written(cx) else {
        return Vec::new();
    };
    let link = |id: &'static str, label: &'static str, path: std::path::PathBuf| {
        div()
            .id(id)
            .flex_none()
            .text_color(theme.accent)
            .cursor_pointer()
            .hover(Styled::underline)
            .on_click(move |_, _, cx| {
                if let Err(error) = open::that_detached(&path) {
                    crate::clip::announce_nothing(format!("Cannot open it: {error}"), cx);
                }
            })
            .child(label)
            .test_support()
            .into_any_element()
    };
    let mut links = Vec::new();
    if let Some(page) = page {
        links.push(link("written-open", "Open", page));
    }
    links.push(link("written-folder", SHOW_FOLDER, folder));
    links
}
