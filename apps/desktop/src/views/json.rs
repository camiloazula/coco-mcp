//! Collapsible JSON tree in the design's colours.
//!
//! Keys are `fg`, strings `str`, numbers `number` and punctuation `muted`.
//! Chevrons are 10px muted in a 14px box, and each level is indented 16px.
//! Collapsed containers show `… N items`.
//!
//! Every tree in the app is interactive. A node's key is its `prefix` plus its
//! JSON path (`log:{server}:{row id}$.tools[0]`). It is both the element id and
//! the entry in the workspace's fold set, so two trees on screen at once never
//! share folds.
//!
//! A tree is a list of its lines. The value is walked once into a plan of lines
//! for the folds in force (`lines.rs`), kept until the value or the folds
//! change. A uniform list builds only the lines in view from it. So a tree of a
//! hundred thousand rows costs a frame what a tree of ten does, and every
//! container starts open.
//!
//! Every node is also copyable: right-clicking a line offers its value, its
//! path and its key. The menu addresses a node by the steps taken from the root
//! rather than by the printed path, because a key may itself contain `.` or
//! `[`. The path is only ever produced for a person to read.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ListSizingBehavior, MouseButton,
    SharedString, Stateful, StatefulInteractiveElement, Styled, StyledText, TestSupportExt as _,
    Window, px, uniform_list,
};
use mcp_exchange::{Segment, copy_text, path_string, resolve};
use serde_json::Value;

use crate::clip;
use crate::theme::tokens;
use kept_plans::planned;
use lines::line_element;
use tree_scrolls::TreeScrolls;

mod kept_plans;
mod lines;
mod plan;
pub(crate) mod tree_folds;
pub(crate) mod tree_scrolls;

/// Height of one line: mono 12px at line height 1.6.
pub const LINE_HEIGHT: f32 = 19.2;

/// Rows a tree takes at most when it is not given a height.
///
/// It is about half a tall window. A longer tree scrolls inside.
pub const MAX_TREE_ROWS: usize = 30;

/// Called with the key of the chevron that was clicked.
///
/// It is also told whether the node was open at the time.
pub type Toggle = Rc<dyn Fn(String, bool, &mut Window, &mut App)>;

/// What every tree reads to decide which nodes are folded.
///
/// It also holds the callback that changes it, and where the trees keep their
/// scroll positions.
pub struct Folds<'a> {
    /// Nodes folded by the user or by code.
    pub collapsed: &'a HashSet<String>,
    /// Bumped on every fold, so a plan made under other folds is not reused.
    pub rev: u64,
    /// Flips one node.
    pub toggle: &'a Toggle,
    /// The scroll position of every tree, by prefix.
    pub scrolls: &'a TreeScrolls,
}

impl std::fmt::Debug for Folds<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folds")
            .field("collapsed", &self.collapsed.len())
            .field("rev", &self.rev)
            .finish_non_exhaustive()
    }
}

/// How a tree takes its height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// As many rows as it has, up to [`MAX_TREE_ROWS`], scrolling inside past
    /// that.
    ///
    /// It suits a tree beside other things.
    Rows,
    /// The height it is given, scrolling inside: the one block of a response.
    Fill,
}

/// Folds key of a child: `{parent}.{key}` for a member, `{parent}[{i}]` for an
/// element.
///
/// The plan and the chevrons both spell keys through this.
pub fn child_key(parent: &str, segment: &Segment) -> String {
    match segment {
        Segment::Key(key) => format!("{parent}.{key}"),
        Segment::Index(i) => format!("{parent}[{i}]"),
    }
}

struct Run(SharedString, Hsla);

fn styled(runs: Vec<Run>) -> StyledText {
    let mut text = String::new();
    let mut highlights = Vec::new();
    for Run(piece, color) in runs {
        let start = text.len();
        text.push_str(&piece);
        highlights.push((start..text.len(), gpui_kit::HighlightStyle::color(color)));
    }
    StyledText::new(text).with_highlights(highlights)
}

