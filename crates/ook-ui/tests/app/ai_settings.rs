//! Settings › AI (#246, slice 10's tracer): the OpenAI key row. The key goes into the store the
//! app is given (`Services::secrets`: `Memory` here, the keychain in the apps) off the UI thread,
//! and the status says where it stands without ever showing it. Input goes in as the platform
//! sends it: typing as key events, ⌘V as `Command('v')` answered from a clipboard, a click on
//! the Mac and a finger on the phone. What's asserted is what the reader sees (the status, the
//! field, the tree) and what the store holds.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ook_core::secrets::{Memory, SecretError, SecretStore};
use ook_ui::testing::{self, CountingStore, TestLibrary, UnavailableStore, settle};
use ook_ui::{Secrets, Services};
use rune::{ClipboardContent, Key, KeyEvent, Mods};

use crate::settings::{Rt, centre_of, click, press, tap};
use crate::theme::{assert_still_for, run_out};

const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
/// The store's name for OpenAI's key (ook-reader's keychain account).
const ACCOUNT: &str = "openai-api-key";

fn mac_over(services: Services) -> Rt {
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

fn phone_over(services: Services) -> Rt {
    let mut rt = testing::headless(services, PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// The library's services with `store` as the secret store.
fn over(library: &TestLibrary, store: Secrets) -> Services {
    testing::with_secrets(library.services(), store)
}

/// From the library: the gear, then the AI section (from the sidebar, or the phone's list).
fn open_ai(rt: &mut Rt, press_at: fn(&mut Rt, (f32, f32))) {
    let gear = centre_of(rt, "library-settings");
    press_at(rt, gear);
    let section = centre_of(rt, "section-ai");
    press_at(rt, section);
}

fn typed(rt: &mut Rt, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.to_owned()),
        mods: Mods::default(),
    });
    settle(rt);
}

/// Focuses the key field with a click and types `key` into it.
fn type_key(rt: &mut Rt, key: &str) {
    let field = centre_of(rt, "openai-key-field");
    click(rt, field);
    typed(rt, key);
}

fn on_screen(rt: &Rt, key: &str) -> bool {
    rt.presented(key).is_some()
}

fn tree(rt: &Rt) -> String {
    rt.accessibility_json().to_string()
}

/// The accessibility node keyed `key`.
fn node(rt: &Rt, key: &str) -> serde_json::Value {
    fn find(v: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
        if v.get("key").and_then(|k| k.as_str()) == Some(key) {
            return Some(v.clone());
        }
        v.get("children")?.as_array()?.iter().find_map(|c| find(c, key))
    }
    find(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("{key} is in the tree"))
}

fn disabled(rt: &Rt, key: &str) -> bool {
    let states = node(rt, key).get("states").cloned().unwrap_or_default();
    states.as_array().is_some_and(|s| s.iter().any(|v| v == "disabled"))
}

/// The key field's editor: the node a screen reader reads, inside the field's box.
fn key_editor(rt: &Rt) -> serde_json::Value {
    fn find(v: &serde_json::Value) -> Option<serde_json::Value> {
        if v.get("key").and_then(|k| k.as_str()) == Some("input") {
            return Some(v.clone());
        }
        v.get("children")?.as_array()?.iter().find_map(find)
    }
    find(&node(rt, "openai-key-field")).expect("the key field has an editor")
}

fn stored(store: &dyn SecretStore) -> Option<String> {
    store.get(ACCOUNT).expect("the memory store reads")
}

