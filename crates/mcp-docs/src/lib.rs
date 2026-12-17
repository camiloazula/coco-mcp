//! Static documentation of an MCP server, rendered from a [`Snapshot`]:
//! what Swagger UI is to an OpenAPI document, for the tools, resources,
//! templates and prompts a server advertises.
//!
//! The output is a folder of files that each stand alone:
//!
//! - `index.html`, one page with its styles, its small script, its icons
//!   and the server's icon inlined. It fetches nothing (its
//!   Content-Security-Policy forbids it), so it opens from disk, an e-mail
//!   or any static host.
//! - `spec.json`, the snapshot exactly as File > Export Snapshot writes it,
//!   so a published spec is also a baseline `coco-mcp --cli diff` and
//!   "Compare with Snapshot File…" can read.
//!
//! The page is written by hand rather than through a template engine: it is
//! one document of a few dozen element kinds, every string in it goes
//! through one escape, and a template crate would add a build-time macro
//! dependency for that alone. Descriptions are Markdown, rendered by the
//! `markdown` crate with raw HTML and dangerous link protocols refused,
//! because a server's text is untrusted.
//!
//! UI-free: must never depend on `gpui` or `gpui-kit`.

#![forbid(unsafe_code)]
// unwrap()/expect() are denied in shipped code but fine inside tests.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod anchors;
mod caps;
mod html;
mod icons;
mod readiness;
mod readme;
mod schema;
mod text;
mod tidy;
mod uri_template;

use std::path::Path;

use mcp_core::Snapshot;
use serde::{Deserialize, Serialize};

pub use readiness::{Gap, ItemKind, Readiness, readiness};
pub use schema::{Param, example_value, params};

/// The page's file name.
pub const HTML_FILE: &str = "index.html";
/// The spec's file name.
pub const SPEC_FILE: &str = "spec.json";
/// The Markdown file: named so a folder committed to a repository shows it.
pub const MARKDOWN_FILE: &str = "README.md";

/// What the page documents. Every part is on unless turned off; a list the
/// server has nothing in is left out whatever its switch says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sections {
    /// The server's `instructions`, under the title.
    pub instructions: bool,
    /// Tools.
    pub tools: bool,
    /// Concrete resources.
    pub resources: bool,
    /// Resource templates.
    pub templates: bool,
    /// Prompts.
    pub prompts: bool,
    /// The capabilities the server declared, in the overview.
    pub capabilities: bool,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            instructions: true,
            tools: true,
            resources: true,
            templates: true,
            prompts: true,
            capabilities: true,
        }
    }
}

/// Which files an export writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Formats {
    /// `index.html`.
    pub html: bool,
    /// `README.md`.
    pub markdown: bool,
    /// `spec.json`.
    pub spec: bool,
}

impl Default for Formats {
    fn default() -> Self {
        Self {
            html: true,
            markdown: true,
            spec: true,
        }
    }
}

impl Formats {
    /// The names of the files these formats write, in the order they are
    /// written.
    pub fn file_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.html {
            names.push(HTML_FILE);
        }
        if self.markdown {
            names.push(MARKDOWN_FILE);
        }
        if self.spec {
            names.push(SPEC_FILE);
        }
        names
    }
}

/// Everything an export is asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    /// What the page documents.
    pub sections: Sections,
    /// Which files are written.
    pub formats: Formats,
}

/// One file of an export, before it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFile {
    /// Its name in the folder: [`HTML_FILE`] or [`SPEC_FILE`].
    pub name: &'static str,
    /// Its text.
    pub contents: String,
}

/// The files `options` asks for, rendered from `snapshot`.
pub fn render(snapshot: &Snapshot, options: &Options) -> Vec<DocFile> {
    let mut files = Vec::new();
    if options.formats.html {
        files.push(DocFile {
            name: HTML_FILE,
            contents: html::page(snapshot, &options.sections, options.formats.spec),
        });
    }
    if options.formats.markdown {
        files.push(DocFile {
            name: MARKDOWN_FILE,
            contents: readme::document(snapshot, &options.sections, options.formats.spec),
        });
    }
    if options.formats.spec {
        files.push(DocFile {
            name: SPEC_FILE,
            contents: spec_json(snapshot),
        });
    }
    files
}

/// The documentation page on its own, with no `spec.json` beside it to
/// link to.
pub fn html(snapshot: &Snapshot, sections: &Sections) -> String {
    html::page(snapshot, sections, false)
}

/// The spec: the snapshot as File > Export Snapshot writes it.
pub fn spec_json(snapshot: &Snapshot) -> String {
    mcp_exchange::snapshot_json(snapshot)
}

/// A folder name for a server's docs: `weather-docs`.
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

/// Which of `names` already exist in `dir`, and would be replaced.
pub fn existing(dir: &Path, names: &[&'static str]) -> Vec<&'static str> {
    names
        .iter()
        .copied()
        .filter(|name| dir.join(name).exists())
        .collect()
}

/// Write `files` into `dir`, creating it when missing. Only these files are
/// written; nothing else in the folder is touched. Blocking.
pub fn write(dir: &Path, files: &[DocFile]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for file in files {
        std::fs::write(dir.join(file.name), &file.contents)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_slugs() {
        assert_eq!(folder_name("Weather API"), "weather-api-docs");
        assert_eq!(folder_name("  "), "mcp-docs");
        assert_eq!(folder_name("mcp_mockserver"), "mcp-mockserver-docs");
    }

    #[test]
    fn options_read_back_with_missing_fields() {
        let options: Options = serde_json::from_str(r#"{"sections":{"prompts":false}}"#).unwrap();
        assert!(!options.sections.prompts);
        assert!(options.sections.tools);
        assert_eq!(options.formats, Formats::default());
    }

    #[test]
    fn writes_only_the_files_asked_for() {
        let dir = std::env::temp_dir().join(format!("mcp-docs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("keep.txt"), "mine").unwrap();
        std::fs::write(dir.join(SPEC_FILE), "old").unwrap();
        assert_eq!(existing(&dir, &[HTML_FILE, SPEC_FILE]), vec![SPEC_FILE]);
        let files = vec![DocFile {
            name: SPEC_FILE,
            contents: "new".into(),
        }];
        write(&dir, &files).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(SPEC_FILE)).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(dir.join("keep.txt")).unwrap(),
            "mine"
        );
        assert!(!dir.join(HTML_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
