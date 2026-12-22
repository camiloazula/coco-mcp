//! The nodes that hold other nodes: an object, an array, one of several.

use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use mcp_schema_form::{Field, FormModel, FormState, Variant};

use super::super::ToolForm;
use super::super::field_row::{kind_label, row};
use super::super::paths::FieldPath;
use super::{Node, link, node};
use crate::theme::tokens;
use crate::views::{mono, muted};

/// Draws the chevron that folds the group at `path`, with `summary` beside it.
pub(in super::super) fn fold_head(
    path: &str,
    is_open: bool,
    summary: &str,
    cx: &Context<ToolForm>,
) -> AnyElement {
    let folded_path = path.to_owned();
    let chevron = crate::views::fold_icon(is_open, cx)
        .id(SharedString::from(format!("fold{path}")))
        .cursor_pointer()
        .on_click(cx.listener(move |form, _, _, cx| {
            if !form.collapsed.remove(&folded_path) {
                form.collapsed.insert(folded_path.clone());
            }
            cx.notify();
        }))
        .test_support();
    h_flex()
        .gap(px(4.))
        .child(chevron)
        .child(mono(cx, 12., summary.to_owned()).text_color(tokens(cx).muted))
        .into_any_element()
}

/// Draws one row for each field of the object at `path`, set or not.
pub(in super::super) fn object_rows(
    form: &mut ToolForm,
    fields: &[Field],
    values: &[Option<FormState>],
    path: &FieldPath,
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for (i, (field, value)) in fields.iter().zip(values).enumerate() {
        let field_path = path.field(i, &field.name);
        let (control, clear) = match value {
            Some(state) => {
                let child = Node {
                    model: &field.model,
                    state,
                    path: &field_path,
                    label: &field.name,
                };
                let control = node(form, child, window, cx);
                let clear = (!field.required).then(|| clear_link(field_path.clone(), cx));
                (control, clear)
            }
            None => (set_link(&field.model, field_path, cx), None),
        };
        rows.push(row(cx, field, control, clear));
    }
    rows
}

/// Draws the link that takes an optional field's value away.
fn clear_link(path: FieldPath, cx: &Context<ToolForm>) -> AnyElement {
    link(format!("clear{}", path.text()), 11., cx, move |form, cx| {
        form.restructure(cx, |state, _| path.set_optional(state, None));
    })
    .child("×")
    .test_support()
    .into_any_element()
}

/// Draws the link that gives an absent field its first value.
fn set_link(model: &FormModel, path: FieldPath, cx: &Context<ToolForm>) -> AnyElement {
    link(format!("set{}", path.text()), 12., cx, move |form, cx| {
        form.restructure(cx, |state, root| {
            if let Some(field) = path.model_in(root) {
                // A default of null is no value to set; the blank one is.
                let first = match FormState::unfilled(field) {
                    FormState::Null => FormState::blank(field),
                    first => first,
                };
                path.set_optional(state, Some(first));
            }
        });
    })
    .child(format!("+ Set ({})", kind_label(model)))
    .test_support()
    .into_any_element()
}

/// Draws a nested object, which folds like a node of a JSON tree.
///
/// The top-level object never reaches here: `render_fields` draws it.
pub(super) fn object_node(
    form: &mut ToolForm,
    path: &FieldPath,
    (fields, values): (&[Field], &[Option<FormState>]),
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    if form.collapsed.contains(path.text()) {
        return fold_head(
            path.text(),
            false,
            &format!("{{ … {} keys }}", fields.len()),
            cx,
        );
    }
    let rows = object_rows(form, fields, values, path, window, cx);
    let body = v_flex()
        .gap(px(10.))
        .pl(px(16.))
        .border_l_1()
        .border_color(tokens(cx).hair)
        .when(rows.is_empty(), |element| {
            element.child(muted(cx, 12., "Empty object"))
        })
        .children(rows);
    v_flex()
        .gap(px(10.))
        .child(fold_head(path.text(), true, "{", cx))
        .child(body)
        .into_any_element()
}

/// Draws an array: a row for each item, and the link that adds one.
pub(super) fn array_node(
    form: &mut ToolForm,
    array: Node<'_>,
    (items, values): (&FormModel, &[FormState]),
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    let path = array.path;
    if form.collapsed.contains(path.text()) {
        return fold_head(
            path.text(),
            false,
            &format!("[ … {} items ]", values.len()),
            cx,
        );
    }
    let mut rows = vec![fold_head(path.text(), true, "[", cx)];
    for (i, state) in values.iter().enumerate() {
        let item = Node {
            model: items,
            state,
            path: &path.item(i),
            label: &format!("{}[{i}]", array.label),
        };
        let control = node(form, item, window, cx);
        rows.push(
            h_flex()
                .gap(px(8.))
                .items_start()
                .child(div().flex_1().min_w_0().child(control))
                .child(remove_link(path, i, cx))
                .into_any_element(),
        );
    }
    rows.push(add_link(path, cx));
    v_flex().gap(px(8.)).children(rows).into_any_element()
}

/// Draws the link that removes item `i` of the array at `path`.
fn remove_link(array: &FieldPath, i: usize, cx: &Context<ToolForm>) -> AnyElement {
    let array = array.clone();
    link(
        format!("rm{}", array.item(i).text()),
        11.,
        cx,
        move |form, cx| {
            form.restructure(cx, |state, _| {
                if let Some(FormState::Array(items)) = array.state_in(state)
                    && i < items.len()
                {
                    items.remove(i);
                }
            });
        },
    )
    .pt(px(6.))
    .child("×")
    .into_any_element()
}

/// Draws the link that adds an item to the array at `path`.
fn add_link(array: &FieldPath, cx: &Context<ToolForm>) -> AnyElement {
    let array = array.clone();
    link(format!("add{}", array.text()), 12., cx, move |form, cx| {
        form.restructure(cx, |state, model| {
            if let Some(FormModel::Array { items, .. }) = array.model_in(model)
                && let Some(FormState::Array(values)) = array.state_in(state)
            {
                values.push(FormState::unfilled(items));
            }
        });
    })
    .child("+ add item")
    .test_support()
    .into_any_element()
}

/// Draws the select of a value's possible schemas, then the chosen one's node.
pub(super) fn one_of_node(
    form: &mut ToolForm,
    one_of: Node<'_>,
    (variants, states, selected): (&[Variant], &[FormState], usize),
    window: &mut Window,
    cx: &mut Context<ToolForm>,
) -> AnyElement {
    let path = one_of.path;
    let labels = variants
        .iter()
        .map(|variant| variant.label.clone().into())
        .collect();
    let choice = (labels, Some(selected));
    let select = form
        .fields
        .select_at(&path.choice_key(), choice, window, cx);
    let chosen = select
        .read(cx)
        .selected_index(cx)
        .map_or(selected, |index| index.row);
    let inner = variants
        .get(chosen)
        .zip(states.get(chosen))
        .map(|(variant, state)| {
            let child = Node {
                model: &variant.model,
                state,
                path: &path.variant(chosen),
                label: one_of.label,
            };
            node(form, child, window, cx)
        });
    v_flex()
        .gap(px(8.))
        .child(Select::new(&select))
        .children(inner)
        .into_any_element()
}
