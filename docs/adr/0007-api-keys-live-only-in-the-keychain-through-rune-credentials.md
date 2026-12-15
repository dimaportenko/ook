---
status: accepted
---

# API keys live only in the platform keychain, through Rune's `credentials`, and are never read at launch

> **Accepted by the user** as decisions 3, 7 and 9 of [Spec: Slice 10](https://github.com/dimaportenko/ook/issues/244), all signed off on 2026-12-13. Written in #246, the slice's tracer bullet.

A **provider**'s **API key** is kept only in the platform keychain, as a generic password under the service `com.dimaportenko.ook` with the account `<provider slug>-api-key` (`openai-api-key`, `gemini-api-key`). On macOS that is the login keychain; on iOS it is the data-protection keychain, in the access group the app's `keychain-access-groups` entitlement names (`$(AppIdentifierPrefix)com.dimaportenko.ook`, `apps/ios/Ook/Ook.entitlements`). The app reaches it through Rune's `rune::credentials` (`Credentials::system()`, `read_account` / `write_account` / `delete_account`), behind `ook-core`'s Rune-free `SecretStore` trait (`ook_core::secrets`), which `ook-ui` implements in `keychain.rs`.

A key is never written to the database, a log, a panic message, the accessibility tree or a `Debug` output: `SecretError` carries the store's message and never a value, the stores' `Debug` names entries only, the key field is secure (Rune's `TextEdit::secure`: masked, no undo, copy or IME, no accessibility value, a redacted `Debug`, zeroized buffers), and its status line says *Key set* / *Not set* / *Secret store unavailable*, never the key. The copies the app makes on the way to the store (the worker's copy of the typed key, `api_key::save`'s returned key) are `zeroize::Zeroizing`, wiped when dropped. `SecretStore::get` still returns a plain `String` (nothing reads a key before slice 11's chat, which can wrap it), and copies the platform's own API makes are outside the app's reach.

The keychain is **never read at launch**. Settings › AI asks for the key's status when its section opens, and chat (slice 11) asks whether its model's provider has a key when the panel opens and when the model changes (the missing-key note, #269), and reads the key when it sends. Every call runs off the UI thread (a `Latest` request whose answer lands in `poll`), because a keychain call blocks and can show a system prompt.

This supersedes [#20](https://github.com/dimaportenko/ook/issues/20)'s crate choice (`keyring-core` + `apple-native-keyring-store`, ook-reader's) and keeps #20's keychains. Rune's Apple backend had never run against a real keychain when this was decided, so #246 gated it: `live_keychain_round_trip` (`crates/ook-ui/src/keychain.rs`, `#[ignore]`) wrote, read, replaced and deleted an item in the Mac's login keychain under a throwaway service, and the iOS simulator saved a key, kept it across a relaunch and forgot it. Both passed, so the fallback to ook-reader's crates wasn't needed.

## Considered options

- **ook-reader's `keyring-core` + `apple-native-keyring-store`** (#20): known to work, but two more crates and a process-global default store, where Rune already ships a store with a headless memory mode. Kept as the fallback behind the same trait, had the live gate failed.
- **The database** (or a file in the data folder): simplest, and readable by anything that can read the folder, backups included. Rejected: a secret belongs in the keychain.
- **Reading the key at launch**, as ook-reader did (`main.rs`: "… chat model → secret store"): it costs launch time, and on macOS a rebuilt binary's first read shows a keychain prompt before the window is up. Rejected (decision 9).
- **The data-protection keychain on macOS too** (`kSecUseDataProtectionKeychain`): it needs a provisioning profile for the Mac app, which dev builds don't have. Rune doesn't set it on macOS, so the login keychain it is, as #20 chose.

## Consequences

- Headless runs (`--snap`, `--script`, the tests' `App::headless_runtime`) get Rune's process-wide memory store from `Credentials::system()`, so they never touch the person's keychain. Tests pass `ook_core::secrets::Memory` or `testing::UnavailableStore` as `Services::secrets` instead, one store per test.
- On macOS, unsigned dev binaries (`cargo run`, `just walk`) are re-signed ad hoc on each build, so the first read by a new build of a key an older build saved shows "ook-macos wants to use your confidential information stored in com.dimaportenko.ook". The person clicks Always Allow. Agents never answer it: their runs are headless or in the simulator, and the live test writes and deletes its own item from one binary, which doesn't prompt.
- The iOS entitlement changes the signed app. The team's development profile already grants `keychain-access-groups = F2MP7G7FM5.*`, so no profile repair or portal step should be needed; a device build that reports a mismatch may need one regeneration (`-allowProvisioningUpdates`) or a repair in Xcode's Signing & Capabilities. Simulator builds embed it in the binary's `__entitlements` section.
- Slice 12's import copies ook-reader's items (service `com.dimaportenko.ook-reader`, the same accounts) into this service, one to one (#11).

## Addendum: a chat is never logged (#259, spec #264)

A `ChatError`, a message, a passage and a reply are never logged: not through `log::`, a panic message, a logged `Debug`, or the probe's output. A 401's message echoes a masked form of the key (`Incorrect API key provided: sk-…abcd`), and the rest is what the reader asked and was told. A `ChatError` keeps only the provider's `error.message`, never the raw response body, and its `Display` is the one short line the chat panel shows. The rule is written beside `ChatError` (`crates/ook-ai/src/lib.rs`) and the chat panel's module (`crates/ook-ui/src/chat.rs`).
