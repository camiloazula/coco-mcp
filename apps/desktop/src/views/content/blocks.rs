//! Content blocks: text by its mime type, images and audio, and resource
//! links.

use gpui_kit::component::text::TextView;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    TestSupportExt as _, div, px,
};
use serde_json::Value;

use super::blob::{blob_stem, render_blob};
use super::plain::PlainText;
use super::{Draw, text_field};
use crate::clip;
use crate::theme::tokens;
use crate::views::json::{Fit, json_tree, json_tree_rc};
use crate::views::{labelled, muted};

/// A Markdown text longer than this scrolls even beside other blocks.
///
/// It is about five hundred lines, past which laying out every block costs a
/// frame.
const SCROLLED_MARKDOWN_BYTES: usize = 32 * 1024;

/// The height of a Markdown document scrolling beside other blocks.
const SCROLLED_MARKDOWN_HEIGHT: f32 = 480.;

/// Returns one MCP content block, and whether it fills the height it is given.
///
/// The block is `text`, `image`, `audio`, `resource` or `resource_link`. `lone`
/// says it is the only block, so a text may fill the height.
pub(super) fn content_block(
    block: &Value,
    prefix: &str,
    draw: &mut Draw<'_>,
    lone: bool,
    cx: &App,
) -> (AnyElement, bool) {
    let element = match block.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str).unwrap_or("");
            return render_text(text, "", prefix, draw, lone, cx);
        }
        Some("image") => {
            let data = block.get("data").and_then(Value::as_str).unwrap_or("");
            let mime = block
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("image/png");
            render_blob(data, mime, "image", prefix, draw.decoded, cx)
        }
        Some("audio") => {
            let data = block.get("data").and_then(Value::as_str).unwrap_or("");
            let mime = block
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("audio/wav");
            render_blob(data, mime, "audio", prefix, draw.decoded, cx)
        }
        Some("resource_link") => resource_link(block, prefix, cx),
        Some("resource") => {
            let inner = block.get("resource");
            let field = |name: &str| {
                inner
                    .and_then(|resource| resource.get(name))
                    .and_then(Value::as_str)
            };
            let mime = field("mimeType").unwrap_or("");
            if let Some(text) = field("text") {
                return render_text(text, mime, prefix, draw, lone, cx);
            } else if let (Some(blob), Some(inner)) = (field("blob"), inner) {
                render_blob(blob, mime, &blob_stem(inner), prefix, draw.decoded, cx)
            } else {
                json_tree(block, draw.folds, prefix, Fit::Rows, cx)
            }
        }
        _ => json_tree(block, draw.folds, prefix, Fit::Rows, cx),
    };
    (element, false)
}

/// Returns a link to a resource the server did not embed.
///
/// It says where the resource is and what it is, with the URI to copy.
pub(super) fn resource_link(block: &Value, prefix: &str, cx: &App) -> AnyElement {
    let theme = *tokens(cx);
    let uri = text_field(block, "uri").unwrap_or_default().to_owned();
    let facts: Vec<&str> = [text_field(block, "name"), text_field(block, "mimeType")]
        .into_iter()
        .flatten()
        .collect();
    let copy = clip::copy_button(
        cx,
        SharedString::from(format!("{prefix}-uri-copy")),
        "Copy the URI",
        "URI",
        SharedString::from(uri.clone()),
    );
    let body = v_flex()
        .gap(px(2.))
        .child(div().text_color(theme.fg).child(uri))
        .children(
            text_field(block, "description")
                .map(|description| muted(cx, 12., description.to_owned())),
        )
        .when(!facts.is_empty(), |element| {
            element.child(muted(cx, 11., facts.join(" · ")))
        })
        .into_any_element();
    labelled(cx, "Resource link", copy, body).into_any_element()
}

/// Whether `text`, of type `mime`, is read as JSON.
///
/// It always is under a JSON type, and never under Markdown. Otherwise it is
/// when it starts like a document or an array.
fn is_json_text(text: &str, mime: &str) -> bool {
    mime.contains("json")
        || (!mime.contains("markdown") && text.trim_start().starts_with(['{', '[']))
}

/// Draws text by mime.
///
/// - JSON becomes a tree, when the text parses as JSON under any type but
///   Markdown.
/// - Markdown is rendered.
/// - Everything else is a read-only text area.
///
/// The flag says the block fills the height it is given. A text area or a
/// document does when it is `lone`, the only block of the response.
pub(super) fn render_text(
    text: &str,
    mime: &str,
    prefix: &str,
    draw: &mut Draw<'_>,
    lone: bool,
    cx: &App,
) -> (AnyElement, bool) {
    let theme = *tokens(cx);
    if is_json_text(text, mime)
        && let Some(value) = draw.decoded.json(prefix, text)
    {
        // Parsed once while drawn, so the tree shares it without a clone.
        let fit = if lone { Fit::Fill } else { Fit::Rows };
        return (json_tree_rc(value, draw.folds, prefix, fit, cx), lone);
    }
    let shared = draw.decoded.shared(prefix, text);
    // Text is the answer itself in most tool results, so it copies as text
    // rather than only as part of the whole response.
    let copy = clip::copy_button(
        cx,
        SharedString::from(format!("{prefix}-text-copy")),
        "Copy the text",
        "text",
        shared.clone(),
    );
    let label = if mime.is_empty() { "text" } else { mime };
    if mime.contains("markdown") {
        // The text view lays out every block of a document on every frame
        // unless it scrolls, when it draws the blocks in view through a list.
        // So a document scrolls: in the whole panel when it is the response,
        // and in a box of its own beside other blocks. A short one beside
        // others is the exception, which reads better at its own height.
        let long = text.len() > SCROLLED_MARKDOWN_BYTES;
        let scrolls = lone || long;
        let view = TextView::markdown(SharedString::from(format!("{prefix}md")), shared)
            .selectable(true)
            .scrollable(scrolls);
        let body = div()
            .id(SharedString::from(format!("{prefix}mdbox")))
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(px(crate::views::BODY_LINE_HEIGHT))
            .when(lone, |block| block.flex_1().min_h_0().flex().flex_col())
            .when(!lone && long, |block| block.h(px(SCROLLED_MARKDOWN_HEIGHT)))
            .child(view)
            .test_support()
            .into_any_element();
        return (
            labelled(cx, label.to_owned(), copy, body)
                .when(lone, |block| block.flex_1().min_h_0())
                .into_any_element(),
            lone,
        );
    }
    let stamp = draw.decoded.stamp(prefix, text);
    let area = PlainText::new(format!("{prefix}area"), shared, stamp).fill(lone);
    let body = div()
        .id(SharedString::from(format!("{prefix}txt")))
        .text_color(theme.fg)
        .when(lone, |block| block.flex_1().min_h_0().flex().flex_col())
        .child(area)
        .test_support()
        .into_any_element();
    (
        labelled(cx, label.to_owned(), copy, body)
            .when(lone, |block| block.flex_1().min_h_0())
            .into_any_element(),
        lone,
    )
}
