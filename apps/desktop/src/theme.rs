//! Design tokens: the project's fixed palette.
//!
//! They are applied to gpui-kit's theme so library widgets match, and exposed
//! as a global for hand-drawn views.
//!
//! Every value here is part of the design; nothing is invented.

#![expect(clippy::unreadable_literal, reason = "a colour reads as RRGGBB")]

use std::borrow::Cow;

use gpui_kit::component::{ActiveTheme, Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Global, Hsla, Rgba, SharedString, Window, px, rgb, rgba};
use serde_json::json;

/// The design's colour tokens for one mode.
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    /// Window and detail pane background.
    pub bg: Hsla,
    /// Title bar, sidebar, log drawer, status bar.
    pub sunk: Hsla,
    /// All 1px borders.
    pub hair: Hsla,
    /// Primary text.
    pub fg: Hsla,
    /// Secondary text.
    pub muted: Hsla,
    /// Selection bar, primary buttons, required marker, focus, connected dot.
    pub accent: Hsla,
    /// Text on accent.
    pub on_accent: Hsla,
    /// Inputs and raw JSON blocks.
    pub field: Hsla,
    /// Row hover.
    pub hover: Hsla,
    /// Selected row.
    pub sel: Hsla,
    /// JSON string values.
    pub str: Hsla,
    /// JSON numbers.
    pub number: Hsla,
    /// Error dot and error text.
    pub err: Hsla,
    /// Whether this is the dark set.
    pub dark: bool,
}

impl Tokens {
    /// Returns the dark theme, which comes first.
    pub fn dark() -> Self {
        Self {
            bg: rgb(0x161719).into(),
            sunk: rgb(0x111214).into(),
            hair: rgb(0x26282c).into(),
            fg: rgb(0xe3e4e6).into(),
            muted: rgb(0x8a8d93).into(),
            accent: rgb(0x5fbfbf).into(),
            on_accent: rgb(0x0c1414).into(),
            field: rgb(0x1c1d20).into(),
            hover: rgba(0xffffff08).into(),
            sel: rgba(0xffffff0d).into(),
            str: rgb(0xa9c9c9).into(),
            number: rgb(0xcfd2d6).into(),
            err: rgb(0xc66a5e).into(),
            dark: true,
        }
    }

    /// Returns the light theme, which comes second.
    pub fn light() -> Self {
        Self {
            bg: rgb(0xfafafa).into(),
            sunk: rgb(0xf2f2f3).into(),
            hair: rgb(0xe0e0e3).into(),
            fg: rgb(0x2a2b2e).into(),
            muted: rgb(0x75777d).into(),
            accent: rgb(0x1f8f8f).into(),
            on_accent: rgb(0xffffff).into(),
            field: rgb(0xffffff).into(),
            hover: rgba(0x00000008).into(),
            sel: rgba(0x0000000d).into(),
            str: rgb(0x2f7d7d).into(),
            number: rgb(0x3a3b3f).into(),
            err: rgb(0xb5533f).into(),
            dark: false,
        }
    }
}

impl Global for Tokens {}

/// Returns the active token set.
pub fn tokens(cx: &App) -> &Tokens {
    cx.global::<Tokens>()
}

/// Returns the monospace family in use.
///
/// It is Geist Mono when installed, else the platform default.
pub fn mono(cx: &App) -> SharedString {
    cx.theme().mono_font_family.clone()
}

fn hex(color: Hsla) -> String {
    let Rgba {
        r: red,
        g: green,
        b: blue,
        a: alpha,
    } = color.to_rgb();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a channel is between 0 and 1"
    )]
    let byte = |channel: f32| (channel * 255.0).round() as u8;
    if alpha >= 0.999 {
        format!("#{:02x}{:02x}{:02x}", byte(red), byte(green), byte(blue))
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            byte(red),
            byte(green),
            byte(blue),
            byte(alpha)
        )
    }
}