fn chevron(open: bool, key: String, toggle: &Toggle, cx: &App) -> AnyElement {
    let toggle = toggle.clone();
    super::fold_icon(open, cx)
        .id(SharedString::from(key.clone()))
        .cursor_pointer()
        .on_click(move |_, window, cx| toggle(key.clone(), open, window, cx))
        .test_support()
        .into_any_element()
}

/// Returns what right-clicking one node offers.
fn entries(root: &Value, path: &[Segment]) -> Vec<clip::MenuEntry> {
    let value = resolve(root, path);
    let mut entries = vec![
        clip::MenuEntry::new(
            "Copy value",
            "value",
            value.map(copy_text).unwrap_or_default(),
        ),
        clip::MenuEntry::new(
            "Copy as one line",
            "value",
            value.map(Value::to_string).unwrap_or_default(),
        ),
        clip::MenuEntry::new("Copy path", "path", path_string(path)),
    ];
    if let Some(Segment::Key(key)) = path.last() {
        entries.push(clip::MenuEntry::new("Copy key", "key", key.clone()));
    }
    entries
}

/// Attaches the copy menu to one node's line.
///
/// Observed first: a leaf line has no chevron, so without this the line is
/// the only thing a test could aim at and it would not be registered.
fn copy_menu(row: Stateful<Div>, root: Rc<Value>, path: Vec<Segment>) -> AnyElement {
    row.test_support()
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            clip::open_menu(entries(&root, &path), event.position, cx);
        })
        .into_any_element()
}

/// Renders `value` as a tree of mono 12px lines (line height 1.6).
///
/// `folds` holds the folded node keys and the callback the chevrons call.
/// `prefix` namespaces this tree's keys and element ids. It must be unique
/// among the trees that can be on screen together, and stable across renders
/// for the folds to survive.
///
/// The value is cloned once per tree so the copy menus can resolve a node after
/// the render that built them has ended.
pub fn json_tree(value: &Value, folds: &Folds<'_>, prefix: &str, fit: Fit, cx: &App) -> AnyElement {
    json_tree_rc(Rc::new(value.clone()), folds, prefix, fit, cx)
}

/// Renders as [`json_tree`] does, over a value the caller holds in an `Rc`.
///
/// A block that also copies the value (`views::tree_section`) then shares the
/// one clone instead of making a second.
pub fn json_tree_rc(
    root: Rc<Value>,
    folds: &Folds<'_>,
    prefix: &str,
    fit: Fit,
    cx: &App,
) -> AnyElement {
    let key = format!("{prefix}$");
    let plan = planned(&root, &key, folds);
    let count = plan.lines.len();
    let toggle = folds.toggle.clone();
    let scroll = folds.scrolls.of(prefix);
    let list = uniform_list(SharedString::from(format!("{prefix}-tree")), count, {
        let root = root;
        move |range, _window, cx| {
            range
                .map(|index| line_element(&plan, index, &root, &toggle, cx))
                .collect()
        }
    })
    // Its rows' height, up to what it is given.
    .with_sizing_behavior(ListSizingBehavior::Infer)
    .track_scroll(&scroll.handle)
    // A wheel the tree moved on is its own: the panel around it, which
    // would otherwise scroll on the same event, stays put until the tree
    // reaches an end.
    .on_scroll_wheel(move |_, _, cx| {
        if scroll.took_the_wheel() {
            cx.stop_propagation();
        }
    })
    .w_full()
    .font_family(cx.theme().mono_font_family.clone())
    .text_size(px(12.))
    .line_height(px(LINE_HEIGHT))
    .text_color(tokens(cx).fg);
    match fit {
        // Its rows' height, given outright. A list left to infer its height
        // inside a flex column is handed the column's. It then draws only the
        // rows that fit the cap while taking far more room than they need.
        Fit::Rows => list
            .flex_none()
            .h(px(LINE_HEIGHT * count.min(MAX_TREE_ROWS) as f32))
            .into_any_element(),
        Fit::Fill => list.flex_1().min_h_0().into_any_element(),
    }
}
