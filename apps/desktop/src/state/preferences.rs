//! What the window remembers of the person's choices.

use gpui_kit::Context;

use super::AppState;

/// Settings key of the persisted theme choice.
pub(super) const THEME_SETTING: &str = "theme.dark";

/// Settings key of the persisted choice of display names in the lists.
pub(super) const DISPLAY_NAMES_SETTING: &str = "list.display_names";

/// A remembered on/off choice of the window.
#[derive(Debug, Clone, Copy)]
enum Flag {
    Theme,
    DisplayNames,
}

impl Flag {
    fn key(self) -> &'static str {
        match self {
            Self::Theme => THEME_SETTING,
            Self::DisplayNames => DISPLAY_NAMES_SETTING,
        }
    }

    /// What a failed write lost, for the persistence notice.
    fn what(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::DisplayNames => "list names choice",
        }
    }

    fn get(self, state: &AppState) -> bool {
        match self {
            Self::Theme => state.preferences.dark,
            Self::DisplayNames => state.preferences.display_names,
        }
    }
}

/// The choices of the person's that outlive a window.
#[derive(Debug, Clone, Copy)]
pub struct Preferences {
    /// Dark (true) or light theme.
    pub dark: bool,
    /// Whether the lists show display names.
    ///
    /// Tools, resources and prompts show the identifiers a request names
    /// otherwise.
    pub display_names: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            dark: true,
            display_names: false,
        }
    }
}

impl AppState {
    /// Flip the theme flag (the view applies it) and remember the choice.
    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.preferences.dark = dark;
        self.save_flag(Flag::Theme, cx);
        self.changed(cx);
    }

    /// Show display names in the lists, or the identifiers, and remember the
    /// choice. The selection stays on the same item: the rows and their
    /// order do not change, only what they say.
    pub fn set_display_names(&mut self, on: bool, cx: &mut Context<Self>) {
        self.preferences.display_names = on;
        self.save_flag(Flag::DisplayNames, cx);
        self.changed(cx);
    }

    fn save_flag(&mut self, flag: Flag, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let value = flag.get(self);
        self.in_background(
            move || {
                store
                    .set_setting(flag.key(), &value)
                    .map_err(|error| error.to_string())
            },
            move |state, saved, cx| {
                let saved = saved.unwrap_or_else(|| Err(format!("{} task failed", flag.what())));
                let note = format!("{} was not saved", flag.what());
                if state.note_write(&note, saved).is_none() {
                    state.changed(cx);
                } else if flag.get(state) != value {
                    // A later toggle's write may have finished first; write
                    // the current choice again so the last one wins.
                    state.save_flag(flag, cx);
                }
            },
            cx,
        );
    }
}
