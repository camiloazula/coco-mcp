//! Writing the files: the export, and the preview.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, Context, DismissEvent};

use super::ExportDocs;

/// Whether files are being written, and how it last went.
#[derive(Debug, Default)]
pub(super) struct Writing {
    pub(super) is_running: bool,
    /// Why the last export or preview failed.
    pub(super) error: Option<String>,
}

/// Returns the folder a preview is written to, apart from the chosen one.
fn preview_folder(server: &str) -> PathBuf {
    std::env::temp_dir()
        .join("coco-docs-preview")
        .join(mcp_docs::folder_name(server))
}

impl ExportDocs {
    /// Writes the files into the chosen folder, then closes.
    ///
    /// It says where they went, with a way to open them.
    pub(super) fn export(&mut self, cx: &mut Context<Self>) {
        if self.writing.is_running || self.choices.options.formats.file_names().is_empty() {
            return;
        }
        self.writing.is_running = true;
        self.writing.error = None;
        cx.notify();
        let (snapshot, options, folder) = (
            self.snapshot.clone(),
            self.choices.options,
            self.choices.folder.clone(),
        );
        let task = cx.background_spawn(async move {
            let files = mcp_docs::render(&snapshot, &options);
            mcp_docs::write(&folder, &files).map(|()| files.len())
        });
        let folder = self.choices.folder.clone();
        let page = self
            .choices
            .options
            .formats
            .html
            .then(|| folder.join(mcp_docs::HTML_FILE));
        cx.spawn(async move |this, cx| {
            let written = task.await;
            let _ = this.update(cx, |sheet, cx| {
                sheet.writing.is_running = false;
                match written {
                    Ok(count) => {
                        let name = folder.file_name().map_or_else(
                            || folder.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        let files = if count == 1 { "file" } else { "files" };
                        crate::clip::announce_written(
                            format!("Exported {count} {files} to {name}"),
                            folder,
                            page,
                            cx,
                        );
                        cx.emit(DismissEvent);
                    }
                    Err(error) => {
                        sheet.writing.error = Some(format!("Export failed: {error}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Writes the page alone to a folder of its own, for the browser.
    ///
    /// It then opens the page there. The chosen folder is not touched.
    pub(super) fn preview(&mut self, cx: &mut Context<Self>) {
        if self.writing.is_running {
            return;
        }
        self.writing.error = None;
        let (snapshot, sections) = (self.snapshot.clone(), self.choices.options.sections);
        let folder = preview_folder(&self.server_name);
        let task = cx.background_spawn(async move {
            let page = mcp_docs::DocFile {
                name: mcp_docs::HTML_FILE,
                contents: mcp_docs::html(&snapshot, sections),
            };
            mcp_docs::write(&folder, &[page])?;
            let path = folder.join(mcp_docs::HTML_FILE);
            open::that_detached(&path)?;
            Ok::<_, std::io::Error>(())
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = task.await {
                let _ = this.update(cx, |sheet, cx| {
                    sheet.writing.error = Some(format!("Preview failed: {error}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
