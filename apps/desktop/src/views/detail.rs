//! Right pane: empty state and the tool / resource / prompt detail with
//! the response section underneath.

use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window, div,
};

use super::lists::list_failures::detail_note;
use crate::state::{Mode, Status};
use crate::views::Workspace;
use crate::views::content::Draw;
use declared::{prompt_detail, resource_detail};
use empty::{centered_note, empty_state};
use response::Shown;
use tool::tool_detail;

pub(super) mod banner;
pub(super) mod call;
mod declared;
mod empty;
pub mod form;
pub mod recorded_call;
mod response;
pub(super) mod server_view;
pub(super) mod split;
mod title_block;
mod tool;
mod toolbar;

/// Render the detail pane for the current selection.
pub(crate) fn render(
    ws: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let (no_servers, server, mode) = {
        let state = ws.state.read(cx);
        (
            state.servers.is_empty(),
            state
                .server()
                .map(|s| (s.record.name.clone(), s.transport(), s.status.clone())),
            state.listing.mode,
        )
    };
    if no_servers {
        return empty_state(ws, cx).into_any_element();
    }
    let Some((name, transport, status)) = server else {
        return div().into_any_element();
    };
    let meta = format!("{name} · {transport}");
    if mode == Mode::History {
        // History is read from the database, so it is shown even when
        // disconnected; only `Replay` needs a session.
        ws.sync_selection(window, cx);
        // The list column draws no rows until the stored calls are read, so
        // no call is shown beside it either, even one recorded meanwhile.
        if ws.state.read(cx).history_reading() {
            return centered_note(cx, "Reading history…");
        }
        return recorded_call::render(ws, window, cx)
            .unwrap_or_else(|| centered_note(cx, "Select a call to see it"));
    }
    // Without a session the pane is the server's settings, which the
    // workspace builds before the pane is drawn (`AppState::settings_pane`):
    // off or failed, with the failure under the fields, and while it
    // connects if they were on screen. A server connected from elsewhere
    // shows that it connects.
    if status != Status::Connected {
        return match ws.server_form() {
            Some(form) => form.into_any_element(),
            None => centered_note(cx, "Connecting…"),
        };
    }
    ws.sync_selection(window, cx);
    if mode == Mode::Server {
        return server_view::render(ws, window, cx);
    }
    let selection = {
        let state = ws.state.read(cx);
        match mode {
            Mode::Tools => state.selected_tool().cloned().map(SelectedItem::Tool),
            Mode::Resources => state
                .selected_resource()
                .cloned()
                .map(SelectedItem::Resource)
                .or_else(|| {
                    state
                        .selected_template()
                        .cloned()
                        .map(SelectedItem::Template)
                }),
            Mode::Prompts => state.selected_prompt().cloned().map(SelectedItem::Prompt),
            Mode::History | Mode::Server => None,
        }
    };
    let Parts {
        pinned,
        body,
        fills,
    } = match selection {
        Some(SelectedItem::Tool(tool)) => tool_detail(ws, &tool, &meta, window, cx),
        Some(SelectedItem::Resource(r)) => {
            let declared = serde_json::to_value(&r).unwrap_or_default();
            let facts = ResourceFacts {
                declared,
                title: r.title,
                uri: r.uri,
                name: r.name,
                description: r.description,
                mime: r.mime_type,
                size: r.size,
                concrete: true,
            };
            resource_detail(ws, facts, &meta, window, cx)
        }
        Some(SelectedItem::Template(t)) => {
            let declared = serde_json::to_value(&t).unwrap_or_default();
            let facts = ResourceFacts {
                declared,
                title: t.title,
                uri: t.uri_template,
                name: t.name,
                description: t.description,
                mime: t.mime_type,
                size: None,
                concrete: false,
            };
            resource_detail(ws, facts, &meta, window, cx)
        }
        Some(SelectedItem::Prompt(p)) => prompt_detail(ws, &p, &meta, window, cx),
        None => {
            let (failures, empty) = {
                let state = ws.state.read(cx);
                (state.list_failures(mode), state.count(mode) == Some(0))
            };
            let noun = mode.label().to_lowercase();
            // Beside a list that was read there is something to select, even
            // when the filter hides it; the list column names the failure.
            if empty && !failures.is_empty() {
                return detail_note(&noun, &failures, cx);
            }
            if empty {
                return centered_note(cx, format!("This server lists no {noun}"));
            }
            return centered_note(
                cx,
                format!("Select a {} to inspect it", noun.trim_end_matches('s')),
            );
        }
    };
    let response = {
        let toggle = ws.collapse_toggle(cx);
        let prefix = ws.response_prefix(cx);
        // Field by field, so the blob cache can be borrowed mutably beside them.
        let folds = ws.tree_folds.with(&toggle);
        let mut draw = Draw {
            folds: &folds,
            decoded: &mut ws.decoded,
        };
        let state = ws.state.read(cx);
        let open = state.response_open;
        state.response().map(|r| {
            let shown = Shown::live(r).waiting(state.response_waiting());
            response::render(shown, &prefix, &mut draw, open, cx)
        })
    };
    let (key, open) = {
        let state = ws.state.read(cx);
        (state.response_key(), state.response_open)
    };
    // The header and toolbar stay put; the tab body and the response each
    // scroll on their own below them.
    v_flex()
        .id("detail")
        .size_full()
        .min_h_0()
        .children(pinned)
        .child(split::render(
            ws,
            key,
            body,
            fills,
            response.map(|element| split::Panel { element, open }),
            window,
            cx,
        ))
        .into_any_element()
}

/// A detail's pieces: what stays above the split (header, description,
/// toolbar), and the body of the active tab under it, which scrolls, or,
/// when it `fills` (one tree), takes the height and scrolls inside.
struct Parts {
    pinned: Vec<AnyElement>,
    body: Vec<AnyElement>,
    fills: bool,
}

enum SelectedItem {
    Tool(mcp_core::Tool),
    Resource(mcp_core::Resource),
    Template(mcp_core::ResourceTemplate),
    Prompt(mcp_core::Prompt),
}

struct ResourceFacts {
    /// The resource or template as the server listed it.
    declared: serde_json::Value,
    title: Option<String>,
    uri: String,
    name: String,
    description: Option<String>,
    mime: Option<String>,
    size: Option<u64>,
    /// A concrete resource, which can be subscribed to; a template cannot.
    concrete: bool,
}
