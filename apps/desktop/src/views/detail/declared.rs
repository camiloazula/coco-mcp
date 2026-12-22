//! Resource, template and prompt details: arguments with suggestions,
//! subscriptions and the declaration the server listed.

use std::rc::Rc;

use gpui_kit::component::input::Input;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, px};

use super::split::InputBody;
use super::title_block::{description, header, identifier};
use super::toolbar::{Tabs, toolbar};
use super::{Parts, ResourceFacts};
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree_rc};
use crate::views::{Workspace, mono, muted, tree_section};
use arguments::{arg_row, with_suggestions};
use mcp_exchange::template_variables;
use subscription::subscription;

mod arguments;
mod subscription;

pub(super) fn resource_detail(
    workspace: &mut Workspace,
    facts: ResourceFacts,
    meta: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Parts {
    let theme = *tokens(cx);
    let mut info = vec![facts.mime.unwrap_or_else(|| "unknown type".into())];
    if let Some(size) = facts.size {
        info.push(crate::state::size_label(
            usize::try_from(size).unwrap_or(usize::MAX),
        ));
    }
    let vars = template_variables(&facts.uri);
    let watch = facts
        .concrete
        .then(|| subscription(workspace, &facts.uri, cx))
        .flatten();
    // The title where the server gave one, its name beside the type.
    if facts.title.is_some() {
        info.insert(0, facts.name.clone());
    }
    let title = facts.title.clone().unwrap_or_else(|| facts.name.clone());
    let mut pinned: Vec<AnyElement> = vec![header(cx, title, meta).into_any_element()];
    pinned.extend(description(cx, facts.description.as_deref()).map(IntoElement::into_any_element));
    pinned.push(
        v_flex()
            .px(px(24.))
            .pb(px(16.))
            .gap(px(4.))
            .child(mono(cx, 12., facts.uri.clone()).text_color(theme.fg))
            .child(muted(cx, 12., info.join(" · ")))
            .children(watch)
            .into_any_element(),
    );
    pinned.push(toolbar(workspace, cx, Tabs::Declared, "Read").into_any_element());
    let mut body: Vec<AnyElement> = Vec::new();
    if workspace.selection.schema_tab {
        let what = if facts.concrete {
            "resource"
        } else {
            "template"
        };
        body.push(declaration(workspace, facts.declared, what, &facts.uri, cx));
        return Parts {
            pinned,
            input: InputBody {
                views: body,
                fills: true,
            },
        };
    }
    if !vars.is_empty() {
        let rows: Vec<AnyElement> = vars
            .iter()
            .map(|variable| {
                let var = &variable.name;
                let input = workspace.arg_input(var, "", window, cx);
                let control = with_suggestions(
                    workspace,
                    var,
                    Input::new(&input)
                        .id(SharedString::from(format!("var-{var}")))
                        .h(px(26.))
                        .into_any_element(),
                    cx,
                );
                arg_row(cx, var, true, control)
            })
            .collect();
        let expanded = workspace.expand_template(&facts.uri, cx);
        body.push(
            v_flex()
                .px(px(24.))
                .py(px(16.))
                .gap(px(10.))
                .children(rows)
                .child(mono(cx, 11., expanded).text_color(theme.muted))
                .into_any_element(),
        );
    }
    Parts {
        pinned,
        input: InputBody {
            views: body,
            fills: false,
        },
    }
}

pub(super) fn prompt_detail(
    workspace: &mut Workspace,
    prompt: &mcp_core::Prompt,
    meta: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Parts {
    let title = prompt.display_name().to_owned();
    let mut pinned: Vec<AnyElement> = vec![header(cx, title, meta).into_any_element()];
    pinned
        .extend(description(cx, prompt.description.as_deref()).map(IntoElement::into_any_element));
    pinned.extend(identifier(cx, &prompt.name, prompt.display_name()));
    pinned.push(toolbar(workspace, cx, Tabs::Declared, "Get").into_any_element());
    let mut body: Vec<AnyElement> = Vec::new();
    if workspace.selection.schema_tab {
        let declared = serde_json::to_value(prompt).unwrap_or_default();
        body.push(declaration(workspace, declared, "prompt", &prompt.name, cx));
        return Parts {
            pinned,
            input: InputBody {
                views: body,
                fills: true,
            },
        };
    }
    let rows: Vec<AnyElement> = prompt
        .arguments
        .iter()
        .map(|argument| {
            let input = workspace.arg_input(
                &argument.name,
                argument.description.as_deref().unwrap_or(""),
                window,
                cx,
            );
            let control = with_suggestions(
                workspace,
                &argument.name,
                Input::new(&input)
                    .id(SharedString::from(format!("arg-{}", argument.name)))
                    .h(px(26.))
                    .into_any_element(),
                cx,
            );
            let label = argument.title.as_deref().unwrap_or(&argument.name);
            arg_row(cx, label, argument.required == Some(true), control)
        })
        .collect();
    body.push(
        v_flex()
            .px(px(24.))
            .py(px(16.))
            .gap(px(10.))
            .when(rows.is_empty(), |element| {
                element.child(muted(cx, 12., "No arguments"))
            })
            .children(rows)
            .into_any_element(),
    );
    Parts {
        pinned,
        input: InputBody {
            views: body,
            fills: false,
        },
    }
}

/// Returns everything the server declared about a resource, template or prompt.
///
/// It is shown as it was listed and foldable, vendor fields and `_meta`
/// included, the way a tool's Schema tab shows a tool.
pub(super) fn declaration(
    workspace: &Workspace,
    value: serde_json::Value,
    what: &str,
    name: &str,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let toggle = workspace.collapse_toggle(cx);
    let prefix = format!("decl:{}:{what}:{name}", workspace.server_scope(cx));
    let value = Rc::new(value);
    let body = json_tree_rc(
        value.clone(),
        &workspace.folds(&toggle),
        &prefix,
        Fit::Fill,
        cx,
    );
    v_flex()
        .px(px(24.))
        .py(px(16.))
        .flex_1()
        .min_h_0()
        .child(
            tree_section(
                cx,
                what.to_owned(),
                SharedString::from(format!("{prefix}-copy")),
                value,
                body,
            )
            .flex_1()
            .min_h_0(),
        )
        .into_any_element()
}
