//! Long secrets written, read, replaced and deleted in parts.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::MemoryStore;

const LIMIT: usize = 64;

/// A keyring that refuses a secret over `LIMIT` UTF-16 code units.
///
/// The Windows Credential Manager does so over its own limit. Once `full`, it
/// refuses every write.
#[derive(Default)]
struct Capped {
    entries: MemoryStore,
    full: AtomicBool,
}

impl SecretStore for Capped {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        self.entries.get(key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        if self.full.load(Ordering::Relaxed) {
            return Err(keyring::Error::NoStorageAccess("full".into()).into());
        }
        if value.encode_utf16().count() > LIMIT {
            return Err(keyring::Error::TooLong("secret".into(), 64).into());
        }
        self.entries.set(key, value)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.entries.delete(key)
    }
}

fn long(seed: &str) -> String {
    seed.repeat(40)
}

#[test]
fn a_secret_that_fits_is_one_entry_as_before() {
    let keyring = Capped::default();
    let token = "a".repeat(LIMIT);
    set(&keyring, LIMIT, "k", &token).unwrap();
    assert_eq!(keyring.entries.get("k").unwrap(), Some(token.clone()));
    assert_eq!(keyring.entries.len(), 1);
    assert_eq!(get(&keyring, "k").unwrap(), Some(token));
    delete(&keyring, "k").unwrap();
    assert!(keyring.entries.is_empty());
    assert_eq!(get(&keyring, "k").unwrap(), None);
}

#[test]
fn a_secret_over_the_limit_round_trips_in_parts() {
    let keyring = Capped::default();
    // Two UTF-16 units a character, and one more than a part holds.
    for token in ["a".repeat(LIMIT + 1), long("eyJ.🔑é")] {
        set(&keyring, LIMIT, "k", &token).unwrap();
        assert!(keyring.entries.len() > 1);
        assert_eq!(get(&keyring, "k").unwrap(), Some(token));
    }
    delete(&keyring, "k").unwrap();
    assert!(keyring.entries.is_empty(), "no part is left behind");
}

#[test]
fn replacing_a_secret_leaves_only_the_new_one() {
    let keyring = Capped::default();
    set(&keyring, LIMIT, "k", &long("old")).unwrap();
    set(&keyring, LIMIT, "k", &long("new-and-longer")).unwrap();
    assert_eq!(get(&keyring, "k").unwrap(), Some(long("new-and-longer")));
    set(&keyring, LIMIT, "k", "short").unwrap();
    assert_eq!(get(&keyring, "k").unwrap().as_deref(), Some("short"));
    assert_eq!(
        keyring.entries.len(),
        1,
        "the parts went with the old value"
    );
}

#[test]
fn a_write_the_keyring_refuses_keeps_the_old_secret() {
    let keyring = Capped::default();
    set(&keyring, LIMIT, "k", &long("old")).unwrap();
    let before = keyring.entries.len();
    keyring.full.store(true, Ordering::Relaxed);
    let refused = set(&keyring, LIMIT, "k", &long("new")).unwrap_err();
    assert!(refused.to_string().contains("full"), "{refused}");
    assert_eq!(get(&keyring, "k").unwrap(), Some(long("old")));
    assert_eq!(keyring.entries.len(), before, "nothing new is left behind");
}

#[test]
fn a_secret_that_looks_like_a_header_is_still_a_secret() {
    let keyring = Capped::default();
    let token = format!("{HEADER}abc:3");
    set(&keyring, LIMIT, "k", &token).unwrap();
    assert_eq!(get(&keyring, "k").unwrap(), Some(token));
    delete(&keyring, "k").unwrap();
    assert!(keyring.entries.is_empty());
}

#[test]
fn a_missing_part_is_an_error_not_a_shorter_secret() {
    let keyring = Capped::default();
    set(&keyring, LIMIT, "k", &long("token")).unwrap();
    let parts = parts_of(&keyring, "k").unwrap();
    keyring.entries.delete(&parts.entry("k", 1)).unwrap();
    let error = get(&keyring, "k").unwrap_err();
    assert!(
        matches!(error, SecretError::MissingPart { number: 2, .. }),
        "{error}"
    );
    // What is left can still be removed.
    delete(&keyring, "k").unwrap();
    assert!(keyring.entries.is_empty());
}

#[test]
fn pieces_hold_whole_characters() {
    assert_eq!(split("abcde", 2), ["ab", "cd", "e"]);
    assert_eq!(split("a🔑b", 2), ["a", "🔑", "b"]);
    assert_eq!(split("abcd", 4), ["abcd"]);
}