/// The status line's text as drawn: blank while the store hasn't answered.
fn status_text(rt: &Rt) -> String {
    node(rt, "openai-key-status")
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// Typing a key and pressing Save keeps it in the store, clears the field and shows *Key set*;
/// Forget (shown only then) removes it and shows *Not set*. On the phone by finger and on the Mac
/// by click.
#[test]
fn save_and_forget_key() {
    let library = TestLibrary::new();
    for phone in [true, false] {
        let store = Arc::new(Memory::default());
        let services = over(&library, store.clone());
        let (mut rt, press_at) = if phone {
            (phone_over(services), tap as fn(&mut Rt, (f32, f32)))
        } else {
            (mac_over(services), click as fn(&mut Rt, (f32, f32)))
        };
        open_ai(&mut rt, press_at);
        assert_eq!(testing::key_status(&rt), Some("Not set"));
        assert!(!on_screen(&rt, "openai-key-forget"), "no Forget without a key");

        type_key(&mut rt, "sk-test");
        let save = centre_of(&rt, "openai-key-save");
        press_at(&mut rt, save);

        assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
        assert_eq!(testing::key_status(&rt), Some("Key set"));
        assert_eq!(status_text(&rt), "Key set");
        assert!(testing::key_draft_is_empty(&rt), "Save cleared the field");

        let forget = centre_of(&rt, "openai-key-forget");
        press_at(&mut rt, forget);
        assert_eq!(stored(store.as_ref()), None, "Forget removed the key from the store");
        assert_eq!(testing::key_status(&rt), Some("Not set"));
        assert!(!on_screen(&rt, "openai-key-forget"), "Forget goes with the key");
    }
}

/// A sloppy paste's spaces and line breaks don't reach the store: Enter saves what's typed,
/// trimmed (Enter is Save in the key field).
#[test]
fn saved_key_is_trimmed() {
    let library = TestLibrary::new();
    let store = Arc::new(Memory::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);

    type_key(&mut rt, "  sk-test  ");
    press(&mut rt, Key::Enter);

    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
    assert_eq!(testing::key_status(&rt), Some("Key set"));
}

/// ⌘V into the key field pastes from the clipboard (here a key copied with a trailing line
/// break, answered as the shell answers Rune's paste request), and Save keeps it trimmed.
#[test]
fn paste_into_key_field_saves_trimmed() {
    let library = TestLibrary::new();
    let store = Arc::new(Memory::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);
    let field = centre_of(&rt, "openai-key-field");
    click(&mut rt, field);

    rt.key(KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    let requests = rt.take_paste_requests();
    assert_eq!(requests.len(), 1, "⌘V asked the clipboard once");
    assert!(rt.complete_paste(requests[0].id, Some(ClipboardContent::new(" sk-test\n"))));
    settle(&mut rt);
    assert!(!testing::key_draft_is_empty(&rt), "the paste landed in the field");
    let save = centre_of(&rt, "openai-key-save");
    click(&mut rt, save);

    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
}

/// A store that fails every call, counting them: what a locked or missing keychain looks like.
#[derive(Default)]
struct FailingStore {
    calls: AtomicUsize,
}

impl SecretStore for FailingStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        UnavailableStore.get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        UnavailableStore.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        UnavailableStore.forget(name)
    }
}

/// With no store, or one whose read fails, the row says *Secret store unavailable*: Save is
/// disabled (the field stays enabled, so a key can be typed), a typed Save or Enter asks the
/// store nothing, and there's no Forget.
#[test]
fn key_status_unavailable_disables_save_and_forget() {
    let library = TestLibrary::new();
    // No store at all.
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    assert_eq!(testing::key_status(&rt), Some("Secret store unavailable"));
    assert_eq!(status_text(&rt), "Secret store unavailable");
    assert!(disabled(&rt, "openai-key-save"));
    assert!(!on_screen(&rt, "openai-key-forget"));

    // A store whose read fails.
    let failing = Arc::new(FailingStore::default());
    let mut rt = mac_over(over(&library, failing.clone()));
    open_ai(&mut rt, click);
    assert_eq!(failing.calls.load(Ordering::SeqCst), 1, "the section's read");
    assert_eq!(testing::key_status(&rt), Some("Secret store unavailable"));
    type_key(&mut rt, "sk-test");
    assert!(disabled(&rt, "openai-key-save"), "Save is disabled with a key typed");
    let save = centre_of(&rt, "openai-key-save");
    click(&mut rt, save);
    press(&mut rt, Key::Enter);
    assert_eq!(
        failing.calls.load(Ordering::SeqCst),
        1,
        "neither Save nor Enter asked the store"
    );
    assert!(!on_screen(&rt, "openai-key-forget"));
}

/// The status is blank until the store's answer lands (decision 9 on #244): never a wrong
/// *Not set* while the keychain is slow, and the section is drawn meanwhile.
#[test]
fn key_status_waits_for_the_store() {
    let library = TestLibrary::new();
    let store = Arc::new(Memory::default());
    store.set(ACCOUNT, "sk-test").expect("a key saved before");
    let mut rt = mac_over(testing::hold_secrets(over(&library, store)));
    open_ai(&mut rt, click);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        on_screen(&rt, "openai-key-field"),
        "the section is drawn while the store is held"
    );
    assert_eq!(testing::key_status(&rt), None);
    assert_eq!(status_text(&rt), "", "blank, not Not set");
    assert!(!tree(&rt).contains("Not set"));

    testing::release_secrets(&mut rt);
    settle(&mut rt);
    assert_eq!(testing::key_status(&rt), Some("Key set"));
    assert_eq!(status_text(&rt), "Key set");
}

