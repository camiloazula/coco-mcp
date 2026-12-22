//! One line of a JSON tree, drawn from its place in the plan.

use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    div, px,
};
use mcp_exchange::{Segment, resolve};
use serde_json::Value;

use super::plan::{Kind, Plan};
use super::{LINE_HEIGHT, Run, Toggle, chevron, copy_menu, styled};
use crate::theme::tokens;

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
mod tests {
    use super::quoted;

    #[test]
    fn a_string_is_drawn_on_one_line() {
        assert_eq!(quoted("plain"), r#""plain""#);
        assert_eq!(
            quoted("one\ntwo\r\n\tthree \"q\" C:\\new \u{1}"),
            r#""one\ntwo\r\n\tthree \"q\" C:\\new \u0001""#
        );
        assert!(!quoted("a\u{2028}b\nc").contains(['\n', '\r']));
    }
}