/// Returns the gpui-kit theme JSON for one token set.
///
/// Text selection colour is the design's `rgba(90,200,200,.3)`.
fn theme_config(name: &str, theme: &Tokens, font: &str, mono: &str) -> serde_json::Value {
    json!({
        "name": name,
        "mode": if theme.dark { "dark" } else { "light" },
        "font.size": 13,
        "font.family": font,
        "mono_font.family": mono,
        "mono_font.size": 12,
        "radius": 3,
        "radius.lg": 3,
        "shadow": false,
        "colors": {
            "background": hex(theme.bg),
            "foreground": hex(theme.fg),
            "border": hex(theme.hair),
            "input.border": hex(theme.hair),
            "ring": hex(theme.accent),
            "caret": hex(theme.fg),
            "selection.background": "#5ac8c84d",
            "muted.background": hex(theme.sunk),
            "muted.foreground": hex(theme.muted),
            "accent.background": hex(theme.sel),
            "accent.foreground": hex(theme.fg),
            "primary.background": hex(theme.accent),
            "primary.foreground": hex(theme.on_accent),
            "primary.hover.background": hex(theme.accent),
            "primary.active.background": hex(theme.accent),
            "secondary.background": hex(theme.field),
            "secondary.foreground": hex(theme.fg),
            "secondary.hover.background": hex(theme.field),
            "secondary.active.background": hex(theme.field),
            "button.background": hex(theme.field),
            "button.foreground": hex(theme.fg),
            "button.hover.background": hex(theme.field),
            "button.active.background": hex(theme.field),
            "sidebar.background": hex(theme.sunk),
            "sidebar.foreground": hex(theme.fg),
            "sidebar.border": hex(theme.hair),
            "sidebar.accent.background": hex(theme.sel),
            "sidebar.accent.foreground": hex(theme.fg),
            "sidebar.primary.background": hex(theme.accent),
            "sidebar.primary.foreground": hex(theme.on_accent),
            "title_bar.background": hex(theme.sunk),
            "title_bar.border": hex(theme.hair),
            "status_bar.background": hex(theme.sunk),
            "status_bar.border": hex(theme.hair),
            "list.background": hex(theme.bg),
            "list.hover.background": hex(theme.hover),
            "list.active.background": hex(theme.sel),
            "list.active.border": hex(theme.accent),
            "list.head.background": hex(theme.sunk),
            "popover.background": hex(theme.sunk),
            "popover.foreground": hex(theme.fg),
            "tab_bar.background": hex(theme.sunk),
            "tab.background": "#00000000",
            "tab.foreground": hex(theme.muted),
            "tab.active.background": hex(theme.bg),
            "tab.active.foreground": hex(theme.fg),
            "danger.background": hex(theme.err),
            "danger.foreground": hex(theme.on_accent),
            "link": hex(theme.accent),
            "scrollbar.background": "#00000000",
            "scrollbar.thumb.background": hex(theme.hair),
            "scrollbar.thumb.hover.background": hex(theme.muted),
            "switch.background": hex(theme.hair),
            "skeleton.background": hex(theme.field),
            "table.background": hex(theme.bg),
            "table.head.background": hex(theme.sunk),
            "table.active.background": hex(theme.sel),
            "table.hover.background": hex(theme.hover),
            "table.row.border": hex(theme.hair),
            "window.border": hex(theme.hair),
        },
        // The raw JSON editor's colours, the same the JSON trees use: keys
        // in the foreground, strings and numbers in their tokens, and the
        // punctuation, `null` and comments muted. Without this section the
        // editor falls back to gpui-component's own palette, which is
        // built for a white page.
        "highlight": {
            "editor.foreground": hex(theme.fg),
            "editor.background": hex(theme.field),
            "editor.active_line.background": hex(theme.hover),
            "editor.line_number": hex(theme.muted),
            "editor.active_line_number": hex(theme.fg),
            "editor.invisible": hex(theme.hair),
            "syntax": {
                "property": { "color": hex(theme.fg) },
                "string": { "color": hex(theme.str) },
                "string.escape": { "color": hex(theme.str) },
                "number": { "color": hex(theme.number) },
                "boolean": { "color": hex(theme.number) },
                "constant": { "color": hex(theme.muted) },
                "punctuation": { "color": hex(theme.muted) },
                "comment": { "color": hex(theme.muted) },
            }
        }
    })
}

/// Bundled faces, both under the SIL Open Font License 1.1.
///
/// The licence texts are next to the files in `assets/fonts/`. Inter stands in
/// for the neo-grotesque UI face of the design; Geist Mono is the design's mono
/// face. Embedding them makes rendering identical on every platform and keeps
/// proprietary system fonts out of the app.
const BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
];
const UI_FONT: &str = "Inter";
const MONO_FONT: &str = "Geist Mono";
/// Free fallbacks, only reached if registering the bundled fonts fails.
const UI_FONTS: &[&str] = &[UI_FONT, "DejaVu Sans", "Liberation Sans"];
const MONO_FONTS: &[&str] = &[MONO_FONT, "DejaVu Sans Mono", "Liberation Mono"];