/// Launch reads nothing from the store (decision 9): not the library, not the Settings screen's
/// first section. Only opening the AI section reads it, once.
#[test]
fn launch_never_reads_the_keychain() {
    let library = TestLibrary::new();
    library.seed_fixture("pg1661.epub");
    let store = Arc::new(CountingStore::default());
    let mut rt = mac_over(over(&library, store.clone()));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(store.calls(), 0, "the library launched without reading the store");
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    assert_eq!(store.calls(), 0, "Settings opened on Reader theme without reading it");
    let section = centre_of(&rt, "section-ai");
    click(&mut rt, section);
    assert_eq!(store.calls(), 1, "the AI section read it once");
}

/// The key field is a secure text field labelled "OpenAI API key", and what's typed into it is
/// never in the accessibility tree, typed or saved.
#[test]
fn key_field_is_secure_and_never_in_the_tree() {
    let library = TestLibrary::new();
    let store = Arc::new(Memory::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);
    type_key(&mut rt, "sk-test-secret");

    assert!(rt.has_secure_focus(), "the focused field is secure");
    let editor = key_editor(&rt);
    assert_eq!(
        editor.get("name").and_then(|n| n.as_str()),
        Some("OpenAI API key"),
        "{editor}"
    );
    assert_eq!(
        editor.get("role").and_then(|n| n.as_str()),
        Some("password-input"),
        "{editor}"
    );
    let shown = tree(&rt);
    assert!(!shown.contains("sk-test-secret"), "the typed key is in the tree");

    press(&mut rt, Key::Enter);
    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test-secret"));
    assert!(!tree(&rt).contains("sk-test-secret"), "the saved key is in the tree");
}

/// The sections are Reader theme, AI, Acknowledgements: in the phone's list (top to bottom) and
/// the Mac's sidebar, and a finger on AI opens it.
#[test]
fn settings_lists_ai_between_reader_theme_and_acknowledgements() {
    let library = TestLibrary::new();
    for phone in [true, false] {
        let services = over(&library, Arc::new(Memory::default()));
        let (mut rt, press_at) = if phone {
            (phone_over(services), tap as fn(&mut Rt, (f32, f32)))
        } else {
            (mac_over(services), click as fn(&mut Rt, (f32, f32)))
        };
        let gear = centre_of(&rt, "library-settings");
        press_at(&mut rt, gear);
        let ys: Vec<f32> = ["section-reader-theme", "section-ai", "section-acknowledgements"]
            .iter()
            .map(|key| centre_of(&rt, key).1)
            .collect();
        assert!(ys[0] < ys[1] && ys[1] < ys[2], "phone {phone}: {ys:?}");
        assert_eq!(node(&rt, "section-ai").get("name").and_then(|n| n.as_str()), Some("AI"));

        let section = centre_of(&rt, "section-ai");
        press_at(&mut rt, section);
        assert!(on_screen(&rt, "openai-heading"), "phone {phone}: the AI section opened");
        assert!(on_screen(&rt, "openai-note"));
        assert_eq!(testing::key_status(&rt), Some("Not set"));
    }
}

/// Settings › AI draws nothing at rest: as it opens (after the status lands), and after Save and
/// Forget have landed, on the phone and the Mac.
#[test]
fn not_animating_on_ai_settings() {
    let library = TestLibrary::new();
    for phone in [true, false] {
        let services = over(&library, Arc::new(Memory::default()));
        let (mut rt, press_at) = if phone {
            (phone_over(services), tap as fn(&mut Rt, (f32, f32)))
        } else {
            (mac_over(services), click as fn(&mut Rt, (f32, f32)))
        };
        open_ai(&mut rt, press_at);
        run_out(&mut rt);
        assert_still_for(&mut rt, 10.0, "AI, the status landed");
        let field = centre_of(&rt, "openai-key-field");
        press_at(&mut rt, field);
        typed(&mut rt, "sk-test");
        let save = centre_of(&rt, "openai-key-save");
        press_at(&mut rt, save);
        run_out(&mut rt);
        assert_eq!(testing::key_status(&rt), Some("Key set"));
        assert_still_for(&mut rt, 10.0, "after Save landed");
        let forget = centre_of(&rt, "openai-key-forget");
        press_at(&mut rt, forget);
        run_out(&mut rt);
        assert_still_for(&mut rt, 10.0, "after Forget landed");
    }
}

