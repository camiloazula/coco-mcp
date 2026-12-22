//! Which install channel each path and variable points at.

use super::*;

fn from_path(path: &str) -> Channel {
    Channel::from_parts(None, Some(Path::new(path)))
}

#[test]
fn the_shim_names_the_install() {
    assert_eq!(
        Channel::from_parts(Some("pnpm-global"), None),
        Channel::Js(PackageManager::Pnpm, Scope::Global)
    );
    assert_eq!(
        Channel::from_parts(
            Some("npm-exec"),
            Some(Path::new(
                "/opt/homebrew/Cellar/coco-mcp/0.4.0/bin/coco-mcp"
            ))
        ),
        Channel::Js(PackageManager::Npm, Scope::Exec),
        "the variable outranks the path"
    );
    assert_eq!(
        Channel::from_parts(Some("homebrew"), None),
        Channel::Homebrew
    );
}

#[test]
fn a_value_not_understood_falls_back_to_the_path() {
    for value in ["", "cargo-global", "npm-somewhere", "npm"] {
        assert_eq!(
            Channel::from_parts(
                Some(value),
                Some(Path::new("/usr/local/Cellar/coco-mcp/0.4.0/bin/coco-mcp"))
            ),
            Channel::Homebrew,
            "{value:?}"
        );
    }
}

#[test]
fn the_path_tells_homebrew_npm_and_archives_apart() {
    assert_eq!(
        from_path("/opt/homebrew/Cellar/coco-mcp/0.4.0/bin/coco-mcp"),
        Channel::Homebrew
    );
    assert_eq!(
        from_path("/home/linuxbrew/.linuxbrew/Cellar/coco-mcp/0.4.0/bin/coco-mcp"),
        Channel::Homebrew
    );
    assert_eq!(
        from_path("/Users/me/.npm/_npx/1a2b/node_modules/coco-mcp-darwin-arm64/coco-mcp"),
        Channel::Js(PackageManager::Npm, Scope::Exec)
    );
    assert_eq!(
        from_path(
            "/usr/local/lib/node_modules/coco-mcp/node_modules/coco-mcp-darwin-arm64/coco-mcp"
        ),
        Channel::Js(PackageManager::Npm, Scope::Global)
    );
    assert_eq!(from_path("/Users/me/.cargo/bin/coco-mcp"), Channel::Cargo);
    assert_eq!(from_path("/Users/me/bin/coco-mcp"), Channel::Archive);
    assert_eq!(
        from_path("/Users/me/src/Cellar/other/coco-mcp"),
        Channel::Archive,
        "a Cellar of something else"
    );
    assert_eq!(Channel::from_parts(None, None), Channel::Archive);
}

#[test]
fn every_install_but_an_archive_has_a_command_and_lags() {
    assert_eq!(Channel::Homebrew.command(), Some("brew upgrade coco-mcp"));
    assert_eq!(
        Channel::Js(PackageManager::Npm, Scope::Exec).command(),
        Some("npx coco-mcp@latest")
    );
    assert_eq!(Channel::Archive.command(), None);
    assert!(Channel::Homebrew.lags());
    assert!(Channel::Js(PackageManager::Bun, Scope::Project).lags());
    assert!(!Channel::Archive.lags());
    assert!(!Channel::Cargo.lags(), "it builds from the repository");
}
