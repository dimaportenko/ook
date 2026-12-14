//! The platform keychain as ook-core's [`SecretStore`] (ADR-0007), through Rune's `credentials`:
//! generic passwords under the service `com.dimaportenko.ook`, one account per entry
//! (`openai-api-key`, `gemini-api-key`). On macOS that's the login keychain, on iOS the
//! data-protection keychain (the app's `keychain-access-groups` entitlement names its group).
//!
//! Every call blocks and may show a system prompt, so the app makes them off the UI thread
//! (`ai_settings`). Headless runs (tests, `--snap`) get Rune's process-wide memory store from
//! `Credentials::system()`, so they never reach the person's keychain.
//!
//! **No headless test reaches the real Keychain calls.** They're covered by
//! `live_keychain_round_trip` below (`#[ignore]`, run by hand on the Mac against a throwaway
//! service) and by the simulator round trip in #246's PR; the walk saves a real key (#252).

use ook_core::secrets::{SecretError, SecretStore};
use rune::credentials::{Credential, CredentialError, Credentials};

/// The keychain service every key is kept under (ook-reader's was `com.dimaportenko.ook-reader`).
pub const SERVICE: &str = "com.dimaportenko.ook";

/// A [`SecretStore`] over Rune's credential store, under one service.
pub struct Keychain {
    store: Credentials,
    service: &'static str,
}

impl Keychain {
    /// The platform's keychain under [`SERVICE`] (Rune's memory store in a headless run).
    pub fn system() -> Keychain {
        Keychain {
            store: Credentials::system(),
            service: SERVICE,
        }
    }
}

/// The store the apps pass as `Services::secrets`: the platform's keychain. Making it reads
/// nothing; the first read is Settings › AI's, when the section opens.
pub fn store() -> Option<crate::Secrets> {
    Some(std::sync::Arc::new(Keychain::system()))
}

impl std::fmt::Debug for Keychain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keychain")
            .field("store", &self.store)
            .field("service", &self.service)
            .finish()
    }
}

impl SecretStore for Keychain {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        found(self.store.read_account(self.service, name))
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.store
            .write_account(self.service, name, value.as_bytes())
            .map_err(unavailable)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.store
            .delete_account(self.service, name)
            .map(drop)
            .map_err(unavailable)
    }
}

/// A read's answer in the trait's terms: no entry is `None` (Rune says so with `Ok(None)`), and
/// any error is the store being unavailable. A secret that isn't UTF-8 (written by some other
/// tool) can't be a key, so it reads as unavailable too, without its bytes.
fn found(read: Result<Option<Credential>, CredentialError>) -> Result<Option<String>, SecretError> {
    match read {
        Ok(None) => Ok(None),
        Ok(Some(credential)) => std::str::from_utf8(credential.secret())
            .map(|key| Some(key.to_owned()))
            .map_err(|_| SecretError::Unavailable("the stored secret isn't text".to_owned())),
        Err(error) => Err(unavailable(error)),
    }
}

/// Rune's error as the store being unavailable, with its message (which never holds a secret).
fn unavailable(error: CredentialError) -> SecretError {
    SecretError::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ook-reader's `a_missing_entry_translates_to_none`: Rune reports no entry as `Ok(None)`.
    #[test]
    fn a_missing_entry_reads_as_none() {
        assert_eq!(found(Ok(None)).expect("missing is not an error"), None);
    }

    /// ook-reader's `a_found_entry_translates_to_some`, through a real store (Rune keeps
    /// `Credential::new` crate-private): what was written reads back as text.
    #[test]
    fn a_found_entry_reads_as_its_text() {
        let store = Credentials::memory();
        store
            .write_account(SERVICE, "openai-api-key", b"sk-test")
            .expect("write");

        let read = found(store.read_account(SERVICE, "openai-api-key"));

        assert_eq!(read.expect("found").as_deref(), Some("sk-test"));
    }

    /// ook-reader's `any_other_keychain_error_is_unavailable`, over each of Rune's errors.
    #[test]
    fn any_other_keychain_error_is_unavailable() {
        for error in [
            CredentialError::Empty,
            CredentialError::Invalid,
            CredentialError::Unsupported,
            CredentialError::Denied,
            CredentialError::Failed("locked".to_owned()),
        ] {
            let read = found(Err(error.clone()));
            assert!(
                matches!(read, Err(SecretError::Unavailable(_))),
                "{error:?} read as {read:?}"
            );
        }
    }

    /// The live gate (#246, decision 3 on #244): Rune's Apple backend against the real login
    /// keychain. Run by hand on the Mac, alone, so no headless runtime in the process has turned
    /// `Credentials::system()` into the memory store:
    ///
    /// ```text
    /// cargo test -p ook-ui --lib -- --ignored --exact keychain::tests::live_keychain_round_trip --nocapture
    /// ```
    ///
    /// It uses a throwaway service and a unique account, never the app's own items, and deletes
    /// what it writes. The binary that writes the item reads and deletes it, so macOS shows no
    /// access prompt.
    #[test]
    #[ignore = "touches the real keychain"]
    fn live_keychain_round_trip() {
        let store = Keychain {
            store: Credentials::system(),
            service: "com.dimaportenko.ook.live-test",
        };
        assert!(
            store.store.is_persistent(),
            "Credentials::system() gave the memory store: run this test alone"
        );
        let name = format!("test-{}", std::process::id());
        let secret = "sk-test-live-round-trip";

        assert_eq!(store.get(&name).expect("read before set"), None);
        store.set(&name, secret).expect("set");
        assert_eq!(store.get(&name).expect("read after set").as_deref(), Some(secret));
        store.set(&name, "sk-test-replaced").expect("replace");
        assert_eq!(
            store.get(&name).expect("read after replace").as_deref(),
            Some("sk-test-replaced")
        );
        store.forget(&name).expect("forget");
        assert_eq!(store.get(&name).expect("read after forget"), None);
        store.forget(&name).expect("a second forget is a no-op");
        println!(
            "live_keychain_round_trip: {:?}, account {name}: set, read, replace, forget, forget again: ok",
            store
        );
    }
}