/// Settings › AI's accessibility shape: the AI heading, the OpenAI group's heading, the status,
/// the secure field named "OpenAI API key" (its status as its description, never a value), Save
/// (disabled with the field empty) and the note.
#[test]
fn a11y_settings_ai() {
    let library = TestLibrary::new();
    let mut rt = mac_over(over(&library, Arc::new(Memory::default())));
    open_ai(&mut rt, click);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/settings_ai.json",
        &rt.accessibility_json(),
    );
}

/// A store whose writes wait until [`WriteGated::open`], counting its reads: for "the section
/// is opened again while a Save is still being written".
#[derive(Default)]
struct WriteGated {
    inner: Memory,
    open: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
    reads: AtomicUsize,
}

impl WriteGated {
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

impl SecretStore for WriteGated {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_while(open, |open| !*open).unwrap());
        self.inner.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.inner.forget(name)
    }
}

/// A click without `settle`: for while a store call is held by the store itself, which `settle`
/// would wait on.
fn click_now(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    run_out(rt);
}

/// Leaving the AI section and coming back while a Save is still being written asks the store
/// nothing: a read then could finish before the write and show *Not set* for a key that's kept
/// (#257's review). The status is blank until the Save's own answer lands, *Key set*.
#[test]
fn reopening_ai_while_saving_waits_for_the_save() {
    let library = TestLibrary::new();
    let store = Arc::new(WriteGated::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);
    assert_eq!(store.reads.load(Ordering::SeqCst), 1, "the section's read");
    type_key(&mut rt, "sk-test");

    let save = centre_of(&rt, "openai-key-save");
    click_now(&mut rt, save);
    let reader_theme = centre_of(&rt, "section-reader-theme");
    click_now(&mut rt, reader_theme);
    let ai = centre_of(&rt, "section-ai");
    click_now(&mut rt, ai);
    assert_eq!(testing::key_status(&rt), None, "blank while the Save is written");

    store.open();
    settle(&mut rt);
    assert_eq!(store.reads.load(Ordering::SeqCst), 1, "no read raced the write");
    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
    assert_eq!(testing::key_status(&rt), Some("Key set"));
    assert!(on_screen(&rt, "openai-key-forget"));
}

/// A store whose first write fails, as a keychain prompt answered Deny does; the rest work.
#[derive(Default)]
struct FirstWriteFails {
    inner: Memory,
    writes: AtomicUsize,
}

impl SecretStore for FirstWriteFails {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.inner.get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        if self.writes.fetch_add(1, Ordering::SeqCst) == 0 {
            return UnavailableStore.set(name, value);
        }
        self.inner.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.inner.forget(name)
    }
}

/// A Save that fails keeps the typed key in the field (ook-reader's) and says *Secret store
/// unavailable*, with Save still on: pressing it again keeps the key, and only then does the
/// field clear.
#[test]
fn failed_save_keeps_the_key_to_retry() {
    let library = TestLibrary::new();
    let store = Arc::new(FirstWriteFails::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);
    type_key(&mut rt, "sk-test");

    let save = centre_of(&rt, "openai-key-save");
    click(&mut rt, save);
    assert_eq!(testing::key_status(&rt), Some("Secret store unavailable"));
    assert!(!testing::key_draft_is_empty(&rt), "the key stays in the field");
    assert!(!disabled(&rt, "openai-key-save"), "Save can be tried again");
    assert_eq!(stored(store.as_ref()), None);

    click(&mut rt, save);
    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
    assert_eq!(testing::key_status(&rt), Some("Key set"));
    assert!(testing::key_draft_is_empty(&rt), "a landed Save clears the field");
}

/// Back drops a key typed but not saved: on the phone, back to the list and into AI again, the
/// field is empty and nothing was written.
#[test]
fn back_drops_an_unsaved_key() {
    let library = TestLibrary::new();
    let store = Arc::new(Memory::default());
    let mut rt = phone_over(over(&library, store.clone()));
    open_ai(&mut rt, tap);
    let field = centre_of(&rt, "openai-key-field");
    tap(&mut rt, field);
    typed(&mut rt, "sk-test");
    assert!(!testing::key_draft_is_empty(&rt));

    let back = centre_of(&rt, "settings-back");
    tap(&mut rt, back);
    assert!(testing::key_draft_is_empty(&rt), "back dropped the typed key");
    assert_eq!(stored(store.as_ref()), None);
}
