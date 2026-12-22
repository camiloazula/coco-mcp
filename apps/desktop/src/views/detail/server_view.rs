//! The Server view: what a server said about itself when it connected.
//!
//! It shows the answer to `initialize`, which of the server's lists came back,
//! and the roots offered to it. Every section is drawn with nothing selected;
//! selecting one in the list shows that section alone.

use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use mcp_core::{Snapshot, list_method};
use serde_json::Value;

use crate::actions::ExportDocs;
use crate::features::{Feature, Features};
use crate::state::SETTINGS_SECTION;
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree_rc};
use crate::views::{Workspace, detail_header, labelled, mono, muted, tree_section};
use roots::roots_section;
use settings_section::settings;
use snapshots::snapshots;

pub(crate) use roots::parse_roots;

mod roots;
mod settings_section;
mod snapshots;

/// Renders the Server view of the selected server.
pub(crate) fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let (snapshot, section, server_id, roots, features) = {
        let state = workspace.state.read(cx);
        let Some(server) = state.server() else {
            return div().into_any_element();
        };
        (
            server.snapshot().cloned(),
            state.selected_name(),
            server.record.id.clone(),
            server.roots.clone(),
            server.features(),
        )
    };
    // Settings needs no snapshot: a server that never connected has them.
    if section.as_deref() == Some(SETTINGS_SECTION) {
        return v_flex()
            .id("detail")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(20.))
            .child(settings(workspace, cx))
            .into_any_element();
    }
    let Some(snap) = snapshot else {
        return muted(cx, 13., "Nothing was captured from this server yet").into_any_element();
    };
    let wanted = |key: &str| section.as_deref().is_none_or(|section| section == key);
    let mut parts: Vec<AnyElement> = vec![header(&snap, cx)];
    if wanted("server") {
        let info = snap.server_info.clone();
        parts.push(tree(workspace, "Server info", &server_id, "info", info, cx));
    }
    if wanted("capabilities") {
        let capabilities = snap.capabilities.clone();
        parts.push(tree(
            workspace,
            "Capabilities",
            &server_id,
            "caps",
            capabilities,
            cx,
        ));
    }
    if let Some(text) = snap.instructions.clone().filter(|_| wanted("instructions")) {
        parts.push(instructions(text, cx));
    }
    if wanted("lists") {
        parts.push(lists(&snap, &features, cx));
    }
    if wanted("snapshots") {
        parts.push(snapshots(workspace, cx));
    }
    if wanted("roots") {
        parts.push(roots_section(
            workspace, &server_id, roots, &features, window, cx,
        ));
    }
    if wanted(SETTINGS_SECTION) {
        parts.push(settings(workspace, cx));
    }
    v_flex()
        .id("detail")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(20.))
        .children(parts)
        .into_any_element()
}

/// Returns the name, version and negotiated protocol version.
fn header(snap: &Snapshot, cx: &Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    let name = snap.server_name().unwrap_or("Unnamed server").to_owned();
    let title = match snap.server_version() {
        Some(version) => format!("{name} {version}"),
        None => name,
    };
    let protocol = mono(
        cx,
        11.,
        format!(
            "Protocol {} · {}",
            snap.protocol_version,
            mcp_core::Era::of(&snap.protocol_version).label()
        ),
    )
    .text_color(theme.muted);
    // What a server offers is what its docs say, so they are exported from
    // where it is read.
    let export = div()
        .id("server-export-docs")
        .text_size(px(12.))
        .text_color(theme.accent)
        .cursor_pointer()
        .hover(Styled::underline)
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new("Export docs  ⌘⇧E").build(window, cx)
        })
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ExportDocs), cx))
        .child("Export docs")
        .test_support();
    detail_header(
        mono(cx, 15., title)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.fg),
        h_flex()
            .gap(px(16.))
            .items_baseline()
            .child(protocol)
            .child(export),
    )
    .into_any_element()
}

/// Returns a foldable, copyable block of what `initialize` returned.
fn tree(
    workspace: &Workspace,
    label: &'static str,
    server_id: &str,
    what: &str,
    value: Value,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let toggle = workspace.collapse_toggle(cx);
    let prefix = format!("server:{server_id}:{what}");
    let value = Rc::new(value);
    let body = json_tree_rc(
        value.clone(),
        &workspace.folds(&toggle),
        &prefix,
        Fit::Rows,
        cx,
    );
    let id = SharedString::from(format!("{prefix}-copy"));
    div()
        .px(px(24.))
        .py(px(8.))
        .child(tree_section(cx, label, id, value, body))
        .into_any_element()
}

fn instructions(text: String, cx: &Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    let body = div()
        .id("server-instructions")
        .max_w(px(640.))
        .text_size(px(13.))
        .text_color(theme.fg)
        .child(text)
        .test_support()
        .into_any_element();
    div()
        .px(px(24.))
        .py(px(8.))
        .child(labelled(cx, "Instructions", div(), body))
        .into_any_element()
}

/// Returns each list a snapshot is taken with.
///
/// It says how many items came back, why the list did not, or why the server
/// does not offer it.
fn lists(snap: &Snapshot, features: &Features, cx: &Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    let rows: Vec<AnyElement> = list_method::ALL
        .iter()
        .enumerate()
        .map(|(index, method)| {
            let failure = snap
                .list_failures
                .iter()
                .find(|failure| failure.method == *method);
            let not_offered = features.get(list_feature(method)).reason();
            let (text, color) = match (failure, not_offered) {
                (Some(failure), _) => (format!("Failed · {}", failure.error), theme.err),
                (None, Some(reason)) => (reason.to_owned(), theme.muted),
                (None, None) => (format!("{} listed", listed(snap, method)), theme.fg),
            };
            h_flex()
                .id(("list-status", index))
                .gap(px(16.))
                .child(
                    mono(cx, 12., *method)
                        .w(px(200.))
                        .flex_none()
                        .text_color(theme.muted),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(color)
                        .child(text),
                )
                .test_support()
                .into_any_element()
        })
        .collect();
    let body = v_flex().gap(px(4.)).children(rows).into_any_element();
    div()
        .px(px(24.))
        .py(px(8.))
        .child(labelled(cx, "Lists", div(), body))
        .into_any_element()
}

/// Returns the feature a list belongs to.
fn list_feature(method: &str) -> Feature {
    match method {
        list_method::TOOLS => Feature::Tools,
        list_method::PROMPTS => Feature::Prompts,
        _ => Feature::Resources,
    }
}

fn listed(snap: &Snapshot, method: &str) -> usize {
    match method {
        list_method::TOOLS => snap.tools.len(),
        list_method::RESOURCES => snap.resources.len(),
        list_method::RESOURCE_TEMPLATES => snap.resource_templates.len(),
        list_method::PROMPTS => snap.prompts.len(),
        _ => 0,
    }
}
