//! The page's icons: small inline SVGs drawn in the text's colour.
//!
//! They use `stroke="currentColor"`, so they follow the theme. They fetch
//! nothing and look the same on every platform, where an emoji would not.
//!
//! Drawn for this page on a 16-unit grid. Each is hidden from screen readers,
//! since the text beside it already says what it marks.

use crate::ItemKind;

/// Returns an icon: its class and the shapes inside its `<svg>`.
fn svg(class: &str, shapes: &str) -> String {
    format!(
        "<svg class=\"i {class}\" width=\"16\" height=\"16\" viewBox=\"0 0 16 16\" fill=\"none\" \
         stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" \
         stroke-linejoin=\"round\" aria-hidden=\"true\" focusable=\"false\">{shapes}</svg>"
    )
}

/// Returns the icon that marks an item of `kind`.
///
/// A wrench for a tool, a page for a resource, braces for a template and a
/// speech bubble for a prompt.
pub(crate) fn kind(kind: ItemKind) -> String {
    match kind {
        ItemKind::Tool => svg(
            "i-tool",
            "<path d=\"M10.6 2.2a3.3 3.3 0 0 0-3.1 4.5L2.6 11.6a1.3 1.3 0 0 0 1.8 1.8l4.9-4.9\
             a3.3 3.3 0 0 0 4.5-3.1l-2 2-1.8-.4-.4-1.8z\"/>",
        ),
        ItemKind::Resource => svg(
            "i-resource",
            "<path d=\"M4 1.8h5.2l2.8 2.8v9.6H4z\"/><path d=\"M9 1.8v3h3M6 8.2h4M6 10.8h4\"/>",
        ),
        ItemKind::Template => svg(
            "i-template",
            "<path d=\"M5.8 2.2c-1.4 0-1.9.7-1.9 1.9v1.8c0 .9-.5 1.6-1.4 2.1.9.5 1.4 1.2 1.4 2.1\
             v1.8c0 1.2.5 1.9 1.9 1.9M10.2 2.2c1.4 0 1.9.7 1.9 1.9v1.8c0 .9.5 1.6 1.4 2.1\
             -.9.5-1.4 1.2-1.4 2.1v1.8c0 1.2-.5 1.9-1.9 1.9\"/>",
        ),
        ItemKind::Prompt => svg(
            "i-prompt",
            "<path d=\"M2.5 3.6c0-.6.5-1.1 1.1-1.1h8.8c.6 0 1.1.5 1.1 1.1v6.3c0 .6-.5 1.1-1.1 1.1\
             H7.2l-3 2.4v-2.4h-.6c-.6 0-1.1-.5-1.1-1.1z\"/>",
        ),
    }
}

/// Returns two links of a chain, for a permalink.
pub(crate) fn link() -> String {
    svg(
        "i-link",
        "<path d=\"M6.6 9.4l2.8-2.8M7.2 4.6l.9-.9a2.6 2.6 0 0 1 3.7 3.7l-.9.9\
         M8.8 11.4l-.9.9a2.6 2.6 0 0 1-3.7-3.7l.9-.9\"/>",
    )
}

/// Returns two overlapping sheets, for Copy.
pub(crate) fn copy() -> String {
    svg(
        "i-copy",
        "<rect x=\"5.5\" y=\"5.5\" width=\"8\" height=\"8\" rx=\"1.5\"/>\
         <path d=\"M10.5 5.5v-1.8c0-.7-.5-1.2-1.2-1.2H3.7c-.7 0-1.2.5-1.2 1.2v5.6\
         c0 .7.5 1.2 1.2 1.2h1.8\"/>",
    )
}

/// Returns a sun, shown in the dark theme: the light one is a click away.
pub(crate) fn sun() -> String {
    svg(
        "i-sun when-dark",
        "<circle cx=\"8\" cy=\"8\" r=\"2.8\"/><path d=\"M8 1.5v1.4M8 13.1v1.4M1.5 8h1.4\
         M13.1 8h1.4M3.4 3.4l1 1M11.6 11.6l1 1M3.4 12.6l1-1M11.6 4.4l1-1\"/>",
    )
}

/// Returns a crescent moon, shown in the light theme.
pub(crate) fn moon() -> String {
    svg(
        "i-moon when-light",
        "<path d=\"M13.4 9.6A5.6 5.6 0 0 1 6.4 2.6a5.6 5.6 0 1 0 7 7z\"/>",
    )
}

/// Returns a chevron for a `<summary>`, turned down when it is open.
pub(crate) fn chevron() -> String {
    svg("i-chevron", "<path d=\"M6 3.8l4.2 4.2L6 12.2\"/>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_inline_and_hidden_from_screen_readers() {
        for icon in [
            kind(ItemKind::Tool),
            kind(ItemKind::Resource),
            kind(ItemKind::Template),
            kind(ItemKind::Prompt),
            link(),
            copy(),
            sun(),
            moon(),
            chevron(),
        ] {
            assert!(icon.starts_with("<svg class=\"i "));
            assert!(icon.contains("aria-hidden=\"true\""));
            assert!(icon.contains("stroke=\"currentColor\""));
            assert!(!icon.contains("href"), "fetches nothing");
        }
    }
}
