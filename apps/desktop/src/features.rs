//! What a server can do now, as one table.
//!
//! It is worked out from the protocol era the server agreed on, the
//! capabilities it declared and whether it is connected.
//!
//! Every view, menu item and palette entry that offers one of these asks here
//! rather than reading capabilities itself. A feature is then enabled only
//! where the agreed version and the server support it, and a control that
//! cannot run says why.

use mcp_core::Era;
use serde_json::Value;

use crate::state::Status;

/// Why a feature 2026-07-28 took out cannot run.
pub const REMOVED: &str = "Removed in 2026-07-28";
/// The note beside a feature 2026-07-28 keeps but deprecates.
pub const DEPRECATED: &str = "Deprecated in 2026-07-28";
/// Why a feature that needs a session cannot run without one.
pub const CONNECT: &str = "Connect to use this";

/// A feature the app offers, as the feature table lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feature {
    /// Listing and calling tools.
    Tools,
    /// Listing and reading resources and templates.
    Resources,
    /// Listing and getting prompts.
    Prompts,
    /// Suggestions for prompt arguments and template variables.
    Completions,
    /// Asking the server to send log messages from a level.
    LogLevel,
    /// Hearing when a subscribed resource changes.
    Subscriptions,
    /// Hearing when a list changes.
    ListChanges,
    /// Answering the server's sampling requests.
    Sampling,
    /// Answering the server's elicitation requests, form and URL.
    Elicitation,
    /// Offering roots when the server asks.
    Roots,
    /// Telling the server the roots changed when they are saved.
    RootsChanged,
    /// Pinging a server that has gone quiet.
    Keepalive,
}

/// Whether a feature can run, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// Works as it always has.
    Available,
    /// Works, through a mechanism the era changed, described.
    AvailableAs(&'static str),
    /// Works but is deprecated in the agreed version; how it works now.
    Deprecated(&'static str),
    /// Cannot run, for this reason.
    Unavailable(&'static str),
}

impl Availability {
    /// Whether the feature can run.
    pub fn is_available(&self) -> bool {
        !matches!(self, Self::Unavailable(_))
    }

    /// Returns why it cannot run.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Unavailable(reason) => Some(reason),
            _ => None,
        }
    }

    /// Whether it is deprecated in the agreed version.
    pub fn is_deprecated(&self) -> bool {
        matches!(self, Self::Deprecated(_))
    }

    /// Returns how it works in this era, when that is not how it always has.
    pub fn mechanism(&self) -> Option<&'static str> {
        match self {
            Self::AvailableAs(how) | Self::Deprecated(how) => Some(how),
            _ => None,
        }
    }
}

/// The feature table of one server.
#[derive(Debug, Clone, PartialEq)]
pub struct Features {
    connected: bool,
    /// The era of the agreed version; `None` before a session ever started.
    era: Option<Era>,
    capabilities: Value,
}

impl Features {
    /// Returns the table for a server in `status`.
    ///
    /// Its session agreed on a version of `era` and declared `capabilities`.
    pub fn of(status: &Status, era: Option<Era>, capabilities: &Value) -> Self {
        Self {
            connected: *status == Status::Connected,
            era,
            capabilities: capabilities.clone(),
        }
    }

    /// Returns the era the table was worked out for.
    pub fn era(&self) -> Option<Era> {
        self.era
    }

    fn modern(&self) -> bool {
        self.era == Some(Era::Modern)
    }

    fn declares(&self, name: &str) -> bool {
        self.capabilities
            .get(name)
            .is_some_and(|value| !value.is_null())
    }

    fn flag(&self, name: &str, key: &str) -> bool {
        self.capabilities
            .get(name)
            .and_then(|capability| capability.get(key))
            .and_then(Value::as_bool)
            == Some(true)
    }

    /// Whether `feature` can run on this server now, and how.
    pub fn get(&self, feature: Feature) -> Availability {
        use Availability::{Available, AvailableAs, Deprecated, Unavailable};
        match feature {
            Feature::Tools if !self.declares("tools") => {
                Unavailable("The server doesn't declare tools")
            }
            Feature::Resources if !self.declares("resources") => {
                Unavailable("The server doesn't declare resources")
            }
            Feature::Prompts if !self.declares("prompts") => {
                Unavailable("The server doesn't declare prompts")
            }
            Feature::Tools | Feature::Resources | Feature::Prompts => Available,
            Feature::Completions => {
                if !self.connected {
                    Unavailable(CONNECT)
                } else if !self.declares("completions") {
                    Unavailable("The server doesn't declare completions")
                } else {
                    Available
                }
            }
            Feature::LogLevel => {
                if !self.connected {
                    Unavailable(CONNECT)
                } else if !self.declares("logging") {
                    Unavailable("The server doesn't declare logging")
                } else if self.modern() {
                    Deprecated("Sent with each request; the server logs only while one runs")
                } else {
                    Available
                }
            }
            Feature::Subscriptions => {
                if !self.connected {
                    Unavailable(CONNECT)
                } else if !self.flag("resources", "subscribe") {
                    Unavailable("The server doesn't offer resource subscriptions")
                } else if self.modern() {
                    AvailableAs("Through the subscriptions/listen stream")
                } else {
                    Available
                }
            }
            Feature::ListChanges => {
                let announces = ["tools", "resources", "prompts"]
                    .iter()
                    .any(|list| self.flag(list, "listChanged"));
                if !self.connected {
                    Unavailable(CONNECT)
                } else if !announces {
                    Unavailable("The server doesn't announce list changes")
                } else if self.modern() {
                    AvailableAs("Opted into on the subscriptions/listen stream")
                } else {
                    Available
                }
            }
            Feature::Sampling if self.modern() => Deprecated("Asked for inside a request"),
            Feature::Elicitation if self.modern() => AvailableAs("Asked for inside a request"),
            Feature::Roots if self.modern() => Deprecated("Asked for inside a request"),
            Feature::Sampling | Feature::Elicitation | Feature::Roots => Available,
            Feature::RootsChanged if self.modern() => Unavailable(REMOVED),
            Feature::RootsChanged if !self.connected => Unavailable(CONNECT),
            Feature::RootsChanged => Available,
            Feature::Keepalive if self.modern() => Unavailable(REMOVED),
            Feature::Keepalive if !self.connected => Unavailable(CONNECT),
            Feature::Keepalive => Available,
        }
    }
}

#[cfg(test)]
mod tests;
