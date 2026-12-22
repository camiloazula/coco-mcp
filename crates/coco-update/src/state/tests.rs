//! What the update file keeps, when a check is due and what is offered.

use super::*;
use crate::{PackageManager, Scope};

const HOUR: i64 = 60 * 60;
const PUBLISHED: i64 = 1_791_000_000;

fn found(version: &str) -> State {
    State {
        checked_at: Some(PUBLISHED),
        latest: Some(Release {
            version: version.to_owned(),
            published_at: PUBLISHED,
            url: format!("https://github.com/camiloazula/coco-mcp/releases/tag/v{version}"),
        }),
        ..State::default()
    }
}

#[test]
fn a_newer_release_is_announced_with_the_install_command() {
    let notice = found("0.5.0")
        .notice("0.4.0", Channel::Homebrew, PUBLISHED + 3 * HOUR)
        .unwrap();
    assert_eq!(notice.latest.version, "0.5.0");
    assert_eq!(
        notice.line(),
        "coco-mcp 0.5.0 is available (you have 0.4.0): brew upgrade coco-mcp"
    );
}

#[test]
fn an_archive_is_pointed_at_the_release_page() {
    let notice = found("0.5.0")
        .notice("0.4.0", Channel::Archive, PUBLISHED)
        .unwrap();
    assert_eq!(
        notice.line(),
        "coco-mcp 0.5.0 is available (you have 0.4.0): \
         https://github.com/camiloazula/coco-mcp/releases/tag/v0.5.0"
    );
}

#[test]
fn the_same_an_older_or_a_prerelease_says_nothing() {
    for (latest, current) in [
        ("0.4.0", "0.4.0"),
        ("0.3.1", "0.4.0"),
        ("0.5.0-rc.1", "0.4.0"),
        ("not a version", "0.4.0"),
    ] {
        assert_eq!(
            found(latest).notice(current, Channel::Archive, PUBLISHED),
            None,
            "{latest} over {current}"
        );
    }
    assert!(found("0.4.0").up_to_date("0.4.0"));
    assert!(!found("0.5.0").up_to_date("0.4.0"));
    assert!(!State::default().up_to_date("0.4.0"), "never checked");
}

#[test]
fn versions_compare_as_numbers() {
    assert!(
        found("0.10.0")
            .notice("0.9.3", Channel::Archive, PUBLISHED)
            .is_some()
    );
    assert!(
        found("1.0.0")
            .notice("1.0.0-beta.2", Channel::Archive, PUBLISHED)
            .is_some()
    );
}

#[test]
fn packages_get_two_hours_to_follow_the_release() {
    let state = found("0.5.0");
    let npm = Channel::Js(PackageManager::Npm, Scope::Global);
    assert_eq!(state.notice("0.4.0", npm, PUBLISHED + HOUR), None);
    assert!(state.notice("0.4.0", npm, PUBLISHED + 2 * HOUR).is_some());
    assert!(
        state.notice("0.4.0", Channel::Archive, PUBLISHED).is_some(),
        "an archive is there as soon as the release is"
    );
}

#[test]
fn a_skipped_version_is_quiet_until_a_newer_one() {
    let mut state = found("0.5.0");
    state.skipped = Some("0.5.0".into());
    assert_eq!(state.notice("0.4.0", Channel::Archive, PUBLISHED), None);
    state.latest = found("0.5.1").latest;
    assert!(state.notice("0.4.0", Channel::Archive, PUBLISHED).is_some());
}

#[test]
fn turned_off_says_nothing() {
    let mut state = found("0.5.0");
    state.off = true;
    assert_eq!(state.notice("0.4.0", Channel::Archive, PUBLISHED), None);
}

#[test]
fn a_check_is_due_daily() {
    let mut state = State::default();
    assert!(state.due(PUBLISHED), "never checked");
    state.checked_at = Some(PUBLISHED);
    assert!(!state.due(PUBLISHED + 23 * HOUR));
    assert!(state.due(PUBLISHED + 24 * HOUR));
    assert!(state.due(PUBLISHED - HOUR), "the clock went back");
}

#[test]
fn the_file_round_trips_and_keeps_what_another_process_wrote() {
    let dir = std::env::temp_dir().join(format!("coco-update-file-{}", std::process::id()));
    let path = dir.join("nested").join(FILE);
    assert_eq!(State::load(&path), State::default(), "missing");

    State::update(&path, |state| state.skipped = Some("0.5.0".into())).unwrap();
    let written = State::update(&path, |state| state.checked_at = Some(PUBLISHED)).unwrap();
    assert_eq!(written.skipped.as_deref(), Some("0.5.0"), "kept");
    assert_eq!(State::load(&path), written);

    std::fs::write(&path, b"{ not json").unwrap();
    assert_eq!(State::load(&path), State::default(), "unreadable");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn writes_from_many_threads_keep_every_field() {
    let dir = std::env::temp_dir().join(format!("coco-update-threads-{}", std::process::id()));
    let path = dir.join(FILE);
    let threads: Vec<_> = (0..16)
        .map(|i| {
            let path = path.clone();
            std::thread::spawn(move || {
                if i == 7 {
                    State::update(&path, |state| state.skipped = Some("0.5.0".into())).unwrap();
                } else {
                    State::update(&path, |state| state.checked_at = Some(i)).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let state = State::load(&path);
    assert_eq!(state.skipped.as_deref(), Some("0.5.0"));
    assert!(state.checked_at.is_some());
    let leftovers = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(leftovers, 1, "no partial file left behind");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fields_it_does_not_know_are_ignored() {
    let state: State = serde_json::from_str(r#"{"checked_at": 5, "later_field": true}"#).unwrap();
    assert_eq!(state.checked_at, Some(5));
}
