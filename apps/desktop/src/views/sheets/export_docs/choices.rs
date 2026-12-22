//! What is chosen for a server's docs, and what was chosen last time.

use std::path::{Path, PathBuf};

use gpui_kit::{AppContext as _, Context};
use mcp_docs::Options;
use serde::{Deserialize, Serialize};

use super::ExportDocs;

/// What is kept for a server between exports.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Remembered {
    pub(super) folder: Option<PathBuf>,
    pub(super) options: Options,
}

/// Returns the settings key a server's choices are kept under.
pub(super) fn setting_key(server_id: &str) -> String {
    format!("docs-export.{server_id}")
}

/// Returns where a server's docs go before a folder was chosen:
/// `~/Documents/<server>-docs`.
fn default_folder(server: &str) -> PathBuf {
    let base = directories::UserDirs::new()
        .and_then(|directories| {
            directories
                .document_dir()
                .map(Path::to_path_buf)
                .or_else(|| Some(directories.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(mcp_docs::folder_name(server))
}

/// What is chosen now, for the server the sheet documents.
#[derive(Debug)]
pub(super) struct Choices {
    pub(super) options: Options,
    pub(super) folder: PathBuf,
    /// Whether the options or the folder were changed here.
    ///
    /// The choices read back from last time must then not replace them.
    touched_options: bool,
    touched_folder: bool,
    /// Last time's choices were read back (or there is no store to read).
    recalled: bool,
}

impl Choices {
    /// Returns the first choices for `server`, before any is read back.
    pub(super) fn new(server: &str) -> Self {
        Self {
            options: Options::default(),
            folder: default_folder(server),
            touched_options: false,
            touched_folder: false,
            recalled: false,
        }
    }
}

impl ExportDocs {
    /// Changes the choices and keeps them.
    pub(super) fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Options)) {
        edit(&mut self.choices.options);
        self.choices.touched_options = true;
        self.refresh(cx);
        self.remember(cx);
    }

    /// Reads back what was chosen for this server last time, off the UI thread.
    ///
    /// Until it is read, nothing is kept, so an early change cannot overwrite
    /// last time's folder before it is known.
    pub(super) fn recall(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            self.choices.recalled = true;
            return;
        };
        let key = setting_key(&self.server_id);
        let read = cx.background_spawn(async move { store.get_setting::<Remembered>(&key) });
        cx.spawn(async move |this, cx| {
            let remembered = read.await.ok().flatten();
            let _ = this.update(cx, |sheet, cx| {
                sheet.choices.recalled = true;
                // What the person changed while this was being read stays:
                // the read only fills in what they have not touched, and
                // the two together are kept.
                if let Some(remembered) = remembered {
                    if !sheet.choices.touched_options {
                        sheet.choices.options = remembered.options;
                    }
                    if !sheet.choices.touched_folder
                        && let Some(folder) = remembered.folder
                    {
                        sheet.choices.folder = folder;
                    }
                    sheet.refresh(cx);
                }
                if sheet.choices.touched_options || sheet.choices.touched_folder {
                    sheet.remember(cx);
                }
            });
        })
        .detach();
    }

    /// Keeps the choices for next time.
    ///
    /// A failure costs only the convenience, so it is logged, not shown.
    pub(super) fn remember(&self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone().filter(|_| self.choices.recalled) else {
            return;
        };
        let key = setting_key(&self.server_id);
        let value = Remembered {
            folder: Some(self.choices.folder.clone()),
            options: self.choices.options,
        };
        cx.background_spawn(async move {
            if let Err(error) = store.set_setting(&key, &value) {
                tracing::warn!("docs export choices were not saved: {error}");
            }
        })
        .detach();
    }

    /// Picks the folder with the system's folder picker.
    pub(super) fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            // Cancelled panel, closed channel or platform error: nothing to say.
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |sheet, cx| {
                sheet.choices.folder = folder;
                sheet.choices.touched_folder = true;
                sheet.refresh(cx);
                sheet.remember(cx);
            });
        })
        .detach();
    }
}
