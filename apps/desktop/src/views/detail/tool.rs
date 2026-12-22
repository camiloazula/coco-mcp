//! A tool's detail: its form, raw arguments or schema, with argument errors
//! above them.

use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};

use super::Parts;
use super::split::InputBody;
use super::title_block::{description, header, identifier};
use super::toolbar::{Tabs, toolbar};
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree, json_tree_rc};
use crate::views::{Workspace, tree_section};

pub(super) fn errors(cx: &Context<Workspace>, errors: &[String]) -> Option<Div> {
    (!errors.is_empty()).then(|| {
        v_flex()
            .px(px(24.))
            .pb(px(12.))
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(tokens(cx).err)
            .children(errors.iter().cloned())
    })
}

pub(super) fn tool_detail(
    workspace: &mut Workspace,
    tool: &mcp_core::Tool,
    meta: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Parts {
    let title = tool.display_name().to_owned();
    let mut pinned: Vec<AnyElement> = vec![header(cx, title, meta).into_any_element()];
    pinned.extend(description(cx, tool.description.as_deref()).map(IntoElement::into_any_element));
    pinned.extend(identifier(cx, &tool.name, tool.display_name()));
    pinned.push(toolbar(workspace, cx, Tabs::Tool, "Call").into_any_element());
    let mut body: Vec<AnyElement> = Vec::new();
    let mut fills = false;
    if workspace.selection.schema_tab {
        // Everything the server declared about the tool, foldable. Nothing
        // else in the app shows the output schema or the annotations.
        let toggle = workspace.collapse_toggle(cx);
        let folds = workspace.folds(&toggle);
        let scope = workspace.server_scope(cx);
        let key = |what: &str| format!("{what}:{scope}:{}", tool.name);
        let mut trees = vec![(
            "inputSchema".to_owned(),
            Rc::new(tool.input_schema.clone()),
            key("schema"),
        )];
        if let Some(output) = &tool.output_schema {
            trees.push((
                "outputSchema".to_owned(),
                Rc::new(output.clone()),
                key("outschema"),
            ));
        }
        if let Some(annotations) = &tool.annotations {
            trees.push((
                "annotations".to_owned(),
                Rc::new(annotations.clone()),
                key("annot"),
            ));
        }
        // Whatever else the server sent on the tool (`_meta`, icons, vendor
        // fields) is part of its declaration, so it is shown too.
        for (name, value) in &tool.extra {
            trees.push((name.clone(), Rc::new(value.clone()), key(name)));
        }
        // The one tree of a tool that declared nothing but its input schema
        // has the whole panel; several share it, each scrolling inside.
        fills = trees.len() == 1;
        let fit = if fills { Fit::Fill } else { Fit::Rows };
        body.push(
            v_flex()
                .px(px(24.))
                .py(px(16.))
                .gap(px(12.))
                .when(fills, |column| column.flex_1().min_h_0())
                .children(trees.into_iter().map(|(label, value, prefix)| {
                    let body = json_tree_rc(value.clone(), &folds, &prefix, fit, cx);
                    tree_section(
                        cx,
                        label,
                        SharedString::from(format!("{prefix}-copy")),
                        value,
                        body,
                    )
                    .when(fills, |section| section.flex_1().min_h_0())
                }))
                .into_any_element(),
        );
    } else if let Some(form) = workspace.selection.form.clone() {
        let (raw, errs) = {
            let form = form.read(cx);
            (form.raw_mode, form.errors.clone())
        };
        let fields = form.update(cx, |form, cx| {
            if raw {
                form.render_raw(cx)
            } else {
                form.render_fields(window, cx)
            }
        });
        // The raw editor has the whole panel; the fields scroll in it.
        fills = raw;
        body.push(
            div()
                .px(px(24.))
                .py(px(16.))
                .when(raw, |box_| box_.flex_1().min_h_0().flex().flex_col())
                .child(fields)
                .into_any_element(),
        );
        body.extend(errors(cx, &errs).map(IntoElement::into_any_element));
    } else {
        // No form for this schema: show it as a tree the user can fold.
        let toggle = workspace.collapse_toggle(cx);
        let scope = workspace.server_scope(cx);
        body.push(
            div()
                .px(px(24.))
                .py(px(16.))
                .child(json_tree(
                    &tool.input_schema,
                    &workspace.folds(&toggle),
                    &format!("schema:{scope}:{}", tool.name),
                    Fit::Rows,
                    cx,
                ))
                .into_any_element(),
        );
    }
    Parts {
        pinned,
        input: InputBody { views: body, fills },
    }
}
