//! Each provider's API key in a [`SecretStore`]. The entry names are ook-reader's
//! (`openai-api-key`, `gemini-api-key`), so slice 12's import copies its keychain items one to one
//! (#11). Ported from ook-reader's `src/secrets/api_key.rs` at `549b83d`.

use crate::ai::Provider;
use crate::secrets::{SecretError, SecretStore};
use zeroize::Zeroizing;

const OPENAI_API_KEY: &str = "openai-api-key";
/// Gemini's entry, kept here for slice 12's import before ticket 8 (#253) adds the provider.
#[allow(dead_code)]
const GEMINI_API_KEY: &str = "gemini-api-key";

/// The store's name for `provider`'s key (the keychain item's account).
pub fn entry(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenAi => OPENAI_API_KEY,
    }
}

/// `provider`'s key, or `None` when none is kept.
pub fn get(store: &dyn SecretStore, provider: Provider) -> Result<Option<String>, SecretError> {
    store.get(entry(provider))
}

/// Whether a key is kept for `provider`.
pub fn is_set(store: &dyn SecretStore, provider: Provider) -> Result<bool, SecretError> {
    Ok(get(store, provider)?.is_some())
}

/// Keeps `key` for `provider`, trimmed of the spaces and line breaks a paste brings, and returns
/// what was kept, wiped when it's dropped.
pub fn save(store: &dyn SecretStore, provider: Provider, key: &str) -> Result<Zeroizing<String>, SecretError> {
    let key = key.trim();
    store.set(entry(provider), key)?;
    Ok(Zeroizing::new(key.to_owned()))
}

/// Removes `provider`'s key.
pub fn forget(store: &dyn SecretStore, provider: Provider) -> Result<(), SecretError> {
    store.forget(entry(provider))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Memory;

    #[test]
    fn saving_a_key_stores_it_trimmed_and_hands_it_back() {
        let store = Memory::default();

        let saved = save(&store, Provider::OpenAi, "  key\n").expect("save the key");

        assert_eq!(saved.as_str(), "key");
        assert_eq!(store.get("openai-api-key").expect("read").as_deref(), Some("key"));
        assert!(is_set(&store, Provider::OpenAi).expect("read the key"));
    }

    /// ook-reader's `each_provider_keeps_its_key_in_its_own_entry`, with one provider until ticket
    /// 8: forgetting OpenAI's key leaves Gemini's entry (an ook-reader import's) alone.
    #[test]
    fn each_provider_keeps_its_key_in_its_own_entry() {
        let store = Memory::default();
        store.set(GEMINI_API_KEY, "gemini").expect("an imported Gemini key");

        save(&store, Provider::OpenAi, "openai").expect("save the OpenAI key");
        assert_eq!(get(&store, Provider::OpenAi).expect("read").as_deref(), Some("openai"));
        forget(&store, Provider::OpenAi).expect("forget the OpenAI key");

        assert_eq!(store.get(GEMINI_API_KEY).expect("read").as_deref(), Some("gemini"));
        assert!(!is_set(&store, Provider::OpenAi).expect("read the OpenAI key"));
    }
}
