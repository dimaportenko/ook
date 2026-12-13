//! Where the reader's secrets are kept (ADR-0007): behind [`SecretStore`], so the library and the
//! UI never name the platform's keychain. `ook-ui` implements it over Rune's `credentials` (the
//! Keychain on macOS and iOS); tests use [`Memory`].
//!
//! Ported from ook-reader's `src/secrets/mod.rs` at `549b83d`. A secret is never written to a
//! log, a panic message or a `Debug` output: [`SecretError`] carries the store's message, never a
//! value, and [`Memory`]'s `Debug` names its entries only.

use std::collections::HashMap;
use std::sync::Mutex;

pub mod api_key;

/// Why a secret couldn't be read, kept or forgotten.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// The store can't be reached (no keychain, access denied, it failed). Says how, never what
    /// the secret is.
    #[error("the secret store is unavailable: {0}")]
    Unavailable(String),
}

/// A store of named secrets. Every call may block (a keychain can show a prompt), so `ook-ui`
/// makes them off the UI thread.
pub trait SecretStore: Send + Sync {
    /// The secret named `name`, or `None` when there's none.
    fn get(&self, name: &str) -> Result<Option<String>, SecretError>;
    /// Keeps `value` as `name`, replacing what was there.
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError>;
    /// Removes `name`; forgetting one that isn't there is no error.
    fn forget(&self, name: &str) -> Result<(), SecretError>;
}

/// A store in memory, for tests: what it holds goes with it.
#[derive(Default)]
pub struct Memory {
    entries: Mutex<HashMap<String, String>>,
}

impl Memory {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Names only: a secret never reaches a `Debug` output.
impl std::fmt::Debug for Memory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<String> = self.entries().keys().cloned().collect();
        names.sort();
        f.debug_struct("Memory").field("names", &names).finish_non_exhaustive()
    }
}

impl SecretStore for Memory {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        Ok(self.entries().get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.entries().insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.entries().remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_secret_reads_as_none() {
        let store = Memory::default();

        assert_eq!(store.get("a-secret").expect("read"), None);
    }

    #[test]
    fn a_secret_round_trips_and_the_latest_set_wins() {
        let store = Memory::default();

        store.set("a-secret", "first").expect("first set");
        assert_eq!(store.get("a-secret").expect("read").as_deref(), Some("first"));

        store.set("a-secret", "second").expect("second set");
        assert_eq!(store.get("a-secret").expect("read").as_deref(), Some("second"));
    }

    #[test]
    fn forgetting_removes_the_secret_and_is_idempotent() {
        let store = Memory::default();
        store.set("a-secret", "gone soon").expect("set");

        store.forget("a-secret").expect("first forget");
        assert_eq!(store.get("a-secret").expect("read"), None);

        store.forget("a-secret").expect("a second forget is a no-op");
    }

    #[test]
    fn secrets_are_keyed_by_name() {
        let store = Memory::default();
        store.set("a-secret", "gemini").expect("set");

        assert_eq!(store.get("something-else").expect("read"), None);
    }

    /// ADR-0007: a secret never reaches a `Debug` output.
    #[test]
    fn memory_debug_never_shows_a_secret() {
        let store = Memory::default();
        store.set("openai-api-key", "sk-test").expect("set");

        let shown = format!("{store:?}");
        assert!(shown.contains("openai-api-key"), "{shown}");
        assert!(!shown.contains("sk-test"), "{shown}");
    }
}