fn first_installed(candidates: &[&str], installed: &[String]) -> Option<String> {
    candidates
        .iter()
        .find(|family| installed.iter().any(|i| i == *family))
        .map(|family| (*family).to_owned())
}

/// Registers both token sets with gpui-kit and activates the dark one.
pub fn install(cx: &mut App) -> anyhow::Result<()> {
    if let Err(error) = cx.text_system().add_fonts(
        BUNDLED_FONTS
            .iter()
            .map(|font| Cow::Borrowed(*font))
            .collect(),
    ) {
        tracing::warn!("bundled fonts not registered: {error}");
    }
    let installed = cx.text_system().all_font_names();
    let font = first_installed(UI_FONTS, &installed).unwrap_or_else(|| UI_FONT.into());
    let mono = first_installed(MONO_FONTS, &installed).unwrap_or_else(|| MONO_FONT.into());
    let set = json!({
        "name": "Coco MCP",
        "author": "coco-mcp",
        "themes": [
            theme_config("Coco Dark", &Tokens::dark(), &font, &mono),
            theme_config("Coco Light", &Tokens::light(), &font, &mono),
        ]
    });
    ThemeRegistry::global_mut(cx).load_themes_from_str(&set.to_string())?;
    let (dark, light) = {
        let themes = ThemeRegistry::global(cx).themes();
        (
            themes.get("Coco Dark").cloned(),
            themes.get("Coco Light").cloned(),
        )
    };
    let (Some(dark), Some(light)) = (dark, light) else {
        anyhow::bail!("theme registration failed");
    };
    {
        let theme = Theme::global_mut(cx);
        theme.dark_theme = dark;
        theme.light_theme = light;
        // The design shows a tinted border on focus, not an outer ring.
        theme.focus_ring = false;
        theme.shadow = false;
    }
    cx.set_global(Tokens::dark());
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::global_mut(cx).focus_ring = false;
    Theme::global_mut(cx).radius = px(3.);
    Theme::global_mut(cx).radius_lg = px(3.);
    Theme::sync_base(cx);
    Ok(())
}

/// Switches between the two token sets.
pub fn set_dark(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    cx.set_global(if dark {
        Tokens::dark()
    } else {
        Tokens::light()
    });
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        window,
        cx,
    );
    Theme::global_mut(cx).focus_ring = false;
    Theme::global_mut(cx).radius = px(3.);
    Theme::global_mut(cx).radius_lg = px(3.);
    Theme::sync_base(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_tokens() {
        assert_eq!(hex(Tokens::dark().bg), "#161719");
        assert_eq!(hex(Tokens::light().accent), "#1f8f8f");
        assert_eq!(hex(Tokens::dark().sel), "#ffffff0d");
    }

    #[test]
    fn both_themes_colour_the_editor_like_the_json_trees() {
        for theme in [Tokens::dark(), Tokens::light()] {
            let config = theme_config("t", &theme, "Inter", "Geist Mono");
            let syntax = &config["highlight"]["syntax"];
            assert_eq!(config["highlight"]["editor.foreground"], hex(theme.fg));
            assert_eq!(syntax["property"]["color"], hex(theme.fg));
            assert_eq!(syntax["string"]["color"], hex(theme.str));
            assert_eq!(syntax["number"]["color"], hex(theme.number));
            assert_eq!(syntax["punctuation"]["color"], hex(theme.muted));
        }
    }

    #[test]
    fn font_selection_prefers_the_bundled_families() {
        let installed = vec![
            "Menlo".to_string(),
            "Helvetica Neue".to_string(),
            "Geist Mono".to_string(),
            "Inter".to_string(),
        ];
        assert_eq!(
            first_installed(MONO_FONTS, &installed).as_deref(),
            Some("Geist Mono")
        );
        assert_eq!(
            first_installed(UI_FONTS, &installed).as_deref(),
            Some("Inter")
        );
        // No proprietary family is ever a candidate.
        for name in [
            "Helvetica Neue",
            "Helvetica",
            "Segoe UI",
            "Menlo",
            "Consolas",
        ] {
            assert!(!UI_FONTS.contains(&name) && !MONO_FONTS.contains(&name));
        }
        assert_eq!(BUNDLED_FONTS.len(), 4);
        assert!(
            BUNDLED_FONTS
                .iter()
                .all(|font| font.starts_with(b"\0\x01\0\0")),
            "TrueType"
        );
    }
}
