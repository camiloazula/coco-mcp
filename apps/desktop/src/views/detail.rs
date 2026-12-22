//! The right pane: an empty state, or the selected item's detail.
//!
//! The item is a tool, a resource or a prompt, with the response section
//! underneath.

use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window, div,
};

use super::lists::list_failures::detail_note;
use crate::state::{AppState, Mode, Status};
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

/// Draws the detail pane for the current selection.
pub(crate) fn render(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let state = workspace.state.read(cx);
    if state.servers.is_empty() {
        return empty_state(workspace, cx).into_any_element();
    }
    let Some(server) = state.server() else {
        return div().into_any_element();
    };
    let meta = format!("{} · {}", server.record.name, server.transport());
    let connected = server.status == Status::Connected;
    let mode = state.listing.mode;
    if mode == Mode::History {
        return history(workspace, window, cx);
    }
    // Without a session the pane is the server's settings, which the workspace
    // builds before the pane is drawn (`AppState::settings_pane`). They show
    // when the server is off, or failed, with the failure under the fields.
    // They stay while it connects if they were on screen. A server connected
    // from elsewhere shows that it connects.
    if !connected {
        return match workspace.server_form() {
            Some(form) => form.into_any_element(),
            None => centered_note(cx, "Connecting…"),
        };
    }
    workspace.sync_selection(window, cx);
    if mode == Mode::Server {
        return server_view::render(workspace, window, cx);
    }
    let Some(selected) = selected_item(workspace.state.read(cx)) else {
        return nothing_selected(workspace.state.read(cx), cx);
    };
    let Parts { pinned, input } = match selected {
        SelectedItem::Tool(tool) => tool_detail(workspace, &tool, &meta, window, cx),
        SelectedItem::Resource(facts) => resource_detail(workspace, facts, &meta, window, cx),
        SelectedItem::Prompt(prompt) => prompt_detail(workspace, &prompt, &meta, window, cx),
    };
    let response = live_response(workspace, cx);
    let key = workspace.state.read(cx).response_key();
    // The header and toolbar stay put; the tab body and the response each
    // scroll on their own below them.
    v_flex()
        .id("detail")
        .size_full()
        .min_h_0()
        .children(pinned)
        .child(split::render(workspace, key, input, response, window, cx))
        .into_any_element()
}

/// Draws the selected call of the history, connected or not.
///
/// History is read from the database, so only `Replay` needs a session.
fn history(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    workspace.sync_selection(window, cx);
    // The list column draws no rows until the stored calls are read, so
    // no call is shown beside it either, even one recorded meanwhile.
    if workspace.state.read(cx).history_reading() {
        return centered_note(cx, "Reading history…");
    }
    recorded_call::render(workspace, window, cx)
        .unwrap_or_else(|| centered_note(cx, "Select a call to see it"))
}

/// Draws why the pane has no item: none is picked, or the list has none.
fn nothing_selected(state: &AppState, cx: &App) -> AnyElement {
    let mode = state.listing.mode;
    let failures = state.list_failures(mode);
    let is_empty = state.count(mode) == Some(0);
    let noun = mode.label().to_lowercase();
    // Beside a list that was read there is something to select, even
    // when the filter hides it; the list column names the failure.
    if is_empty && !failures.is_empty() {
        return detail_note(&noun, &failures, cx);
    }
    if is_empty {
        return centered_note(cx, format!("This server lists no {noun}"));
    }
    centered_note(
        cx,
        format!("Select a {} to inspect it", noun.trim_end_matches('s')),
    )
}

/// Draws this session's response to the selected item, if there is one.
fn live_response(workspace: &mut Workspace, cx: &Context<Workspace>) -> Option<split::Panel> {
    let toggle = workspace.collapse_toggle(cx);
    let prefix = workspace.response_prefix(cx);
    // Field by field, so the blob cache can be borrowed mutably beside them.
    let folds = workspace.tree_folds.with(&toggle);
    let mut draw = Draw {
        folds: &folds,
        decoded: &mut workspace.decoded,
    };
    let state = workspace.state.read(cx);
    let open = state.response_open;
    let shown = Shown::live(state.response()?).waiting(state.response_waiting());
    let element = response::render(shown, &prefix, &mut draw, open, cx);
    Some(split::Panel { element, open })
}

/// A detail's pieces: what stays above the split, and what is under it.
struct Parts {
    /// The header, the description and the toolbar.
    pinned: Vec<AnyElement>,
    /// The body of the active tab.
    input: split::InputBody,
}

/// The item whose detail the pane shows.
enum SelectedItem {
    Tool(mcp_core::Tool),
    /// A resource or a resource template.
    Resource(ResourceFacts),
    Prompt(mcp_core::Prompt),
}

/// Returns the item selected in the shown list.
fn selected_item(state: &AppState) -> Option<SelectedItem> {
    match state.listing.mode {
        Mode::Tools => state.selected_tool().cloned().map(SelectedItem::Tool),
        Mode::Resources => state
            .selected_resource()
            .map(ResourceFacts::from)
            .or_else(|| state.selected_template().map(ResourceFacts::from))
            .map(SelectedItem::Resource),
        Mode::Prompts => state.selected_prompt().cloned().map(SelectedItem::Prompt),
        Mode::History | Mode::Server => None,
    }
}

/// What the pane says of a resource or a resource template.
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

impl From<&mcp_core::Resource> for ResourceFacts {
    fn from(resource: &mcp_core::Resource) -> Self {
        Self {
            declared: serde_json::to_value(resource).unwrap_or_default(),
            title: resource.title.clone(),
            uri: resource.uri.clone(),
            name: resource.name.clone(),
            description: resource.description.clone(),
            mime: resource.mime_type.clone(),
            size: resource.size,
            concrete: true,
        }
    }
}

impl From<&mcp_core::ResourceTemplate> for ResourceFacts {
    fn from(template: &mcp_core::ResourceTemplate) -> Self {
        Self {
            declared: serde_json::to_value(template).unwrap_or_default(),
            title: template.title.clone(),
            uri: template.uri_template.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            mime: template.mime_type.clone(),
            size: None,
            concrete: false,
        }
    }
}
