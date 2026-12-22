//! Getting data out: the clipboard, and the native save panel.
//!
//! A debugger exists to be read from, so every surface that shows
//! structured data offers the same two affordances, built here. The formats
//! themselves live in `mcp-exchange`, which the CLI shares, and neither this
//! module nor that crate ever reads a secret on its own.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Div, ElementId, Global, InteractiveElement, IntoElement,
    ParentElement, Pixels, Point, SharedString, Stateful, StatefulInteractiveElement, Styled,
    TestSupportExt as _, div, px,
};
use serde_json::Value;

use crate::state::size_label;
use crate::theme::tokens;

/// How long a confirmation stays in the status bar.
const SHOWN_FOR: Duration = Duration::from_secs(3);
/// How long a confirmation with a folder to open stays.
///
/// It is long enough to reach for its links.
const WRITTEN_SHOWN_FOR: Duration = Duration::from_secs(12);

/// The last copy or save, until it expires.
///
/// It is a global rather than workspace state, because a copy button only needs
/// `&mut App`. Every such button stays a plain element that any view can build,
/// including the ones that render without a `Context<Workspace>`.
#[derive(Debug, Default)]
pub struct Copied {
    note: Option<SharedString>,
    /// The folder the last save wrote, and the page in it to open.
    ///
    /// Kept while the note says so.
    written: Option<(PathBuf, Option<PathBuf>)>,
    /// Bumped on every announcement so a stale timer cannot clear a newer one.
    generation: u64,
}

impl Global for Copied {}

/// Returns the confirmation the status bar should show, if any.
pub fn note(cx: &App) -> Option<SharedString> {
    cx.try_global::<Copied>()
        .and_then(|copied| copied.note.clone())
}

/// Puts `text` on the clipboard and confirms it in the status bar.
pub fn copy(text: impl Into<String>, what: impl std::fmt::Display, cx: &mut App) {
    let text = text.into();
    let note = format!("copied {what} · {}", size_label(text.len()));
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    announce(note, cx);
}

/// Asks for a path, then writes `contents` there off the UI thread.
pub fn save(suggested_name: impl Into<String>, contents: Vec<u8>, cx: &mut App) {
    let suggested_name = suggested_name.into();
    let directory = directories::UserDirs::new()
        .and_then(|directories| directories.document_dir().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let path = cx.prompt_for_new_path(&directory, Some(&suggested_name));
    cx.spawn(async move |cx| {
        // Cancelled panel, closed channel or platform error: nothing to say.
        let Ok(Ok(Some(path))) = path.await else {
            return;
        };
        let bytes = contents.len();
        let written = cx
            .background_spawn(async move { std::fs::write(&path, contents).map(|()| path) })
            .await;
        cx.update(|cx| match written {
            Ok(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                announce(format!("Saved {name} · {}", size_label(bytes)), cx);
            }
            Err(error) => announce(format!("Save failed: {error}"), cx),
        });
    })
    .detach();
}

/// Returns a muted icon button with a hover caption.
///
/// The sidebar's actions already have this shape. Public so a view can attach
/// its own handler; the two buttons below cover everything that needs no view
/// state.
pub fn icon_button(
    cx: &App,
    id: impl Into<ElementId>,
    icon: IconName,
    caption: impl Into<SharedString>,
) -> Stateful<Div> {
    let theme = *tokens(cx);
    let caption = caption.into();
    div()
        .id(id)
        .flex_none()
        .p(px(2.))
        .text_color(theme.muted)
        .hover(|style| style.text_color(theme.fg))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(caption.clone()).build(window, cx))
        .child(Icon::new(icon).with_size(px(12.)).text_color(theme.muted))
}

/// Returns a button that copies `text`. `what` names it in the confirmation.
///
/// The text is shared with whatever else draws it and copied only when pressed.
pub fn copy_button(
    cx: &App,
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    what: impl Into<String>,
    text: impl Into<SharedString>,
) -> impl IntoElement {
    let what = what.into();
    let text = text.into();
    icon_button(cx, id, IconName::Copy, caption)
        .on_click(move |_, _, cx| copy(text.to_string(), &what, cx))
        .test_support()
}

/// Returns a button that copies `value` as indented JSON.
///
/// The text is built when the button is pressed, not on every frame that draws
/// it.
pub fn copy_value_button(
    cx: &App,
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    what: impl Into<String>,
    value: Rc<Value>,
) -> impl IntoElement {
    let what = what.into();
    icon_button(cx, id, IconName::Copy, caption)
        .on_click(move |_, _, cx| copy(mcp_exchange::pretty(&value), &what, cx))
        .test_support()
}

