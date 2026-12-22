//! `just check` and CI run every gate over every package, with one Rust.

#![expect(
    clippy::expect_used,
    reason = "a file the test cannot read fails it loudly"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use coco_repo_check::repository_root;

/// The gates `just check` runs, in order.
const GATES: [&str; 8] = [
    "fmt-check",
    "clippy",
    "test",
    "clippy-app",
    "test-app",
    "doc",
    "deny",
    "notices-check",
];

/// The gate CI runs with an action of its own, not with its recipe.
const RUN_BY_AN_ACTION: &str = "deny";

/// Returns the text of the file at `path`, from the repository's root.
fn read(path: &str) -> String {
    fs::read_to_string(repository_root().join(path)).expect("a file of the repository")
}

/// Returns the packages of the workspace, by the name in each manifest.
fn packages(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for top in ["crates", "apps", "tools"] {
        for entry in fs::read_dir(root.join(top)).expect("a folder of packages") {
            let manifest = entry.expect("a package").path().join("Cargo.toml");
            let Ok(text) = fs::read_to_string(manifest) else {
                continue;
            };
            let manifest: toml::Table = text.parse().expect("a manifest is TOML");
            let name = manifest["package"]["name"].as_str();
            found.push(name.expect("a package has a name").to_owned());
        }
    }
    found.sort();
    found
}

/// Returns the packages the `core` and `app` variables of `justfile` select.
fn selected(justfile: &str) -> Vec<String> {
    let mut found: Vec<String> = justfile
        .lines()
        .filter(|line| line.contains(":= \"-p "))
        .flat_map(|line| line.split("-p ").skip(1))
        .filter_map(|rest| rest.split([' ', '"']).next())
        .map(str::to_owned)
        .collect();
    found.sort();
    found
}

/// Returns each recipe of `justfile`, with the recipes it depends on.
fn dependencies(justfile: &str) -> BTreeMap<&str, Vec<&str>> {
    justfile
        .lines()
        .filter(|line| line.starts_with(|first: char| first.is_ascii_alphabetic()))
        .filter(|line| !line.contains(":="))
        .filter_map(|line| line.split_once(':'))
        .filter_map(|(head, needs)| {
            let name = head.split_whitespace().next()?;
            Some((name, needs.split_whitespace().collect()))
        })
        .collect()
}

/// Returns the recipes the job named `job` of `workflow` runs.
fn job_recipes<'a>(workflow: &'a str, job: &str) -> Vec<&'a str> {
    let heading = format!("  {job}:");
    workflow
        .lines()
        .skip_while(|line| *line != heading)
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with("    "))
        .filter_map(|line| line.trim().strip_prefix("- run: just "))
        .collect()
}

/// Returns each version of Rust `workflow` names.
fn rust_versions(workflow: &str) -> Vec<&str> {
    workflow
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("RUSTUP_TOOLCHAIN:")
                .or_else(|| line.strip_prefix("toolchain:"))
        })
        .map(|version| version.trim().trim_matches('"'))
        .collect()
}

#[test]
fn every_package_is_in_a_recipe() {
    let justfile = read("justfile");
    assert_eq!(
        selected(&justfile),
        packages(&repository_root()),
        "the `core` and `app` variables of the justfile select every package"
    );
}

#[test]
fn check_runs_every_gate() {
    let justfile = read("justfile");
    assert_eq!(dependencies(&justfile)["check"], GATES);
}

#[test]
fn ci_runs_every_gate() {
    let workflow = read(".github/workflows/ci.yml");
    let mut run = job_recipes(&workflow, "verify");
    run.push(RUN_BY_AN_ACTION);
    run.sort_unstable();
    let mut gates = GATES;
    gates.sort_unstable();
    assert_eq!(run, gates);
}

#[test]
fn no_recipe_builds_the_whole_workspace() {
    let justfile = read("justfile");
    let whole: Vec<&str> = justfile
        .lines()
        .filter(|line| !line.starts_with('#') && line.contains("--workspace"))
        .collect();
    assert!(whole.is_empty(), "{whole:?}");
}

#[test]
fn one_rust_builds_everything() {
    let toolchain: toml::Table = read("rust-toolchain.toml").parse().expect("TOML");
    let pinned = toolchain["toolchain"]["channel"]
        .as_str()
        .expect("a version");
    for path in [".github/workflows/ci.yml", ".github/workflows/release.yml"] {
        let workflow = read(path);
        let versions = rust_versions(&workflow);
        assert!(versions.len() > 1, "{path} names its Rust");
        for version in versions {
            assert_eq!(version, pinned, "the Rust of {path}");
        }
        assert!(!workflow.contains("rust-toolchain@stable"), "{path}");
    }
}

#[test]
fn a_justfile_is_read_by_recipe() {
    let justfile =
        "core := \"-p a -p b\"\napp  := \"-p c\"\ncheck: one two\none *ARGS:\n    x: y\n";
    assert_eq!(selected(justfile), ["a", "b", "c"]);
    let recipes = dependencies(justfile);
    assert_eq!(recipes["check"], ["one", "two"]);
    assert_eq!(recipes.keys().collect::<Vec<_>>(), [&"check", &"one"]);
}

#[test]
fn a_workflow_is_read_by_job() {
    let workflow = "jobs:\n  a:\n    steps:\n      - run: just one\n\n  b:\n    steps:\n      - run: just two\n";
    assert_eq!(job_recipes(workflow, "a"), ["one"]);
    assert_eq!(job_recipes(workflow, "b"), ["two"]);
    assert_eq!(rust_versions("  RUSTUP_TOOLCHAIN: \"1.2.3\"\n"), ["1.2.3"]);
}
