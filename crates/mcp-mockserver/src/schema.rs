//! The two releases of the fictional server the mock serves.

/// Which tool list to serve: two versions of the same fictional server.
///
/// `mcp-diff` is exercised against them as a real upgrade (see the module
/// docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Schema {
    /// The server as first published.
    #[default]
    V1,
    /// A later release that breaks, extends and reworks parts of `V1`.
    V2,
}

impl Schema {
    /// Returns its name on the command line and in `--help`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
        }
    }

    /// Parses `v1`/`v2`, with a bare `1`/`2` accepted (case-insensitive).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "v1" | "1" => Some(Self::V1),
            "v2" | "2" => Some(Self::V2),
            _ => None,
        }
    }

    /// Reads `MCP_MOCK_SCHEMA`, defaulting to [`Schema::V1`].
    pub fn from_env() -> Self {
        std::env::var("MCP_MOCK_SCHEMA")
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
