//! The core has no UI in it, and `anyhow` stays at a program's edge.

#![expect(
    clippy::expect_used,
    reason = "a manifest the test cannot read fails it loudly"
)]

use std::fs;

use coco_repo_check::repository_root;
use toml::{Table, Value};

/// The crates that draw, which only the desktop app may depend on.
const UI_CRATES: [&str; 3] = ["gpui", "gpui-pre", "gpui-kit"];

/// The one crate that is a program, so its errors may be `anyhow`'s.
const PROGRAM_CRATE: &str = "mcp-mockserver";

/// Returns the manifest of each package in the folder `top`, by folder name.
fn manifests(top: &str) -> Vec<(String, Table)> {
    let folder = repository_root().join(top);
    fs::read_dir(folder)
        .expect("a folder of packages")
        .map(|entry| entry.expect("a package").path())
        .filter_map(|path| {
            let text = fs::read_to_string(path.join("Cargo.toml")).ok()?;
            let name = path.file_name()?.to_str()?.to_owned();
            Some((name, text.parse().expect("a manifest is TOML")))
        })
        .collect()
}

/// Returns the crates the dependency tables of `manifest` name.
///
/// A renamed dependency counts by both names. `tables` says which tables are
/// read, those of a `[target]` too.
fn dependencies(manifest: &Table, tables: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for (key, value) in manifest {
        let Value::Table(value) = value else {
            continue;
        };
        if key == "target" {
            for platform in value.values().filter_map(Value::as_table) {
                found.extend(dependencies(platform, tables));
            }
        } else if tables.contains(&key.as_str()) {
            for (name, dependency) in value {
                let renamed = dependency.get("package").and_then(Value::as_str);
                found.push(name.clone());
                found.extend(renamed.map(str::to_owned));
            }
        }
    }
    found
}

/// The tables of what a package is built from, its tests left out.
const BUILT_FROM: [&str; 2] = ["dependencies", "build-dependencies"];

/// Every table that names a crate.
const EVERY_TABLE: [&str; 3] = ["dependencies", "build-dependencies", "dev-dependencies"];

#[test]
fn the_core_and_the_command_line_have_no_ui() {
    let mut packages = manifests("crates");
    packages.extend(
        manifests("apps")
            .into_iter()
            .filter(|(name, _)| name == "cli"),
    );
    assert!(packages.len() > 10, "the packages are found");
    for (name, manifest) in packages {
        for dependency in dependencies(&manifest, &EVERY_TABLE) {
            let draws = UI_CRATES.contains(&dependency.as_str());
            assert!(!draws, "{name} depends on {dependency}");
        }
    }
}

#[test]
fn the_command_line_does_not_know_the_mock_server() {
    for (name, manifest) in manifests("apps") {
        let named = dependencies(&manifest, &EVERY_TABLE);
        let knows = named.iter().any(|dependency| dependency == PROGRAM_CRATE);
        assert!(
            name != "cli" || !knows,
            "apps/cli depends on {PROGRAM_CRATE}"
        );
    }
}

#[test]
fn a_library_returns_an_error_a_caller_can_match() {
    for (name, manifest) in manifests("crates") {
        let named = dependencies(&manifest, &BUILT_FROM);
        let uses = named.iter().any(|dependency| dependency == "anyhow");
        assert!(name == PROGRAM_CRATE || !uses, "{name} depends on anyhow");
    }
}

#[test]
fn a_renamed_and_a_platform_dependency_are_read() {
    let manifest = "[dependencies]\ndraw = { package = \"gpui\" }\n\
                    [target.'cfg(unix)'.dependencies]\nnix = \"1\"\n\
                    [dev-dependencies]\nanyhow = \"1\"\n";
    let manifest: Table = manifest.parse().expect("TOML");
    assert_eq!(
        dependencies(&manifest, &BUILT_FROM),
        ["draw", "gpui", "nix"]
    );
    assert_eq!(dependencies(&manifest, &EVERY_TABLE).len(), 4);
}
