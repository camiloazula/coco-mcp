//! Secret storage: the OS keyring in the app, memory in tests.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::{SecretError, parts};

/// Returns a fresh keyring entry name for one server's credential.
///
/// Minted here so the add-server form, the app's config import and the CLI's
/// cannot disagree about the shape, and so an entry is never shared between
/// two servers.
pub fn new_keyring_id() -> String {
    format!("server:{}", uuid::Uuid::now_v7())
}

/// Where secrets live.
///
/// Keys are the `keyring_id`s stored in `ServerSpec`.
pub trait SecretStore: Send + Sync {
    /// Reads a secret.
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    /// Writes a secret.
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError>;
    /// Removes a secret.
    ///
    /// Missing keys are not an error.
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

/// How many UTF-16 code units one keyring entry holds.
///
/// The Windows Credential Manager takes 2560 bytes
/// (`CRED_MAX_CREDENTIAL_BLOB_SIZE`) and `keyring` writes text there as UTF-16.
/// The other keyrings have no limit a credential reaches.
#[cfg(windows)]
const ENTRY_UNITS: usize = 1280;
#[cfg(not(windows))]
const ENTRY_UNITS: usize = usize::MAX;

/// Held for each keyring operation, so this process runs one at a time.
///
/// A secret kept in parts is several entries, and a read must not see half of a
/// write.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The platform keyring, through the `keyring` crate.
///
/// macOS Keychain, Windows Credential Manager, or Secret Service on Linux.
///
/// A secret longer than one entry holds is kept in several (see the `parts`
/// module), so its length is never why a write fails.
#[derive(Debug, Clone)]
pub struct KeyringStore {
    entries: Entries,
}

impl KeyringStore {
    /// Secrets are stored under `service` with the key as the account name.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            entries: Entries {
                service: service.into(),
            },
        }
    }
}

impl Default for KeyringStore {
    fn default() -> Self {
        Self::new("coco-mcp")
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        parts::get(&self.entries, key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        parts::set(&self.entries, ENTRY_UNITS, key, value)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        parts::delete(&self.entries, key)
    }
}

/// The keyring's entries as they are, one secret each.
///
/// The platform refuses a secret it finds too long.
#[derive(Debug, Clone)]
struct Entries {
    service: String,
}

impl Entries {
    fn entry(&self, key: &str) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(&self.service, key)
    }
}

impl SecretStore for Entries {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        match self.entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        Ok(self.entry(key)?.set_password(value)?)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// In-memory store for tests and demo data.
#[derive(Debug, Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
}

impl MemoryStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of stored secrets (tests).
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the secrets, also after another holder of the lock panicked.
    fn entries(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.map.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        Ok(self.entries().get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        self.entries().insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.entries().remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trips() {
        let store = MemoryStore::new();
        assert!(store.is_empty());
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", "1").unwrap();
        assert_eq!(store.get("a").unwrap().as_deref(), Some("1"));
        store.delete("a").unwrap();
        store.delete("a").unwrap();
        assert!(store.is_empty());
    }

    /// Checks the Credential Manager itself, where a long token was lost.
    ///
    /// It refuses an entry over 1280 characters.
    #[cfg(windows)]
    #[test]
    fn the_windows_keyring_holds_a_token_longer_than_one_entry() {
        let store = KeyringStore::new(format!("coco-mcp-test-{}", uuid::Uuid::now_v7()));
        let token = "eyJ0b2tlbiI6IvCflJEifQ.".repeat(250);
        assert!(token.len() > 4 * ENTRY_UNITS);
        assert!(
            store.entries.set("refused", &token).is_err(),
            "one entry still cannot hold it"
        );

        store.set("server:long", &token).unwrap();
        assert_eq!(store.get("server:long").unwrap(), Some(token));
        store.set("server:long", "short").unwrap();
        assert_eq!(store.get("server:long").unwrap().as_deref(), Some("short"));
        store.delete("server:long").unwrap();
        assert_eq!(store.get("server:long").unwrap(), None);
    }
}
