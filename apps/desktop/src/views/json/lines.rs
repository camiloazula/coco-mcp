//! The line plan of a JSON tree, and one line of it drawn.
//!
//! A plan holds one entry per line the tree would show under its folds:
//! where the line sits and which node it is, not what it says. What it says
//! is read from the value when the line is in view, so a plan of a hundred
//! thousand lines is a few megabytes and is made in a fraction of a second.
//!
//! Hand-written: this is a walk over `serde_json::Value`, not something a
//! crate provides.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    div, px,
};
use mcp_exchange::{Segment, resolve};
use serde_json::Value;

use super::{LINE_HEIGHT, Run, Toggle, chevron, child_key, copy_menu, styled};
use crate::theme::tokens;

/// What a line stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The opening line of a container: its bracket, or the whole of it
    /// folded.
    Open { folded: bool },
    /// The closing bracket of an open container, which belongs to the node
    /// its opening line stands for.
    Close,
    /// A leaf, or an empty container.
    Leaf,
}

/// One line of a tree.
#[derive(Debug)]
pub(super) struct Line {
    /// Levels under the root.
    pub indent: u16,
    /// The opening line of the container this line is under; the root's is
    /// itself, and a closing line's is its own opening line.
    pub parent: u32,
    /// The step from the container's value to this line's; `None` for the
    /// root and for a closing line.
    pub segment: Option<Segment>,
    pub kind: Kind,
    /// Whether the node is the last of its container, so its line ends
    /// without a comma.
    pub last: bool,
}

/// The lines of one tree under the folds it was planned with.
#[derive(Debug, Default)]
pub(super) struct Plan {
    /// The tree's root key, which every fold key starts from.
    pub key: String,
    pub lines: Vec<Line>,
}

impl Plan {
    /// The steps from the root to the node of line `ix`.
    pub(super) fn path(&self, ix: usize) -> Vec<Segment> {
        let mut path = Vec::new();
        let mut at = ix;
        loop {
            let line = &self.lines[at];
            if let Some(segment) = &line.segment {
                path.push(segment.clone());
            }
            let parent = line.parent as usize;
            if parent == at {
                break;
            }
            at = parent;
        }
        path.reverse();
        path
    }

    /// The fold key of the node of line `ix`.
    pub(super) fn key_of(&self, path: &[Segment]) -> String {
        path.iter()
            .fold(self.key.clone(), |key, segment| child_key(&key, segment))
    }
}

/// Plan the tree keyed `key` over `value`, with the containers in
/// `collapsed` folded.
pub(super) fn plan(value: &Value, key: &str, collapsed: &HashSet<String>) -> Plan {
    let mut plan = Plan {
        key: key.to_owned(),
        lines: Vec::new(),
    };
    push(&mut plan.lines, value, key, 0, None, 0, true, collapsed);
    plan
}

fn is_container(value: &Value) -> bool {
    match value {
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "a struct for the one call site would only rename the tree's context"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "a tree of 2^32 lines does not fit in memory"
)]
fn push(
    lines: &mut Vec<Line>,
    value: &Value,
    key: &str,
    parent: u32,
    segment: Option<Segment>,
    indent: u16,
    last: bool,
    collapsed: &HashSet<String>,
) {
    let ix = lines.len() as u32;
    // The root is its own parent, which ends a walk up.
    let parent = if segment.is_none() { ix } else { parent };
    if !is_container(value) {
        lines.push(Line {
            indent,
            parent,
            segment,
            kind: Kind::Leaf,
            last,
        });
        return;
    }
    let folded = collapsed.contains(key);
    lines.push(Line {
        indent,
        parent,
        segment,
        kind: Kind::Open { folded },
        last,
    });
    if folded {
        return;
    }
    // A key is spelled only for a child that can fold.
    let child = |lines: &mut Vec<Line>, child: &Value, segment: Segment, last: bool| {
        let key = if is_container(child) {
            child_key(key, &segment)
        } else {
            String::new()
        };
        push(
            lines,
            child,
            &key,
            ix,
            Some(segment),
            indent + 1,
            last,
            collapsed,
        );
    };
    match value {
        Value::Object(map) => {
            let n = map.len();
            for (i, (k, v)) in map.iter().enumerate() {
                child(lines, v, Segment::Key(k.clone()), i + 1 == n);
            }
        }
        Value::Array(items) => {
            let n = items.len();
            for (i, v) in items.iter().enumerate() {
                child(lines, v, Segment::Index(i), i + 1 == n);
            }
        }
        _ => {}
    }
    lines.push(Line {
        indent,
        parent: ix,
        segment: None,
        kind: Kind::Close,
        last,
    });
}