/// Returns a button that saves `contents` under a suggested name.
///
/// The bytes are shared with whatever else draws them and copied only when
/// pressed.
pub fn save_button(
    cx: &App,
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    suggested_name: String,
    contents: Arc<[u8]>,
) -> impl IntoElement {
    icon_button(cx, id, IconName::Download, caption)
        .on_click(move |_, _, cx| save(suggested_name.clone(), contents.to_vec(), cx))
        .test_support()
}

/// One entry of the copy menu.
///
/// What it says, what it copies, and what the confirmation calls it.
#[derive(Debug, Clone)]
pub struct MenuEntry {
    /// Menu label.
    pub label: SharedString,
    /// Text put on the clipboard.
    pub text: String,
    /// Noun for the status bar.
    pub what: SharedString,
}

impl MenuEntry {
    /// Returns an entry labelled `label` that copies `text`, named `what` afterwards.
    pub fn new(label: &'static str, what: &'static str, text: String) -> Self {
        Self {
            label: label.into(),
            text,
            what: what.into(),
        }
    }
}

/// The copy menu, while one is open.
///
/// Hand-written rather than gpui-component's `ContextMenu`. That component
/// keeps its popup entity in a shared cell that a dismiss subscription also
/// captures. Every open leaks one entity, and the headless tests refuse to exit
/// with a leaked handle. The overlay below is a few dozen lines, and the app
/// already draws its dialogs and its palette the same way.
#[derive(Debug, Default)]
pub struct CopyMenu {
    entries: Vec<MenuEntry>,
    position: Point<Pixels>,
}

impl Global for CopyMenu {}

/// Opens the copy menu at `position` with `entries`.
pub fn open_menu(entries: Vec<MenuEntry>, position: Point<Pixels>, cx: &mut App) {
    cx.set_global(CopyMenu { entries, position });
    cx.refresh_windows();
}

/// Closes it, if it is open.
pub fn close_menu(cx: &mut App) {
    if cx
        .try_global::<CopyMenu>()
        .is_some_and(|menu| !menu.entries.is_empty())
    {
        cx.set_global(CopyMenu::default());
        cx.refresh_windows();
    }
}

/// Returns the open menu's entries and where to draw them.
pub fn menu(cx: &App) -> Option<(Vec<MenuEntry>, Point<Pixels>)> {
    let menu = cx.try_global::<CopyMenu>()?;
    (!menu.entries.is_empty()).then(|| (menu.entries.clone(), menu.position))
}

/// Says in the status bar why an action produced nothing.
///
/// Silence would read as a copy that worked.
pub fn announce_nothing(reason: impl Into<SharedString>, cx: &mut App) {
    announce(reason, cx);
}

/// Returns the folder the note in the status bar is about, with its page.
pub fn written(cx: &App) -> Option<(PathBuf, Option<PathBuf>)> {
    cx.try_global::<Copied>()
        .and_then(|copied| copied.written.clone())
}

/// Says `note` in the status bar for a few seconds.
pub fn announce(note: impl Into<SharedString>, cx: &mut App) {
    announce_for(note.into(), None, SHOWN_FOR, cx);
}

/// Says that files were written to `folder`.
///
/// Links in the status bar open `page` and show the folder.
pub fn announce_written(
    note: impl Into<SharedString>,
    folder: PathBuf,
    page: Option<PathBuf>,
    cx: &mut App,
) {
    announce_for(note.into(), Some((folder, page)), WRITTEN_SHOWN_FOR, cx);
}

fn announce_for(
    note: SharedString,
    written: Option<(PathBuf, Option<PathBuf>)>,
    shown_for: Duration,
    cx: &mut App,
) {
    if cx.try_global::<Copied>().is_none() {
        cx.set_global(Copied::default());
    }
    let generation = {
        let state = cx.global_mut::<Copied>();
        state.generation = state.generation.wrapping_add(1);
        state.note = Some(note);
        state.written = written;
        state.generation
    };
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(shown_for).await;
        cx.update(|cx| {
            if cx
                .try_global::<Copied>()
                .is_some_and(|copied| copied.generation == generation)
            {
                let state = cx.global_mut::<Copied>();
                state.note = None;
                state.written = None;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}
