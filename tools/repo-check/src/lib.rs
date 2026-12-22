//! Reads the repository for the tests that hold it to `GUIDELINES.md`.
//!
//! Each test under `tests/` checks one kind of rule. They read files, start no
//! process and need no network.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The generated page, which no person writes or reads as prose.
const GENERATED_PAGE: &str = "THIRD-PARTY-NOTICES.md";

/// Returns the repository's root, two folders above this package.
pub fn repository_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap_or(root)
}

/// Returns `path` as the repository names it, from its root and with `/`.
pub fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Returns every file under `folder` with `extension`, sorted.
///
/// A folder named in `skipped`, and one whose name starts with a dot, is not
/// read.
pub fn files_under(folder: &Path, extension: &str, skipped: &[&str]) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut entries = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if !name.starts_with('.') && !skipped.contains(&name.as_ref()) {
                found.extend(files_under(&path, extension, skipped)?);
            }
        } else if path.extension().is_some_and(|found| found == extension) {
            found.push(path);
        }
    }
    Ok(found)
}

/// Returns every Markdown page people read, each with its text.
///
/// The pages are those at the root and under `docs/`. The generated notices
/// are not one of them.
pub fn pages(root: &Path) -> io::Result<Vec<(String, String)>> {
    let mut files = files_under(&root.join("docs"), "md", &[])?;
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
    files.sort();
    files
        .into_iter()
        .map(|path| Ok((relative_path(root, &path), fs::read_to_string(&path)?)))
        .filter(|page| !matches!(page, Ok((name, _)) if name == GENERATED_PAGE))
        .collect()
}
