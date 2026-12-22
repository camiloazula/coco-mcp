//! How this copy was installed, and the command that upgrades it.
//!
//! The npm shim knows best. It sees its own directory (the npx cache, the
//! global root or a project) and the package manager that started it
//! (`npm_config_user_agent`). It passes both on in `COCO_INSTALL` as
//! `<manager>-<scope>`, e.g. `npm-global` or `pnpm-exec`.
//!
//! Without it, the executable's path decides:
//!
//! - Homebrew keeps every version under `Cellar/coco-mcp/`.
//! - `cargo install` puts it in `.cargo/bin`.
//! - A binary under `node_modules` came from npm.

use std::path::Path;

/// The variable the npm shim sets.
pub(crate) const INSTALL_VAR: &str = "COCO_INSTALL";

/// The package manager behind a JavaScript install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    /// npm, and npx.
    Npm,
    /// pnpm, and `pnpm dlx`.
    Pnpm,
    /// Yarn, and `yarn dlx`.
    Yarn,
    /// Bun, and `bunx`.
    Bun,
}

/// Where a JavaScript install lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Installed globally (`npm i -g`).
    Global,
    /// A dependency of a project (`npm i`).
    Project,
    /// Run without installing (`npx`, `pnpm dlx`, `yarn dlx`, `bunx`).
    Exec,
}

/// How this copy was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// The Homebrew formula.
    Homebrew,
    /// One of the npm packages, through a JavaScript package manager.
    Js(PackageManager, Scope),
    /// `cargo install` from the repository.
    Cargo,
    /// A release archive, a build from source, or anything not recognised.
    Archive,
}

impl Channel {
    /// Returns the install this process belongs to.
    ///
    /// `COCO_INSTALL` says it when it names one, else the path of the running
    /// executable.
    pub fn detect() -> Self {
        let named = std::env::var(INSTALL_VAR).ok();
        let exe = std::env::current_exe().ok();
        // Homebrew's `bin/coco-mcp` is a link into the Cellar.
        let exe = exe.map(|path| std::fs::canonicalize(&path).unwrap_or(path));
        Self::from_parts(named.as_deref(), exe.as_deref())
    }

    /// Returns the install that these values of `COCO_INSTALL` and the path
    /// name.
    pub fn from_parts(named: Option<&str>, exe: Option<&Path>) -> Self {
        if let Some(channel) = named.and_then(Self::parse) {
            return channel;
        }
        let Some(exe) = exe else {
            return Self::Archive;
        };
        let parts: Vec<_> = exe
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect();
        let has = |first: &str, second: &str| {
            parts
                .windows(2)
                .any(|pair| pair[0] == first && pair[1] == second)
        };
        if has("Cellar", "coco-mcp") {
            Self::Homebrew
        } else if has(".cargo", "bin") {
            Self::Cargo
        } else if parts.iter().any(|part| part == "_npx") {
            Self::Js(PackageManager::Npm, Scope::Exec)
        } else if parts.iter().any(|part| part == "node_modules") {
            // The shim would have said more; global is the common case.
            Self::Js(PackageManager::Npm, Scope::Global)
        } else {
            Self::Archive
        }
    }

    /// Reads `<manager>-<scope>`, or `homebrew` and `archive`.
    fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "homebrew" => return Some(Self::Homebrew),
            "archive" => return Some(Self::Archive),
            "cargo" => return Some(Self::Cargo),
            _ => {}
        }
        let (manager, scope) = value.trim().split_once('-')?;
        let manager = match manager {
            "npm" => PackageManager::Npm,
            "pnpm" => PackageManager::Pnpm,
            "yarn" => PackageManager::Yarn,
            "bun" => PackageManager::Bun,
            _ => return None,
        };
        let scope = match scope {
            "global" => Scope::Global,
            "project" => Scope::Project,
            "exec" => Scope::Exec,
            _ => return None,
        };
        Some(Self::Js(manager, scope))
    }

    /// Returns the command that upgrades this install.
    ///
    /// `None` when there is none to give and the release page is the way.
    pub fn command(self) -> Option<&'static str> {
        use PackageManager::{Bun, Npm, Pnpm, Yarn};
        use Scope::{Exec, Global, Project};
        Some(match self {
            Self::Homebrew => "brew upgrade coco-mcp",
            Self::Cargo => {
                "cargo install --locked --git https://github.com/camiloazula/coco-mcp coco-mcp"
            }
            Self::Js(Npm, Global) => "npm i -g coco-mcp@latest",
            Self::Js(Npm, Project) => "npm i coco-mcp@latest",
            Self::Js(Npm, Exec) => "npx coco-mcp@latest",
            Self::Js(Pnpm, Global) => "pnpm add -g coco-mcp@latest",
            Self::Js(Pnpm, Project) => "pnpm add coco-mcp@latest",
            Self::Js(Pnpm, Exec) => "pnpm dlx coco-mcp@latest",
            Self::Js(Yarn, Global) => "yarn global add coco-mcp@latest",
            Self::Js(Yarn, Project) => "yarn add coco-mcp@latest",
            Self::Js(Yarn, Exec) => "yarn dlx coco-mcp@latest",
            Self::Js(Bun, Global) => "bun add -g coco-mcp@latest",
            Self::Js(Bun, Project) => "bun add coco-mcp@latest",
            Self::Js(Bun, Exec) => "bunx coco-mcp@latest",
            Self::Archive => return None,
        })
    }

    /// Whether this install follows a release through a package that is
    /// published after it ([`crate::PACKAGE_LAG`]).
    pub fn lags(self) -> bool {
        matches!(self, Self::Homebrew | Self::Js(..))
    }
}

#[cfg(test)]
mod tests;
