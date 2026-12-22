//! The snapshots stored for a server, and the pickers that compare two.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt as _, div, px,
};
use mcp_store::SnapshotSummary;

use crate::state::{Picked, Side};
use crate::theme::tokens;
use crate::views::copy::import::compare_snapshot_file;
use crate::views::detail::banner;
use crate::views::detail::recorded_call::when_label;
use crate::views::{Workspace, labelled, mono, muted, text_tab};

/// Draws the snapshots stored for the server, and the diff of the two picked.
pub(super) fn snapshots(workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let Some(server) = workspace.state.read(cx).server() else {
        return div().into_any_element();
    };
    let listed = server.stored_snapshots.listed.clone().unwrap_or_default();
    let picked = server.stored_snapshots.picked.clone();
    let rows: Vec<AnyElement> = listed
        .iter()
        .enumerate()
        .map(|(index, stored)| snapshot_row(index, stored, &picked, cx))
        .collect();
    let compare_file = text_tab(cx, "Compare with a file…", false)
        .id("compare-file")
        .on_click(cx.listener(|_, _, _, cx| compare_snapshot_file(cx)))
        .test_support();
    let body = v_flex()
        .gap(px(8.))
        .child(v_flex().gap(px(4.)).children(rows))
        .child(comparison(workspace, listed.len(), cx))
        .child(h_flex().child(compare_file))
        .into_any_element();
    div()
        .px(px(24.))
        .py(px(8.))
        .child(labelled(cx, "Snapshots", div(), body))
        .into_any_element()
}

/// Draws one stored snapshot: its time, its digest and its two picks.
fn snapshot_row(
    index: usize,
    stored: &SnapshotSummary,
    picked: &Picked,
    cx: &Context<Workspace>,
) -> AnyElement {
    let theme = *tokens(cx);
    let digest: String = stored.digest.chars().take(12).collect();
    h_flex()
        .id(("snapshot", index))
        .gap(px(16.))
        .items_center()
        .child(
            mono(cx, 12., when_label(stored.taken_at))
                .w(px(160.))
                .flex_none()
                .text_color(theme.fg),
        )
        .child(mono(cx, 11., digest).flex_1().text_color(theme.muted))
        .child(pick_button(index, stored, Side::Older, picked, cx))
        .child(pick_button(index, stored, Side::Newer, picked, cx))
        .test_support()
        .into_any_element()
}

/// Draws the button that compares from or to a stored snapshot.
fn pick_button(
    index: usize,
    stored: &SnapshotSummary,
    side: Side,
    picked: &Picked,
    cx: &Context<Workspace>,
) -> impl IntoElement {
    let (id, label) = match side {
        Side::Older => ("snap-from", "From"),
        Side::Newer => ("snap-to", "To"),
    };
    let is_picked = picked.id(side) == Some(stored.id.as_str());
    let snapshot = stored.id.clone();
    text_tab(cx, label, is_picked)
        .id((id, index))
        .on_click(cx.listener(move |workspace, _, _, cx| {
            let snapshot = snapshot.clone();
            workspace
                .state
                .update(cx, |state, cx| state.pick_snapshot(side, snapshot, cx));
        }))
        .test_support()
}

/// Draws the diff of the two picked snapshots, in the change banner's terms.
fn comparison(workspace: &Workspace, listed: usize, cx: &Context<Workspace>) -> AnyElement {
    let theme = *tokens(cx);
    let diff = workspace
        .state
        .read(cx)
        .server()
        .and_then(|server| server.stored_snapshots.diff.as_ref());
    match diff {
        Some(Ok(diff)) => {
            let color = if diff.has_breaking() {
                theme.err
            } else {
                theme.accent
            };
            let changes: Vec<AnyElement> = diff
                .changes()
                .iter()
                .enumerate()
                .map(|(index, change)| banner::change_row(workspace, index, change, cx))
                .collect();
            v_flex()
                .gap(px(4.))
                .child(
                    mono(cx, 11., diff.summary())
                        .id("snapshot-summary")
                        .text_color(color)
                        .test_support(),
                )
                .children(changes)
                .into_any_element()
        }
        Some(Err(error)) => div()
            .text_size(px(12.))
            .text_color(theme.err)
            .child(error.to_string())
            .into_any_element(),
        None if listed < 2 => muted(
            cx,
            12.,
            "Two stored snapshots are needed to compare; one is stored whenever a \
             connect finds the server changed.",
        )
        .into_any_element(),
        None => muted(cx, 12., "Comparing…").into_any_element(),
    }
}
