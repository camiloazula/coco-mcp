//! The files of an export, and the folder they are written to.

use std::path::Path;

/// One file of an export, before it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFile {
    /// Its name in the folder: [`HTML_FILE`](crate::HTML_FILE) or [`SPEC_FILE`](crate::SPEC_FILE).
    pub name: &'static str,
    /// Its text.
    pub contents: String,
}

/// Returns a folder name for a server's docs: `weather-docs`.
pub fn folder_name(server: &str) -> String {
    let mut stem = String::new();
    for ch in server.chars() {
        if ch.is_alphanumeric() {
            stem.extend(ch.to_lowercase());
        } else if !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "mcp-docs".to_owned()
    } else {
        format!("{stem}-docs")
    }
}

/// Returns which of `names` already exist in `dir`, and would be replaced.
pub fn existing(dir: &Path, names: &[&'static str]) -> Vec<&'static str> {
    names
        .iter()
        .copied()
        .filter(|name| dir.join(name).exists())
        .collect()
}

/// Writes `files` into `dir`, creating it when missing.
///
/// Only these files are written; nothing else in the folder is touched.
/// Blocking.
pub fn write(dir: &Path, files: &[DocFile]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for file in files {
        std::fs::write(dir.join(file.name), &file.contents)?;
    }
    Ok(())
}
