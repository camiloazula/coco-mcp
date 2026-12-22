//! The Rust files the scan reads, and which of them are test code.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use coco_repo_check::{files_under, relative_path};

use crate::items::{TestModule, test_modules};

/// The folders scanned, from the repository's root.
const ROOTS: [&str; 3] = ["crates", "apps", "tools"];

/// The folders never scanned: build output, and data that tests read.
const SKIPPED_FOLDERS: [&str; 3] = ["target", "fixtures", "assets"];

/// A Rust file of the workspace, or a planted one.
pub(crate) struct SourceFile {
    /// Its path from the repository's root, with `/` between folders.
    pub(crate) path: String,
    /// The folder of its package, such as `crates/mcp-core`.
    pub(crate) package: String,
    /// What the file holds.
    pub(crate) text: String,
}

impl SourceFile {
    /// Creates the file at `path`, whose package is its first two folders.
    pub(crate) fn new(path: &str, text: &str) -> Self {
        let package: Vec<&str> = path.split('/').take(2).collect();
        Self {
            path: path.to_owned(),
            package: package.join("/"),
            text: text.to_owned(),
        }
    }

    /// Returns the file's name, without its folders.
    pub(crate) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// Returns the folder the comment rules count this file under.
    ///
    /// It is the package's `src` or `tests`, and for a tool the whole package.
    pub(crate) fn comment_folder(&self) -> String {
        let inner = self.path[self.package.len()..].trim_start_matches('/');
        match inner.split_once('/') {
            Some((part, _)) if !self.package.starts_with("tools/") => {
                format!("{}/{part}", self.package)
            }
            _ => self.package.clone(),
        }
    }
}

/// Returns every Rust file under [`ROOTS`].
pub(crate) fn workspace_sources(root: &Path) -> Vec<SourceFile> {
    ROOTS
        .iter()
        .flat_map(|top| {
            files_under(&root.join(top), "rs", &SKIPPED_FOLDERS).expect("a source folder")
        })
        .map(|path| {
            let text = fs::read_to_string(&path).expect("a source file");
            SourceFile::new(&relative_path(root, &path), &text)
        })
        .collect()
}

/// Returns the paths of the test files among `files`.
///
/// A test file is one of these:
/// - a file under a `tests` folder, or named `tests.rs`;
/// - the file of an out-of-line `#[cfg(test)] mod`, and those in its folder.
pub(crate) fn test_files(files: &[(SourceFile, syn::File)]) -> BTreeSet<String> {
    let declared: Vec<String> = files
        .iter()
        .flat_map(|(file, syntax)| {
            let folder = module_folder(&file.path);
            test_modules(&syntax.items)
                .into_iter()
                .map(move |TestModule(name)| format!("{folder}/{name}"))
        })
        .collect();
    files
        .iter()
        .map(|(file, _)| file.path.clone())
        .filter(|path| {
            path.ends_with("/tests.rs")
                || path.contains("/tests/")
                || declared.iter().any(|module| {
                    path.strip_prefix(module.as_str())
                        .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
                })
        })
        .collect()
}

/// Returns the folder the out-of-line modules of the file at `path` are in.
///
/// It is the file's own folder for a `mod.rs`, `lib.rs` or `main.rs`, and a
/// folder named after the file for any other.
fn module_folder(path: &str) -> String {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    match name {
        "mod.rs" | "lib.rs" | "main.rs" => parent.to_owned(),
        _ => format!("{parent}/{}", name.trim_end_matches(".rs")),
    }
}
