//! The control of one node of the form, by the type of its schema.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div,
    px,
};
use mcp_schema_form::{FormModel, FormState};

use super::ToolForm;
use super::field_row::kind_label;
use super::paths::FieldPath;
use crate::theme::tokens;
use crate::views::{mono, muted};
use groups::{array_node, object_node, one_of_node};
use leaves::{bool_node, enum_node, raw_node, text_node};

pub(super) mod groups;
mod leaves;

/// One node of the form: its schema, its value, and where it is.
#[derive(Clone, Copy)]
pub(super) struct Node<'a> {
    pub(super) model: &'a FormModel,
    pub(super) state: &'a FormState,
    pub(super) path: &'a FieldPath,
    pub(super) label: &'a str,
}

/// Returns a small muted link, `size` pixels tall, that calls `on_click`.
fn link(
    id: String,
    size: f32,
    cx: &Context<ToolForm>,
    on_click: impl Fn(&mut ToolForm, &mut Context<ToolForm>) + 'static,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .text_size(px(size))
        .text_color(tokens(cx).muted)
        .cursor_pointer()
        .on_click(cx.listener(move |form, _: &ClickEvent, _, cx| on_click(form, cx)))
}

/// Draws the control of `node`.
///
/// A nullable node carries a `null` link beside its control. While it is
/// null, it shows the word, and a link that puts the type's blank value in
/// its place.
pub(super) fn node(
    form: &mut ToolForm,
    node: Node<'_>,
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    if !node.model.meta().nullable {
        return typed_node(form, node, window, cx);
    }
    if let FormState::Null = node.state {
        return null_node(node, cx);
    }
    let control = typed_node(form, node, window, cx);
    let path = node.path.clone();
    let to_null = link(format!("null{}", path.text()), 11., cx, move |form, cx| {
        form.restructure(cx, |state, _| path.set(state, FormState::Null));
    });
    h_flex()
        .gap(px(8.))
        .items_start()
        .child(div().flex_1().min_w_0().child(control))
        .child(to_null.pt(px(6.)).child("null").test_support())
        .into_any_element()
}

/// Draws a node that is null, with the link that gives it a value.
fn null_node(node: Node<'_>, cx: &Context<ToolForm>) -> AnyElement {
    let path = node.path.clone();
    let to_value = link(
        format!("unnull{}", path.text()),
        12.,
        cx,
        move |form, cx| {
            form.restructure(cx, |state, model| {
                if let Some(blank) = path.model_in(model).map(FormState::blank) {
                    path.set(state, blank);
                }
            });
        },
    );
    h_flex()
        .gap(px(8.))
        .items_center()
        .child(mono(cx, 12., "null".to_owned()).text_color(tokens(cx).muted))
        .child(
            to_value
                .child(format!("+ Set ({})", kind_label(node.model)))
                .test_support(),
        )
        .into_any_element()
}

/// Draws the control of a node with a value, by its type.
fn typed_node(
    form: &mut ToolForm,
    node: Node<'_>,
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    match (node.model, node.state) {
        (
            FormModel::Text { .. } | FormModel::Number { .. } | FormModel::Integer { .. },
            FormState::Text(text) | FormState::Number(text) | FormState::Integer(text),
        ) => text_node(form, node.path.text(), text, window, cx),
        (FormModel::Bool { meta }, FormState::Bool(is_on)) => {
            bool_node(node.path, meta.default.as_ref(), *is_on, cx)
        }
        (FormModel::Enum { options, .. }, FormState::Enum(chosen)) => {
            let labels = options.iter().map(|option| option.label.clone().into());
            enum_node(
                form,
                node.path.text(),
                (labels.collect(), *chosen),
                window,
                cx,
            )
        }
        (FormModel::Object { fields, .. }, FormState::Object(values)) => {
            object_node(form, node.path, (fields, values), window, cx)
        }
        (FormModel::Array { items, .. }, FormState::Array(values)) => {
            array_node(form, node, (items, values), window, cx)
        }
        (FormModel::OneOf { variants, .. }, FormState::OneOf { selected, states }) => {
            one_of_node(form, node, (variants, states, *selected), window, cx)
        }
        (FormModel::Unknown { raw, .. }, FormState::Raw(text)) => {
            raw_node(form, node.path.text(), (raw, text), window, cx)
        }
        (_, FormState::Null) => muted(cx, 12., "Null").into_any_element(),
        // Every state is built from its own model, so no other pairing
        // arises; the arm exists because a match over both must be total.
        _ => muted(cx, 12., "Unsupported").into_any_element(),
    }
}
