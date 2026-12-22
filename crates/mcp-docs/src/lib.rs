//! Static documentation of an MCP server, rendered from a [`Snapshot`].
//!
//! What Swagger UI is to an `OpenAPI` document, this is to the tools,
//! resources, templates and prompts a server advertises.
//!
//! The output is a folder of files that each stand alone:
//!
//! - `index.html`, one page with its styles, its small script, its icons and
//!   the server's icon inlined. It fetches nothing (its Content-Security-Policy
//!   forbids it), so it opens from disk, an e-mail or any static host.
//! - `spec.json`, the snapshot exactly as File > Export Snapshot writes it. A
//!   published spec is therefore also a baseline that `coco-mcp --cli diff` and
//!   "Compare with Snapshot File…" can read.
//!
//! The page is written by hand rather than through a template engine. It is one
//! document of a few dozen element kinds, and every string in it goes through
//! one escape. A template crate would add a build-time macro dependency for
//! that alone.
//!
//! Descriptions are Markdown, rendered by the `markdown` crate with raw HTML
//! and dangerous link protocols refused, because a server's text is untrusted.
//!
//! UI-free: must never depend on `gpui` or `gpui-kit`.

#![forbid(unsafe_code)]

mod anchors;
mod capabilities;
mod doc_file;
mod html;
mod icons;
mod options;
mod readiness;
mod readme;
mod schema;
mod text;
mod tidy;

use mcp_core::Snapshot;

pub use doc_file::{DocFile, existing, folder_name, write};
pub use options::{Formats, Options, Sections};
pub use readiness::{Gap, ItemKind, Readiness, readiness};
pub use schema::{Param, example_value, params};

/// The page's file name.
pub const HTML_FILE: &str = "index.html";
/// The spec's file name.
pub const SPEC_FILE: &str = "spec.json";
/// The Markdown file: named so a folder committed to a repository shows it.
pub const MARKDOWN_FILE: &str = "README.md";

/// Returns the files `options` asks for, rendered from `snapshot`.
pub fn render(snapshot: &Snapshot, options: &Options) -> Vec<DocFile> {
    let mut files = Vec::new();
    if options.formats.html {
        files.push(DocFile {
            name: HTML_FILE,
            contents: html::page(snapshot, options.sections, options.formats.spec),
        });
    }
    if options.formats.markdown {
        files.push(DocFile {
            name: MARKDOWN_FILE,
            contents: readme::document(snapshot, options.sections, options.formats.spec),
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

/// Returns the documentation page on its own, with no `spec.json` beside it to
/// link to.
pub fn html(snapshot: &Snapshot, sections: Sections) -> String {
    html::page(snapshot, sections, false)
}

/// Returns the spec: the snapshot as File > Export Snapshot writes it.
pub fn spec_json(snapshot: &Snapshot) -> String {
    mcp_exchange::snapshot_json(snapshot)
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
