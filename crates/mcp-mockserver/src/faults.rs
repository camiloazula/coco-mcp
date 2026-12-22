//! The ways the mock misbehaves, each a command-line switch.

/// Ways the server misbehaves.
///
/// The list faults leave the capability that advertises the list declared;
/// tools, prompts and resource reads are unaffected by all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of the command line, given on its own"
)]
pub struct Faults {
    /// `resources/templates/list` answers method-not-found, as from a server
    /// that never implemented templates.
    pub no_templates: bool,
    /// `resources/list` answers an internal error, as from a server whose
    /// resource backend is down.
    pub broken_resources: bool,
    /// `resources/list` never answers.
    ///
    /// This is a server that hangs on a backend that stopped responding.
    /// `broken_resources` wins when both are set.
    pub stalled_resources: bool,
    /// `ping` never answers, as from a server that stopped responding while its
    /// transport stayed open.
    ///
    /// Every other request still answers.
    pub ignore_pings: bool,
    /// `resources/list` answers one page at a time with a `nextCursor`.
    ///
    /// A page is [`PAGE_SIZE`](crate::PAGE_SIZE) resources. A server with a
    /// long list does this.
    pub paged_resources: bool,
    /// `server/discover` answers method-not-found and 2026-07-28 is not
    /// supported.
    ///
    /// This is a server that only knows the `initialize` handshake.
    pub legacy_only: bool,
    /// Only 2026-07-28 is supported, so the `initialize` handshake is
    /// refused.
    pub modern_only: bool,
    /// `server/discover` answers, but only versions up to 2025-11-25 are
    /// supported.
    ///
    /// This is a server that added discovery before the version that needs it.
    pub legacy_versions: bool,
}

impl Faults {
    /// Parses a comma-separated list of the fault flags without their dashes.
    ///
    /// `no-templates,broken-resources` is one. `None` for a name it does not
    /// know.
    pub fn parse(text: &str) -> Option<Self> {
        let mut faults = Self::default();
        for name in text.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            match name {
                "no-templates" => faults.no_templates = true,
                "broken-resources" => faults.broken_resources = true,
                "stalled-resources" => faults.stalled_resources = true,
                "ignore-pings" => faults.ignore_pings = true,
                "paged-resources" => faults.paged_resources = true,
                "legacy-only" => faults.legacy_only = true,
                "modern-only" => faults.modern_only = true,
                "legacy-versions" => faults.legacy_versions = true,
                _ => return None,
            }
        }
        Some(faults)
    }

    /// Reads `MCP_MOCK_FAULTS`, defaulting to none.
    ///
    /// Lets a test break a list without changing the command line a client
    /// saves the server under.
    pub fn from_env() -> Self {
        std::env::var("MCP_MOCK_FAULTS")
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
