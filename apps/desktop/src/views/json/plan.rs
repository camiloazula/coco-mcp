//! The line plan of a JSON tree: which lines it shows under its folds.
//!
//! A plan holds one entry per line the tree would show under its folds: where
//! the line sits and which node it is, not what it says. What it says is read
//! from the value when the line is in view. A plan of a hundred thousand lines
//! is then a few megabytes and is made in a fraction of a second.
//!
//! Hand-written: this is a walk over `serde_json::Value`, not something a crate
//! provides.

use std::collections::HashSet;

use mcp_exchange::Segment;
use serde_json::Value;

use super::child_key;

/// What a line stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The opening line of a container: its bracket, or the whole of it
    /// folded.
    Open { folded: bool },
    /// The closing bracket of an open container.
    ///
    /// It belongs to the node its opening line stands for.
    Close,
    /// A leaf, or an empty container.
    Leaf,
}

/// One line of a tree.
#[derive(Debug)]
pub(super) struct Line {
    /// Levels under the root.
    pub indent: u16,
    /// The opening line of the container this line is under.
    ///
    /// The root's is itself, and a closing line's is its own opening line.
    pub parent: u32,
    /// The step from the container's value to this line's.
    ///
    /// `None` for the root and for a closing line.
    pub segment: Option<Segment>,
    pub kind: Kind,
    /// Whether the node is the last of its container.
    ///
    /// Its line then ends without a comma.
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
    /// Returns the steps from the root to the node of line `index`.
    pub(super) fn path(&self, index: usize) -> Vec<Segment> {
        let mut path = Vec::new();
        let mut at = index;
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

    /// Returns the fold key of the node of line `index`.
    pub(super) fn key_of(&self, path: &[Segment]) -> String {
        path.iter()
            .fold(self.key.clone(), |key, segment| child_key(&key, segment))
    }
}

/// Returns the plan of the tree keyed `key` over `value`.
///
/// The containers in `collapsed` are folded.
pub(super) fn plan(value: &Value, key: &str, collapsed: &HashSet<String>) -> Plan {
    let mut planner = Planner {
        lines: Vec::new(),
        collapsed,
    };
    let root = Place {
        parent: 0,
        segment: None,
        indent: 0,
        last: true,
    };
    planner.push(value, key, root);
    Plan {
        key: key.to_owned(),
        lines: planner.lines,
    }
}

fn is_container(value: &Value) -> bool {
    match value {
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    }
}

/// Walks a value, and adds the lines of its tree.
struct Planner<'a> {
    lines: Vec<Line>,
    collapsed: &'a HashSet<String>,
}

/// Where a node sits in the tree being planned.
struct Place {
    /// The opening line of its container.
    parent: u32,
    /// The step from its container to it; `None` for the root.
    segment: Option<Segment>,
    indent: u16,
    /// Whether it is the last of its container.
    last: bool,
}

impl Planner<'_> {
    /// Adds the lines of `value`, the node keyed `key` at `place`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a tree of 2^32 lines does not fit in memory"
    )]
    fn push(&mut self, value: &Value, key: &str, place: Place) {
        let index = self.lines.len() as u32;
        let Place {
            parent,
            segment,
            indent,
            last,
        } = place;
        // The root is its own parent, which ends a walk up.
        let parent = if segment.is_none() { index } else { parent };
        let folded = self.collapsed.contains(key);
        let kind = if is_container(value) {
            Kind::Open { folded }
        } else {
            Kind::Leaf
        };
        self.lines.push(Line {
            indent,
            parent,
            segment,
            kind,
            last,
        });
        if kind != (Kind::Open { folded: false }) {
            return;
        }
        self.push_children(value, key, index, indent + 1);
        self.lines.push(Line {
            indent,
            parent: index,
            segment: None,
            kind: Kind::Close,
            last,
        });
    }

    /// Adds the lines of what the container `value` holds.
    fn push_children(&mut self, value: &Value, key: &str, parent: u32, indent: u16) {
        let children: Vec<(Segment, &Value)> = match value {
            Value::Object(map) => map
                .iter()
                .map(|(name, child)| (Segment::Key(name.clone()), child))
                .collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, child)| (Segment::Index(i), child))
                .collect(),
            _ => Vec::new(),
        };
        let count = children.len();
        for (i, (segment, child)) in children.into_iter().enumerate() {
            // A key is spelled only for a child that can fold.
            let child_key = if is_container(child) {
                child_key(key, &segment)
            } else {
                String::new()
            };
            let place = Place {
                parent,
                segment: Some(segment),
                indent,
                last: i + 1 == count,
            };
            self.push(child, &child_key, place);
        }
    }
}

#[cfg(test)]
mod tests;