/// One line as a row: its lead (a chevron or its space) and its runs.
fn row(indent: u16, lead: Option<AnyElement>, runs: Vec<Run>) -> Div {
    h_flex()
        .h(px(LINE_HEIGHT))
        .pl(px(16. * f32::from(indent)))
        .whitespace_nowrap()
        .children(lead.or_else(|| Some(div().w(px(14.)).flex_none().into_any_element())))
        .child(styled(runs))
}

/// `s` as a JSON string literal: quoted, with line breaks, tabs, control
/// characters, quotes and backslashes escaped. A row is one line tall, so
/// a string that kept its line breaks would spill over its neighbours.
fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The leaf `value` as text, in its colour.
fn leaf(value: &Value, cx: &App) -> Run {
    let t = *tokens(cx);
    let (text, color) = match value {
        Value::String(s) => (quoted(s), t.str),
        Value::Number(n) => (n.to_string(), t.num),
        Value::Bool(b) => (b.to_string(), t.num),
        Value::Null => ("null".to_string(), t.muted),
        Value::Object(_) => ("{}".to_string(), t.muted),
        Value::Array(_) => ("[]".to_string(), t.muted),
    };
    Run(SharedString::from(text), color)
}

/// Line `ix` of `plan`, drawn from `root`.
pub(super) fn line_element(
    plan: &Plan,
    ix: usize,
    root: &Rc<Value>,
    toggle: &Toggle,
    cx: &App,
) -> AnyElement {
    let t = *tokens(cx);
    let p = |s: &str| Run(SharedString::from(s.to_owned()), t.muted);
    let line = &plan.lines[ix];
    let path = plan.path(ix);
    let trailing = if line.last { "" } else { "," };
    let value = resolve(root, &path);
    if line.kind == Kind::Close {
        let bracket = match value {
            Some(Value::Array(_)) => "]",
            _ => "}",
        };
        return row(line.indent, None, vec![p(&format!("{bracket}{trailing}"))]).into_any_element();
    }
    let mut runs = Vec::new();
    if let Some(Segment::Key(k)) = &line.segment {
        runs.push(Run(SharedString::from(quoted(k)), t.fg));
        runs.push(p(": "));
    }
    let key = plan.key_of(&path);
    let lead = match (line.kind, value) {
        (Kind::Open { folded }, Some(container)) => {
            let (open, close, count, noun) = match container {
                Value::Object(map) => ("{", "}", map.len(), "keys"),
                Value::Array(items) => ("[", "]", items.len(), "items"),
                other => {
                    runs.push(leaf(other, cx));
                    runs.push(p(trailing));
                    return copy_menu(
                        row(line.indent, None, runs).id(SharedString::from(format!("row{key}"))),
                        root.clone(),
                        path,
                    );
                }
            };
            if folded {
                runs.push(p(&format!("{open} ")));
                runs.push(p(&format!("… {count} {noun}")));
                runs.push(p(&format!(" {close}{trailing}")));
            } else {
                runs.push(p(open));
            }
            Some(chevron(!folded, key.clone(), toggle, cx))
        }
        (_, Some(value)) => {
            runs.push(leaf(value, cx));
            if !trailing.is_empty() {
                runs.push(p(trailing));
            }
            None
        }
        // A node the value no longer has: the plan is of another value and
        // is about to be replaced.
        (_, None) => None,
    };
    copy_menu(
        row(line.indent, lead, runs).id(SharedString::from(format!("row{key}"))),
        root.clone(),
        path,
    )
}

#[cfg(test)]
mod tests;
