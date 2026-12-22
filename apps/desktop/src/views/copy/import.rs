//! Reading files in: server configs to import and snapshot files to compare
//! with.

use gpui_kit::{AppContext as _, Context};

use crate::views::Workspace;

/// Why a picked file gave no snapshot to compare with.
#[derive(Debug, thiserror::Error)]
enum Unreadable {
    /// The file did not open, or is not text.
    #[error("Cannot read the file: {0}")]
    File(#[from] std::io::Error),
    /// The text is something else.
    #[error("not a snapshot file: {0}")]
    NotASnapshot(#[from] serde_json::Error),
}

/// Asks for a client configuration file and adds the servers it names.
pub fn import_config_file(cx: &mut Context<Workspace>) {
    let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Import".into()),
    });
    cx.spawn(async move |this, cx| {
        // Cancelled panel, closed channel or platform error: nothing to say.
        let Ok(Ok(Some(paths))) = paths.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        let read = cx
            .background_spawn(async move { std::fs::read_to_string(&path) })
            .await;
        match read {
            Ok(text) => {
                let _ = this.update(cx, |workspace, cx| import_config(workspace, &text, cx));
            }
            Err(error) => cx.update(|cx| {
                crate::clip::announce_nothing(format!("Cannot read the file: {error}"), cx);
            }),
        }
    })
    .detach();
}

/// Picks a snapshot file and compares the selected server with it.
///
/// The file is one exported or committed as a baseline. The change banner shows
/// how the server differs from it.
pub fn compare_snapshot_file(cx: &mut Context<Workspace>) {
    let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Compare".into()),
    });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = paths.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        let name = path
            .file_name()
            .map_or_else(|| "a file".to_owned(), |n| n.to_string_lossy().into_owned());
        let read = cx
            .background_spawn(async move {
                let text = std::fs::read_to_string(&path)?;
                Ok::<mcp_core::Snapshot, Unreadable>(serde_json::from_str(&text)?)
            })
            .await;
        match read {
            Ok(baseline) => {
                let _ = this.update(cx, |workspace, cx| {
                    workspace.state.update(cx, |state, cx| {
                        state.compare_with_snapshot(&baseline, name, cx);
                    });
                });
            }
            Err(error) => {
                cx.update(|cx| crate::clip::announce_nothing(error.to_string(), cx));
            }
        }
    })
    .detach();
}

/// Imports the servers of a client config, and says how many came in.
pub fn import_config(workspace: &Workspace, text: &str, cx: &mut Context<Workspace>) {
    match mcp_exchange::read_client_config(text) {
        Ok(config) => {
            let imported = workspace
                .state
                .update(cx, |state, cx| state.import_servers(config, cx));
            cx.spawn(async move |_, cx| {
                // Dropped only with the model, when there is no one to tell.
                let Ok(result) = imported.await else {
                    return;
                };
                for note in &result.notes {
                    tracing::warn!("import: {note}");
                }
                // The status bar is where the person who imported looks:
                // the summary, and the first problem when there was one.
                let text = match result.notes.as_slice() {
                    [] => result.summary(),
                    [only] => format!("{} · {only}", result.summary()),
                    [first, rest @ ..] => {
                        format!("{} · {first} (and {} more)", result.summary(), rest.len())
                    }
                };
                cx.update(|cx| crate::clip::announce_nothing(text, cx));
            })
            .detach();
        }
        Err(error) => crate::clip::announce_nothing(error.to_string(), cx),
    }
}
