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

/// Returns one line as a row: its lead and its runs.
///
/// The lead is a chevron or its space.
fn row(indent: u16, lead: Option<AnyElement>, runs: Vec<Run>) -> Div {
    h_flex()
        .h(px(LINE_HEIGHT))
        .pl(px(16. * f32::from(indent)))
        .whitespace_nowrap()
        .children(lead.or_else(|| Some(div().w(px(14.)).flex_none().into_any_element())))
        .child(styled(runs))
}

/// Returns `text` as a JSON string literal.
///
/// It is quoted, with line breaks, tabs, control characters, quotes and
/// backslashes escaped. A row is one line tall, so a string that kept its line
/// breaks would spill over its neighbours.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// Returns the leaf `value` as text, in its colour.
fn leaf(value: &Value, cx: &App) -> Run {
    let theme = *tokens(cx);
    let (text, color) = match value {
        Value::String(text) => (quoted(text), theme.str),
        Value::Number(n) => (n.to_string(), theme.number),
        Value::Bool(value) => (value.to_string(), theme.number),
        Value::Null => ("null".to_string(), theme.muted),
        Value::Object(_) => ("{}".to_string(), theme.muted),
        Value::Array(_) => ("[]".to_string(), theme.muted),
    };
    Run(SharedString::from(text), color)
}

/// Returns line `index` of `plan`, drawn from `root`.
pub(super) fn line_element(
    plan: &Plan,
    index: usize,
    root: &Rc<Value>,
    toggle: &Toggle,
    cx: &App,
) -> AnyElement {
    let theme = *tokens(cx);
    let punctuation = |text: &str| Run(SharedString::from(text.to_owned()), theme.muted);
    let line = &plan.lines[index];
    let path = plan.path(index);
    let trailing = if line.last { "" } else { "," };
    let value = resolve(root, &path);
    if line.kind == Kind::Close {
        let bracket = match value {
            Some(Value::Array(_)) => "]",
            _ => "}",
        };
        return row(
            line.indent,
            None,
            vec![punctuation(&format!("{bracket}{trailing}"))],
        )
        .into_any_element();
    }
    let mut runs = Vec::new();
    if let Some(Segment::Key(key)) = &line.segment {
        runs.push(Run(SharedString::from(quoted(key)), theme.fg));
        runs.push(punctuation(": "));
    }
    let key = plan.key_of(&path);
    let lead = match (line.kind, value) {
        (Kind::Open { folded }, Some(container)) => {
            let (open, close, count, noun) = match container {
                Value::Object(map) => ("{", "}", map.len(), "keys"),
                Value::Array(items) => ("[", "]", items.len(), "items"),
                other => {
                    runs.push(leaf(other, cx));
                    runs.push(punctuation(trailing));
                    return copy_menu(
                        row(line.indent, None, runs).id(SharedString::from(format!("row{key}"))),
                        root.clone(),
                        path,
                    );
                }
            };
            if folded {
                runs.push(punctuation(&format!("{open} ")));
                runs.push(punctuation(&format!("… {count} {noun}")));
                runs.push(punctuation(&format!(" {close}{trailing}")));
            } else {
                runs.push(punctuation(open));
            }
            Some(chevron(!folded, key.clone(), toggle, cx))
        }
        (_, Some(value)) => {
            runs.push(leaf(value, cx));
            if !trailing.is_empty() {
                runs.push(punctuation(trailing));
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
