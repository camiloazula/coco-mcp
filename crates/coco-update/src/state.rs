//! What the last check found and what the user chose, in `update.json`.
//!
//! The window and the command line read and write the same file. Each write
//! reads it again first and changes only its own fields, so a check that
//! finishes in one does not undo a version skipped in the other meanwhile.
//! A file that is missing or cannot be read is a state with nothing in it:
//! the worst that costs is one more check.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::Channel;

/// The file's name, in the data directory beside `coco.db`.
const FILE: &str = "update.json";

/// A stable release, as the check found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// `0.5.0`, without the tag's `v`.
    pub version: String,
    /// When it was published, as Unix seconds.
    pub published_at: i64,
    /// Its page, with the notes.
    pub url: String,
}

/// What the last check found, and what the user chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// When the last check ended, answered or not, as Unix seconds.
    pub checked_at: Option<i64>,
    /// The `ETag` of the last answer, sent back with the next check.
    pub etag: Option<String>,
    /// The latest release the last answer named.
    pub latest: Option<Release>,
    /// A version the user asked not to hear about again.
    pub skipped: Option<String>,
    /// Checks turned off from the window.
    pub off: bool,
}

/// What to tell the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The newer release.
    pub latest: Release,
    /// The version running.
    pub current: String,
    /// The command that upgrades this install, if there is one.
    pub command: Option<&'static str>,
}

impl Notice {
    /// Returns the line the command line prints.
    ///
    /// It reads `coco-mcp 0.5.0 is available (you have 0.4.0): brew upgrade
    /// coco-mcp`. The release page stands in for a command when there is none.
    pub fn line(&self) -> String {
        format!(
            "coco-mcp {} is available (you have {}): {}",
            self.latest.version,
            self.current,
            self.command.unwrap_or(&self.latest.url)
        )
    }
}

impl State {
    /// Returns `update.json` in the data directory, where the database lives.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "coco-mcp").map(|dirs| dirs.data_dir().join(FILE))
    }

    /// Returns the state in `path`; empty when there is none or it cannot be read.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Reads `path` again, applies `change`, and writes the state back whole.
    ///
    /// It is written beside `path` and renamed over it, so a reader never sees
    /// half a file. Returns the state written.
    ///
    /// Writes within one process take turns, so a check landing as the user
    /// skips a version keeps both. Between processes (the window and a command
    /// line) the read is fresh but nothing is locked. Two writes in the same
    /// instant can lose one field, which costs at most one check or one more
    /// notice.
    pub fn update(path: &Path, change: impl FnOnce(&mut Self)) -> std::io::Result<Self> {
        static TURN: Mutex<()> = Mutex::new(());
        static PARTIALS: AtomicU64 = AtomicU64::new(0);
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = Self::load(path);
        change(&mut state);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec_pretty(&state).map_err(std::io::Error::other)?;
        let partial = path.with_extension(format!(
            "json.{}.{}",
            std::process::id(),
            PARTIALS.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&partial, bytes)?;
        if let Err(error) = std::fs::rename(&partial, path) {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
        Ok(state)
    }

    /// Whether a check is due at `now`: never checked, or not for
    /// [`crate::INTERVAL`].
    ///
    /// A clock set back past the last check makes one due too, rather than none
    /// for as long.
    pub fn due(&self, now: i64) -> bool {
        let interval = i64::try_from(crate::INTERVAL.as_secs()).unwrap_or(i64::MAX);
        self.checked_at
            .is_none_or(|at| now < at || now.saturating_sub(at) >= interval)
    }

    /// Whether the last check found nothing newer than `current`.
    pub fn up_to_date(&self, current: &str) -> bool {
        self.checked_at.is_some() && self.newer(current).is_none()
    }

    /// Returns the latest release, when it is newer than `current`, skipped or
    /// not.
    ///
    /// A version that does not parse is never newer.
    pub fn newer(&self, current: &str) -> Option<&Release> {
        let latest = self.latest.as_ref()?;
        let theirs = Version::parse(&latest.version).ok()?;
        let ours = Version::parse(current).ok()?;
        (theirs.pre.is_empty() && theirs > ours).then_some(latest)
    }

    /// Returns what to tell the user at `now`, or `None`.
    ///
    /// The user runs `current`, installed through `channel`. They are told of a
    /// newer stable release they have not skipped, once the install's packages
    /// have had [`crate::PACKAGE_LAG`] to follow it.
    pub fn notice(&self, current: &str, channel: Channel, now: i64) -> Option<Notice> {
        if self.off {
            return None;
        }
        let latest = self.newer(current)?;
        if self.skipped.as_deref() == Some(latest.version.as_str()) {
            return None;
        }
        let lag = i64::try_from(crate::PACKAGE_LAG.as_secs()).unwrap_or(i64::MAX);
        if channel.lags() && now.saturating_sub(latest.published_at) < lag {
            return None;
        }
        Some(Notice {
            latest: latest.clone(),
            current: current.to_owned(),
            command: channel.command(),
        })
    }
}

#[cfg(test)]
mod tests;
