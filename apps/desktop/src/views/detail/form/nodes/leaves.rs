//! The nodes that hold one value: text, a number, a boolean, a choice, JSON.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Editor, Input};
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    Window, div, px,
};
use mcp_schema_form::{FormModel, FormState};
use serde_json::Value;

use super::super::ToolForm;
use super::super::field_row::unknown_reason;
use super::super::paths::FieldPath;
use super::Node;
use crate::theme::tokens;
use crate::views::muted;

/// Draws the input of a text or a number, holding `text` at first.
pub(super) fn text_node(
    form: &mut ToolForm,
    node: Node<'_>,
    text: &str,
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    // A number without a schema default starts empty, not as a literal 0.
    let is_number = !matches!(node.model, FormModel::Text { .. });
    let starts_empty = is_number
        && node.model.meta().default.is_none()
        && !form.fields.texts.contains_key(node.path.text());
    let initial = if starts_empty { "" } else { text };
    let input = form.fields.input_at(node.path.text(), initial, window, cx);
    Input::new(&input)
        .id(SharedString::from(node.path.text().to_owned()))
        .h(px(26.))
        .into_any_element()
}

/// Draws the checkbox of a boolean, with its default beside it.
pub(super) fn bool_node(
    path: &FieldPath,
    default: Option<&Value>,
    is_on: bool,
    cx: &Context<ToolForm>,
) -> AnyElement {
    let hint = match default {
        Some(default) => format!("Boolean · default {default}"),
        None => "Boolean".to_owned(),
    };
    let changed_path = path.clone();
    let checkbox = Checkbox::new(SharedString::from(path.text().to_owned()))
        .checked(is_on)
        .on_change(cx.listener(move |form, is_on: &bool, _, cx| {
            form.restructure(cx, |state, _| {
                changed_path.set(state, FormState::Bool(*is_on));
            });
        }));
    h_flex()
        .gap(px(8.))
        .child(checkbox)
        .child(muted(cx, 12., hint))
        .into_any_element()
}

/// Draws the select of an enum, from its labels and the chosen one.
pub(super) fn enum_node(
    form: &mut ToolForm,
    path: &str,
    (labels, chosen): (Vec<SharedString>, Option<usize>),
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    let select = form.fields.select_at(path, (labels, chosen), window, cx);
    Select::new(&select).into_any_element()
}

/// Draws the JSON editor of a schema no form fits, and says why.
pub(super) fn raw_node(
    form: &mut ToolForm,
    path: &str,
    (schema, text): (&Value, &str),
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    let theme = *tokens(cx);
    let editor = form.fields.editor_at(path, text, window, cx);
    let why = format!("No form for this schema: {}", unknown_reason(schema));
    let field = div()
        .key_context(crate::actions::CODE_EDITOR)
        .rounded(px(3.))
        .bg(theme.field)
        .border_1()
        .border_color(theme.hair)
        .px(px(8.))
        .py(px(6.))
        .child(
            Editor::new(&editor)
                .h(px(96.))
                .appearance(false)
                .bordered(false),
        );
    v_flex()
        .gap(px(4.))
        .child(muted(cx, 11., why))
        .child(field)
        .into_any_element()
}
