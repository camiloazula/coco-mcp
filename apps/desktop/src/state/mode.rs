//! Which list the middle column shows.

use mcp_core::{ListKind, list_method};

/// Which list the middle column shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// `tools/list`.
    Tools,
    /// `resources/list` (+ templates).
    Resources,
    /// `prompts/list`.
    Prompts,
    /// Recorded calls of the selected server.
    History,
    /// What the server said about itself when it connected.
    ///
    /// It also shows the lists the server could not deliver, and the roots
    /// offered to it.
    Server,
}

impl From<ListKind> for Mode {
    fn from(kind: ListKind) -> Self {
        match kind {
            ListKind::Tools => Self::Tools,
            ListKind::Resources => Self::Resources,
            ListKind::Prompts => Self::Prompts,
        }
    }
}

impl Mode {
    /// All modes in sidebar order.
    pub const ALL: [Mode; 5] = [
        Mode::Tools,
        Mode::Resources,
        Mode::Prompts,
        Mode::History,
        Mode::Server,
    ];

    /// Returns the sidebar label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tools => "Tools",
            Self::Resources => "Resources",
            Self::Prompts => "Prompts",
            Self::History => "History",
            Self::Server => "Server",
        }
    }

    /// Returns the list requests whose items this mode shows.
    pub fn list_methods(self) -> &'static [&'static str] {
        match self {
            Self::Tools => &[list_method::TOOLS],
            Self::Resources => &[list_method::RESOURCES, list_method::RESOURCE_TEMPLATES],
            Self::Prompts => &[list_method::PROMPTS],
            Self::History | Self::Server => &[],
        }
    }

    /// Returns the filter placeholder.
    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Tools => "Filter tools",
            Self::Resources => "Filter resources",
            Self::Prompts => "Filter prompts",
            Self::History => "Filter calls by content",
            Self::Server => "Filter sections",
        }
    }
}
