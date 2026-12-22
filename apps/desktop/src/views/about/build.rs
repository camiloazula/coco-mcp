//! The build the About window names: its version, its commit and its notices.

use crate::clock;

use super::SOURCE;

/// The notices of the crates compiled into the binary, in the repository.
const NOTICES: &str = "THIRD-PARTY-NOTICES.md";

/// Returns `0.1.0 (a3f9c2e)`, or just the version when the build carries no commit.
pub(super) fn build_line() -> String {
    match clock::commit(option_env!("COCO_COMMIT")) {
        Some(commit) => format!("{} ({commit})", env!("CARGO_PKG_VERSION")),
        None => env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Returns the commit date of the build, when it has one.
pub(super) fn build_date() -> Option<String> {
    clock::build_date(option_env!("COCO_DATE"))
}

/// Returns the address of the third-party notices as they were for this build.
///
/// They are at its commit, or at the version's tag when the build carries no
/// commit.
pub(super) fn notices_url() -> String {
    let rev = match option_env!("COCO_COMMIT") {
        Some(commit) => commit.to_owned(),
        None => format!("v{}", env!("CARGO_PKG_VERSION")),
    };
    format!("{SOURCE}/blob/{rev}/{NOTICES}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_line_carries_the_version() {
        let line = build_line();
        assert!(line.starts_with(env!("CARGO_PKG_VERSION")), "{line}");
        if let Some(commit) = option_env!("COCO_COMMIT") {
            assert!(line.ends_with(&format!("({commit})")), "{line}");
            assert_eq!(commit.len(), 7, "short hash");
        }
    }

    #[test]
    fn the_notices_are_those_of_this_build() {
        let url = notices_url();
        assert!(url.starts_with(&format!("{SOURCE}/blob/")), "{url}");
        assert!(url.ends_with(&format!("/{NOTICES}")), "{url}");
        let rev = &url[SOURCE.len() + "/blob/".len()..url.len() - NOTICES.len() - 1];
        match option_env!("COCO_COMMIT") {
            Some(commit) => assert_eq!(rev, commit),
            None => assert_eq!(rev, format!("v{}", env!("CARGO_PKG_VERSION"))),
        }
        // The link points into the repository at the build's commit, where
        // the file must be, under that name, at the root.
        let in_repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(NOTICES);
        assert!(in_repo.is_file(), "{} is missing", in_repo.display());
    }
}
