//! What an export is asked for: its sections and its formats.

use serde::{Deserialize, Serialize};

use crate::{HTML_FILE, MARKDOWN_FILE, SPEC_FILE};

/// What the page documents.
///
/// Every part is on unless turned off; a list the server has nothing in is left
/// out whatever its switch says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each section is switched on its own, and stored by its name"
)]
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
    /// Returns the names of the files these formats write, in the order they are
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
