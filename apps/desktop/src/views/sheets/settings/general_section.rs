//! The General section: theme, list names and update checks.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled, px};

use super::Settings;
use super::setting_row::{Standing, choice, note, row};
use super::switch::{Toggle, switch};
use crate::update;

/// Returns two or more options side by side, the row's control.
fn choices(options: Vec<AnyElement>) -> AnyElement {
    h_flex().gap(px(16.)).children(options).into_any_element()
}

/// Returns the rows for the theme, the list names and the update checks.
pub(super) fn general_section(sheet: &Settings, cx: &mut Context<Settings>) -> AnyElement {
    let (dark, names) = {
        let state = sheet.state.read(cx);
        (state.preferences.dark, state.preferences.display_names)
    };
    let (checks, env_off) = update::checks(cx);
    let theme = vec![
        choice(
            "theme-dark",
            "Dark",
            Standing::chosen_if(dark),
            cx,
            |this, _, cx| {
                this.set_dark(true, cx);
            },
        ),
        choice(
            "theme-light",
            "Light",
            Standing::chosen_if(!dark),
            cx,
            |this, _, cx| {
                this.set_dark(false, cx);
            },
        ),
    ];
    let list_names = vec![
        choice(
            "names-identifiers",
            "Identifiers",
            Standing::chosen_if(!names),
            cx,
            |this, _, cx| {
                this.state
                    .update(cx, |state, cx| state.set_display_names(false, cx));
            },
        ),
        choice(
            "names-display",
            "Display names",
            Standing::chosen_if(names),
            cx,
            |this, _, cx| {
                this.state
                    .update(cx, |state, cx| state.set_display_names(true, cx));
            },
        ),
    ];
    let updates = switch(
        "update-checks",
        "Update checks",
        Toggle {
            on: checks,
            enabled: !env_off,
        },
        cx,
        |next, _, cx| {
            if next != update::checks(cx).0 {
                update::toggle_checks(cx);
            }
        },
    );
    let mut updates_note = vec![note(cx, "Coco looks for a new release when it starts.")];
    if env_off {
        updates_note.push(note(
            cx,
            "Off in the environment (COCO_NO_UPDATE_CHECK or DO_NOT_TRACK).",
        ));
    }
    v_flex()
        .child(row(
            "Theme",
            vec![note(cx, "How every Coco window is drawn.")],
            choices(theme),
            cx,
        ))
        .child(row(
            "List names",
            vec![note(
                cx,
                "What the Tools, Resources and Prompts lists show.",
            )],
            choices(list_names),
            cx,
        ))
        .child(row("Update checks", updates_note, updates, cx))
        .into_any_element()
}
