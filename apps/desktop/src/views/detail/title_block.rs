//! The title block of a detail: its name, its identifier and its description.

use gpui_kit::{AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, Styled, div, px};

use crate::theme::tokens;
use crate::views::{Workspace, detail_header, mono};

pub(super) fn header(cx: &Context<Workspace>, title: String, meta: &str) -> Div {
    let theme = *tokens(cx);
    detail_header(
        mono(cx, 15., title)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.fg),
        mono(cx, 11., meta.to_owned()).text_color(theme.muted),
    )
}

/// Returns the name a request uses, drawn as a resource's URI is.
///
/// It goes under a heading that shows a display name in its place. Nothing when
/// the two are the same.
pub(super) fn identifier(cx: &Context<Workspace>, id: &str, shown: &str) -> Option<AnyElement> {
    (id != shown).then(|| {
        div()
            .px(px(24.))
            .pb(px(16.))
            .child(mono(cx, 12., id.to_owned()).text_color(tokens(cx).fg))
            .into_any_element()
    })
}

pub(super) fn description(cx: &Context<Workspace>, text: Option<&str>) -> Option<Div> {
    text.map(|text| {
        div()
            .px(px(24.))
            .pb(px(16.))
            .text_color(tokens(cx).muted)
            .max_w(px(640.))
            .child(text.to_owned())
    })
}
