//! What servers of either era offer, by what they declared.

use super::*;
use serde_json::json;

const ALL: [Feature; 12] = [
    Feature::Tools,
    Feature::Resources,
    Feature::Prompts,
    Feature::Completions,
    Feature::LogLevel,
    Feature::Subscriptions,
    Feature::ListChanges,
    Feature::Sampling,
    Feature::Elicitation,
    Feature::Roots,
    Feature::RootsChanged,
    Feature::Keepalive,
];

fn full() -> Value {
    json!({
        "tools": {"listChanged": true},
        "resources": {"subscribe": true, "listChanged": true},
        "prompts": {},
        "logging": {},
        "completions": {},
    })
}

#[test]
fn a_legacy_server_that_declares_everything_offers_everything() {
    let table = Features::of(&Status::Connected, Some(Era::Legacy), &full());
    for feature in ALL {
        assert_eq!(table.get(feature), Availability::Available, "{feature:?}");
    }
}

#[test]
fn a_modern_server_works_differently_and_drops_what_the_revision_removed() {
    let table = Features::of(&Status::Connected, Some(Era::Modern), &full());
    for feature in [
        Feature::Tools,
        Feature::Resources,
        Feature::Prompts,
        Feature::Completions,
    ] {
        assert_eq!(table.get(feature), Availability::Available, "{feature:?}");
    }
    for feature in [Feature::LogLevel, Feature::Sampling, Feature::Roots] {
        assert!(table.get(feature).is_deprecated(), "{feature:?}");
        assert!(table.get(feature).is_available(), "{feature:?}");
    }
    for feature in [
        Feature::Subscriptions,
        Feature::ListChanges,
        Feature::Elicitation,
    ] {
        assert!(
            matches!(table.get(feature), Availability::AvailableAs(_)),
            "{feature:?}"
        );
    }
    for feature in [Feature::RootsChanged, Feature::Keepalive] {
        assert_eq!(table.get(feature).reason(), Some(REMOVED), "{feature:?}");
    }
}

#[test]
fn a_server_that_declares_nothing_says_what_is_missing() {
    for era in [Era::Legacy, Era::Modern] {
        let table = Features::of(&Status::Connected, Some(era), &json!({}));
        for (feature, missing) in [
            (Feature::Tools, "tools"),
            (Feature::Resources, "resources"),
            (Feature::Prompts, "prompts"),
            (Feature::Completions, "completions"),
            (Feature::LogLevel, "logging"),
            (Feature::Subscriptions, "resource subscriptions"),
            (Feature::ListChanges, "list changes"),
        ] {
            let reason = table.get(feature).reason().unwrap_or_default();
            assert!(reason.contains(missing), "{era:?} {feature:?}: {reason}");
        }
        // What the client declares does not depend on the server.
        for feature in [Feature::Sampling, Feature::Elicitation, Feature::Roots] {
            assert!(table.get(feature).is_available(), "{era:?} {feature:?}");
        }
    }
}

#[test]
fn a_partial_server_offers_only_what_it_declared() {
    let table = Features::of(
        &Status::Connected,
        Some(Era::Legacy),
        &json!({"resources": {}, "logging": {}}),
    );
    assert!(table.get(Feature::Resources).is_available());
    assert!(table.get(Feature::LogLevel).is_available());
    assert!(!table.get(Feature::Subscriptions).is_available());
    assert!(!table.get(Feature::ListChanges).is_available());
    assert!(!table.get(Feature::Tools).is_available());
}

#[test]
fn a_disconnected_server_asks_to_connect_for_what_needs_a_session() {
    for status in [
        Status::Off,
        Status::Connecting,
        Status::Error("gone".into()),
    ] {
        let table = Features::of(&status, Some(Era::Legacy), &full());
        for feature in [
            Feature::Completions,
            Feature::LogLevel,
            Feature::Subscriptions,
            Feature::ListChanges,
            Feature::RootsChanged,
            Feature::Keepalive,
        ] {
            assert_eq!(table.get(feature).reason(), Some(CONNECT), "{feature:?}");
        }
        // What it listed is still there to read.
        assert!(table.get(Feature::Tools).is_available());
    }
    let never = Features::of(&Status::Off, None, &Value::Null);
    assert_eq!(never.era(), None);
    assert!(!never.get(Feature::Tools).is_available());
}
