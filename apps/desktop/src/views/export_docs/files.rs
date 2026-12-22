//! Reading and keeping the choices, and writing the files: the export,
//! the preview and the folder picker.

use gpui_kit::{AppContext as _, Context, DismissEvent};

use super::{ExportDocs, Remembered, preview_folder, setting_key};

impl ExportDocs {
    /// Read back what was chosen for this server last time, off the UI
    /// thread. Until it is read, nothing is kept, so an early change cannot
    /// overwrite last time's folder before it is known.
    pub(super) fn recall(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            self.recalled = true;
            return;
        };
        let key = setting_key(&self.server_id);
        let read = cx.background_spawn(async move { store.get_setting::<Remembered>(&key) });
        cx.spawn(async move |this, cx| {
            let remembered = read.await.ok().flatten();
            let _ = this.update(cx, |sheet, cx| {
                sheet.recalled = true;
                // What the person changed while this was being read stays:
                // the read only fills in what they have not touched, and
                // the two together are kept.
                if let Some(remembered) = remembered {
                    if !sheet.touched_options {
                        sheet.options = remembered.options;
                    }
                    if !sheet.touched_folder
                        && let Some(folder) = remembered.folder
                    {
                        sheet.folder = folder;
                    }
                    sheet.refresh(cx);
                }
                if sheet.touched_options || sheet.touched_folder {
                    sheet.remember(cx);
                }
            });
        })
        .detach();
    }

    /// Keep the choices for next time. A failure costs only the convenience,
    /// so it is logged, not shown.
    pub(super) fn remember(&self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone().filter(|_| self.recalled) else {
            return;
        };
        let key = setting_key(&self.server_id);
        let value = Remembered {
            folder: Some(self.folder.clone()),
            options: self.options,
        };
        cx.background_spawn(async move {
            if let Err(e) = store.set_setting(&key, &value) {
                tracing::warn!("docs export choices were not saved: {e}");
            }
        })
        .detach();
    }

    /// Pick the folder with the system's folder picker.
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
                sheet.folder = folder;
                sheet.touched_folder = true;
                sheet.refresh(cx);
                sheet.remember(cx);
            });
        })
        .detach();
    }

    /// Write the files into the chosen folder, then close and say where they
    /// went, with a way to open them.
    pub(super) fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.options.formats.file_names().is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (snapshot, options, folder) =
            (self.snapshot.clone(), self.options, self.folder.clone());
        let task = cx.background_spawn(async move {
            let files = mcp_docs::render(&snapshot, &options);
            mcp_docs::write(&folder, &files).map(|()| files.len())
        });
        let folder = self.folder.clone();
        let page = self
            .options
            .formats
            .html
            .then(|| folder.join(mcp_docs::HTML_FILE));
        cx.spawn(async move |this, cx| {
            let written = task.await;
            let _ = this.update(cx, |sheet, cx| {
                sheet.busy = false;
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
                    Err(e) => {
                        sheet.error = Some(format!("Export failed: {e}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Write the page alone to a folder of its own and open it in the
    /// browser. The chosen folder is not touched.
    pub(super) fn preview(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        let (snapshot, sections) = (self.snapshot.clone(), self.options.sections);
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
            if let Err(e) = task.await {
                let _ = this.update(cx, |sheet, cx| {
                    sheet.error = Some(format!("Preview failed: {e}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
