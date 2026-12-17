//! Settings › AI (#246, slice 10's tracer): the OpenAI key row, and Gemini's after it (#253). The
//! key goes into the store the app is given (`Services::secrets`: `Memory` here, the keychain in
//! the apps) off the UI thread, and the status says where it stands without ever showing it.
//! Input goes in as the platform sends it: typing as key events, ⌘V as `Command('v')` answered from a clipboard, a click on
//! the Mac and a finger on the phone. What's asserted is what the reader sees (the status, the
//! field, the tree) and what the store holds.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ook_core::ai::{DEFAULT_PROMPT_TEMPLATE, Provider};
use ook_core::library::PromptTemplateScope;
use ook_core::secrets::{Memory, SecretError, SecretStore};
use ook_ui::testing::{self, CountingStore, TestLibrary, UnavailableStore, settle};
use ook_ui::{Secrets, Services};
use rune::{ClipboardContent, Ime, Key, KeyEvent, Mods};

use crate::settings::{Rt, centre_of, click, press, tap};
use crate::theme::{assert_still_for, run_out};

const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
/// The store's name for OpenAI's key (ook-reader's keychain account).
const ACCOUNT: &str = "openai-api-key";
/// Gemini's (ook-reader's too).
const GEMINI_ACCOUNT: &str = "gemini-api-key";
/// The store calls the section makes as it opens: one read per provider.
const READS: usize = Provider::ALL.len();

/// A Mac window tall enough to show the whole AI section, the template's editor included
/// (#318 §9's groups: about 960 pt from the header to the hint).
fn mac_over(services: Services) -> Rt {
    let mut rt = testing::headless(services, (800.0, 1000.0), 2.0);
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
    editor_in(rt, "openai-key-field")
}

/// The editor inside the field keyed `field`.
fn editor_in(rt: &Rt, field: &str) -> serde_json::Value {
    fn find(v: &serde_json::Value) -> Option<serde_json::Value> {
        if v.get("key").and_then(|k| k.as_str()) == Some("input") {
            return Some(v.clone());
        }
        v.get("children")?.as_array()?.iter().find_map(find)
    }
    find(&node(rt, field)).expect("the key field has an editor")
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
    assert_eq!(failing.calls.load(Ordering::SeqCst), READS, "the section's reads");
    assert_eq!(testing::key_status(&rt), Some("Secret store unavailable"));
    type_key(&mut rt, "sk-test");
    assert!(disabled(&rt, "openai-key-save"), "Save is disabled with a key typed");
    let save = centre_of(&rt, "openai-key-save");
    click(&mut rt, save);
    press(&mut rt, Key::Enter);
    assert_eq!(
        failing.calls.load(Ordering::SeqCst),
        READS,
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
    assert_eq!(store.calls(), READS, "the AI section read each provider's key once");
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

/// A store whose OpenAI writes wait until [`WriteGated::open`], counting its reads: for "the section
/// is opened again while a Save is still being written".
#[derive(Default)]
pub(crate) struct WriteGated {
    inner: Memory,
    open: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
    reads: AtomicUsize,
}

impl WriteGated {
    /// One with OpenAI's key already kept (a made-up one).
    pub(crate) fn with_key(key: &str) -> WriteGated {
        let store = WriteGated::default();
        store.inner.set(ACCOUNT, key).expect("the memory store writes");
        store
    }

    pub(crate) fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

impl SecretStore for WriteGated {
    /// Counts OpenAI's reads only: Gemini's row has no call in flight, so it reads as it opens.
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        if name == ACCOUNT {
            self.reads.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.get(name)
    }

    /// Only OpenAI's writes wait: Gemini's go straight through (`the_two_key_rows_…`).
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        if name == ACCOUNT {
            let open = self.open.lock().unwrap();
            drop(self.opened.wait_while(open, |open| !*open).unwrap());
        }
        self.inner.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.inner.forget(name)
    }
}

/// A click without `settle`: for while a store call is held by the store itself, which `settle`
/// would wait on.
pub(crate) fn click_now(rt: &mut Rt, (x, y): (f32, f32)) {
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

/// Runs frames until `done`, for a store call the test's own store is holding the other row's
/// beside (`settle` would wait on that one). Gives up after 5 s.
fn frames_until(rt: &mut Rt, what: &str, done: impl Fn(&Rt) -> bool) {
    let start = std::time::Instant::now();
    while !done(rt) {
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "waited for {what}");
        rt.frame(0.0);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The two key rows are independent while a call is in flight: with OpenAI's Save still being
/// written, Gemini's Save and Forget stay enabled and go through, its status lands, and OpenAI's
/// status doesn't move (it isn't *Key set*) until its own write is released.
#[test]
fn the_two_key_rows_are_independent_while_a_call_is_in_flight() {
    let library = TestLibrary::new();
    let store = Arc::new(WriteGated::default());
    let mut rt = mac_over(over(&library, store.clone()));
    open_ai(&mut rt, click);
    type_key(&mut rt, "sk-test");
    let field = centre_of(&rt, "gemini-key-field");
    click(&mut rt, field);
    typed(&mut rt, "AIza-test");
    let gemini = |rt: &Rt| testing::provider_key_status(rt, Provider::Gemini);
    let openai = |rt: &Rt| testing::provider_key_status(rt, Provider::OpenAi);

    let save = centre_of(&rt, "openai-key-save");
    click_now(&mut rt, save);
    assert!(disabled(&rt, "openai-key-save"), "OpenAI's Save waits for its write");
    assert!(!disabled(&rt, "gemini-key-save"), "Gemini's Save stays enabled");
    let save = centre_of(&rt, "gemini-key-save");
    click_now(&mut rt, save);
    frames_until(&mut rt, "Gemini's Save", |rt| gemini(rt) == Some("Key set"));
    assert_eq!(store.get(GEMINI_ACCOUNT).unwrap().as_deref(), Some("AIza-test"));
    assert_eq!(stored(store.as_ref()), None, "OpenAI's write is still held");
    assert_eq!(openai(&rt), Some("Not set"), "OpenAI's status hasn't moved");
    assert!(disabled(&rt, "openai-key-save"));

    assert!(!disabled(&rt, "gemini-key-forget"), "Gemini's Forget stays enabled");
    let forget = centre_of(&rt, "gemini-key-forget");
    click_now(&mut rt, forget);
    frames_until(&mut rt, "Gemini's Forget", |rt| gemini(rt) == Some("Not set"));
    assert_eq!(store.get(GEMINI_ACCOUNT).unwrap(), None);
    assert_eq!(openai(&rt), Some("Not set"), "still waiting on its own write");

    store.open();
    settle(&mut rt);
    assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"));
    assert_eq!((openai(&rt), gemini(&rt)), (Some("Key set"), Some("Not set")));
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

// ── Gemini's key (#253) ──────────────────────────────────────────────────────────────────────

/// Gemini's group comes after OpenAI's and before the prompt template's, with the same key row:
/// a heading, a secure field labelled "Gemini API key", Save, and no note. Its key is its own:
/// saving Gemini's (trimmed) writes only `gemini-api-key`, and forgetting it leaves OpenAI's key
/// and status alone, as forgetting OpenAI's leaves Gemini's. On the phone by finger and on the Mac
/// by click.
#[test]
fn gemini_key_saves_and_forgets_on_its_own() {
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
        let ys: Vec<f32> = ["openai-group", "gemini-group", "template-group"]
            .iter()
            .map(|key| centre_of(&rt, key).1)
            .collect();
        assert!(ys[0] < ys[1] && ys[1] < ys[2], "phone {phone}: {ys:?}");
        assert_eq!(
            node(&rt, "gemini-heading").get("name").and_then(|n| n.as_str()),
            Some("Gemini")
        );
        assert!(!on_screen(&rt, "gemini-note"), "Gemini's group has no note");
        let gemini = |rt: &Rt| testing::provider_key_status(rt, Provider::Gemini);
        let openai = |rt: &Rt| testing::provider_key_status(rt, Provider::OpenAi);
        assert_eq!((openai(&rt), gemini(&rt)), (Some("Not set"), Some("Not set")));

        let field = centre_of(&rt, "gemini-key-field");
        press_at(&mut rt, field);
        typed(&mut rt, " AIza-test\n");
        assert!(rt.has_secure_focus(), "phone {phone}: Gemini's field is secure");
        let save = centre_of(&rt, "gemini-key-save");
        press_at(&mut rt, save);
        assert_eq!(store.get(GEMINI_ACCOUNT).unwrap().as_deref(), Some("AIza-test"));
        assert_eq!(stored(store.as_ref()), None, "OpenAI's entry untouched");
        assert_eq!((openai(&rt), gemini(&rt)), (Some("Not set"), Some("Key set")));
        assert!(testing::provider_key_draft_is_empty(&rt, Provider::Gemini));
        assert!(!on_screen(&rt, "openai-key-forget"), "phone {phone}");

        type_key_with(&mut rt, press_at, "sk-test");
        let save = centre_of(&rt, "openai-key-save");
        press_at(&mut rt, save);
        assert_eq!((openai(&rt), gemini(&rt)), (Some("Key set"), Some("Key set")));

        let forget = centre_of(&rt, "gemini-key-forget");
        press_at(&mut rt, forget);
        assert_eq!(store.get(GEMINI_ACCOUNT).unwrap(), None, "Forget removed Gemini's key");
        assert_eq!(stored(store.as_ref()).as_deref(), Some("sk-test"), "OpenAI's kept");
        assert_eq!((openai(&rt), gemini(&rt)), (Some("Key set"), Some("Not set")));
        assert!(on_screen(&rt, "openai-key-forget") && !on_screen(&rt, "gemini-key-forget"));

        let forget = centre_of(&rt, "openai-key-forget");
        press_at(&mut rt, forget);
        assert_eq!(stored(store.as_ref()), None);
        assert_eq!((openai(&rt), gemini(&rt)), (Some("Not set"), Some("Not set")));
    }
}

/// Gemini's key field reads as "Gemini API key", a secure field, and what's typed in it is never
/// in the tree.
#[test]
fn gemini_key_field_is_secure_and_never_in_the_tree() {
    let library = TestLibrary::new();
    let mut rt = mac_over(over(&library, Arc::new(Memory::default())));
    open_ai(&mut rt, click);
    let field = centre_of(&rt, "gemini-key-field");
    click(&mut rt, field);
    typed(&mut rt, "AIza-test-secret");

    let editor = editor_in(&rt, "gemini-key-field");
    assert_eq!(
        editor.get("name").and_then(|n| n.as_str()),
        Some("Gemini API key"),
        "{editor}"
    );
    assert_eq!(
        editor.get("role").and_then(|n| n.as_str()),
        Some("password-input"),
        "{editor}"
    );
    assert!(!tree(&rt).contains("AIza-test-secret"));
}

/// Focuses OpenAI's key field with `press_at` and types `key` into it.
fn type_key_with(rt: &mut Rt, press_at: fn(&mut Rt, (f32, f32)), key: &str) {
    let field = centre_of(rt, "openai-key-field");
    press_at(rt, field);
    typed(rt, key);
}

// ── The prompt template (#248) ────────────────────────────────────────────────────────────────

/// A frame at 60 Hz.
const FRAME: f64 = 1.0 / 60.0;

/// Runs `seconds` of frames.
fn wait(rt: &mut Rt, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as usize {
        rt.frame(FRAME);
    }
}

fn chord(rt: &mut Rt, c: char) {
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
}

/// Focuses the template editor with a click and selects all of it (⌘A), so what's typed next
/// replaces it.
fn select_template(rt: &mut Rt) {
    let field = centre_of(rt, "template-field");
    click(rt, field);
    chord(rt, 'a');
}

/// Replaces the template with `text`, typed: a key event for the lot, as `typed` sends.
fn retype_template(rt: &mut Rt, text: &str) {
    select_template(rt);
    rt.key(KeyEvent {
        key: Key::Text(text.to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
}

/// The global template the library keeps as the reader's own, or `None` while it's the default:
/// read through a connection of its own, as the next launch would.
fn saved_template(library: &TestLibrary) -> Option<String> {
    let view = library
        .library()
        .prompt_template(PromptTemplateScope::Global)
        .expect("the template reads");
    view.custom.then_some(view.text)
}

fn template_status_text(rt: &Rt) -> String {
    node(rt, "template-status")
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// The AI section opens on the default template, word for word, *Default*, with Reset disabled;
/// once an edit is saved it's *Custom* and Reset is on. The editor is named "Global prompt
/// template" with its status as its description, and the placeholders are listed under it.
#[test]
fn global_template_shows_default_until_edited() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);

    assert_eq!(testing::template_text(&rt), DEFAULT_PROMPT_TEMPLATE);
    assert_eq!(template_status_text(&rt), "Default");
    assert!(disabled(&rt, "template-reset"));
    assert!(tree(&rt).contains("Placeholders: {title} {author} {chapter} {selection}"));

    retype_template(&mut rt, "Explain {selection}");
    wait(&mut rt, 0.6);

    assert_eq!(template_status_text(&rt), "Custom");
    assert!(!disabled(&rt, "template-reset"));
    assert_eq!(saved_template(&library).as_deref(), Some("Explain {selection}"));
}

/// Reset to default drops the reader's template: the editor shows the default, *Default*, Reset
/// is disabled again, and the library keeps nothing of its own.
#[test]
fn global_template_reset() {
    let library = TestLibrary::new();
    library
        .library()
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
        .unwrap();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    assert_eq!(testing::template_text(&rt), "Explain {selection}");
    assert_eq!(template_status_text(&rt), "Custom");

    let reset = centre_of(&rt, "template-reset");
    click(&mut rt, reset);

    assert_eq!(saved_template(&library), None);
    assert_eq!(testing::template_text(&rt), DEFAULT_PROMPT_TEMPLATE);
    assert_eq!(template_status_text(&rt), "Default");
    assert!(disabled(&rt, "template-reset"));
}

/// Pasting the default back over a custom template saves it as not custom: *Default*, with
/// nothing of the reader's own kept (the library's `is_unset` rule).
#[test]
fn typing_the_default_back_shows_default() {
    let library = TestLibrary::new();
    library
        .library()
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
        .unwrap();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    select_template(&mut rt);

    chord(&mut rt, 'v');
    let requests = rt.take_paste_requests();
    assert_eq!(requests.len(), 1, "⌘V asked the clipboard once");
    assert!(rt.complete_paste(requests[0].id, Some(ClipboardContent::new(DEFAULT_PROMPT_TEMPLATE))));
    wait(&mut rt, 0.6);

    assert_eq!(testing::template_text(&rt), DEFAULT_PROMPT_TEMPLATE);
    assert_eq!(template_status_text(&rt), "Default");
    assert_eq!(saved_template(&library), None);
}

/// Decision 5: the template is saved 0.5 s after the last edit, not before: a second edit 0.4 s
/// in pushes the save on, to 0.5 s after it.
#[test]
fn template_saved_after_typing_stops() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);

    retype_template(&mut rt, "Explain");
    wait(&mut rt, 0.4);
    assert_eq!(saved_template(&library), None, "0.4 s after the edit");
    typed(&mut rt, " {selection}");
    wait(&mut rt, 0.4);
    assert_eq!(saved_template(&library), None, "0.4 s after the second edit");
    wait(&mut rt, 0.15);

    assert_eq!(saved_template(&library).as_deref(), Some("Explain {selection}"));
    assert_eq!(template_status_text(&rt), "Custom");
}

/// An edit not saved yet is saved when the editor loses focus (here to the key field), at once; an
/// emptied template fills back in with the default once it's left.
#[test]
fn template_saved_when_the_editor_loses_focus() {
    let library = TestLibrary::new();
    let mut rt = mac_over(over(&library, Arc::new(Memory::default())));
    open_ai(&mut rt, click);
    retype_template(&mut rt, "Explain {selection}");
    assert!(testing::template_waiting(&rt));

    let key_field = centre_of(&rt, "openai-key-field");
    click(&mut rt, key_field);

    assert_eq!(saved_template(&library).as_deref(), Some("Explain {selection}"));
    assert!(!testing::template_waiting(&rt));
    assert_eq!(template_status_text(&rt), "Custom");

    // Emptied, then left: it's the default again, and the editor fills back in with it
    // (ook-reader's).
    select_template(&mut rt);
    press(&mut rt, Key::Backspace);
    assert_eq!(testing::template_text(&rt), "");
    click(&mut rt, key_field);

    assert_eq!(saved_template(&library), None);
    assert_eq!(testing::template_text(&rt), DEFAULT_PROMPT_TEMPLATE);
    assert_eq!(template_status_text(&rt), "Default");
}

/// An edit not saved yet is saved when the screen closes, at once: by the back button on the Mac,
/// by Escape in the editor (which goes back too), by the phone's back to the list, and by leaving
/// for another section, by click or by VoiceOver (which moves no focus, so no blur saves).
#[test]
fn template_saved_when_the_screen_closes() {
    let library = TestLibrary::new();
    type Leave = (&'static str, fn(&mut Rt));
    let leave: [Leave; 5] = [
        ("the back button", |rt| {
            let back = centre_of(rt, "settings-back");
            click(rt, back);
        }),
        ("Escape in the editor", |rt| press(rt, Key::Escape)),
        ("the phone's back to the list", |rt| {
            let back = centre_of(rt, "settings-back");
            tap(rt, back);
        }),
        ("another section", |rt| {
            let reader_theme = centre_of(rt, "section-reader-theme");
            click(rt, reader_theme);
        }),
        // VoiceOver activates the entry without moving the keyboard focus, so the editor never
        // hears a blur: the section's change saves.
        ("another section by VoiceOver", |rt| {
            assert!(rt.accessibility_action("section-reader-theme", rune::a11y::Action::Click, None));
            settle(rt);
        }),
    ];
    for (i, (how, leave)) in leave.into_iter().enumerate() {
        let phone = how.contains("phone");
        let mut rt = if phone {
            phone_over(library.services())
        } else {
            mac_over(library.services())
        };
        open_ai(&mut rt, if phone { tap } else { click });
        let text = format!("Explain {{selection}} {i}");
        retype_template(&mut rt, &text);

        leave(&mut rt);

        assert_eq!(saved_template(&library), Some(text), "{how}");
        if how == "Escape in the editor" {
            assert!(!on_screen(&rt, "settings-screen"), "Escape went back to the library");
        }
    }
}

/// A saved template is what the editor shows after a relaunch, *Custom*.
#[test]
fn template_survives_restart() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    retype_template(&mut rt, "Explain {selection}");
    wait(&mut rt, 0.6);
    drop(rt);

    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);

    assert_eq!(testing::template_text(&rt), "Explain {selection}");
    assert_eq!(template_status_text(&rt), "Custom");
}

/// Escape during an input method's composition is the composition's: the Settings screen stays.
/// Once the composition is done, Escape goes back as before.
#[test]
fn escape_during_composition_does_not_close() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    let field = centre_of(&rt, "template-field");
    click(&mut rt, field);

    // A dead key's composition (⌥E on a US layout): the cheapest marked text to draw.
    rt.ime(Ime::Preedit("´".to_owned(), Some((2, 2)), Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(on_screen(&rt, "settings-screen"), "the composition took Escape");

    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!on_screen(&rt, "settings-screen"), "then Escape went back");
}

/// While a save waits for typing to stop, nothing animates: the wait is a wake no later than the
/// save's deadline (the focused editor's caret blinks on wakes of its own), never a frame. Once
/// the save has landed and the editor lets go of the focus, nothing is drawn at all.
#[test]
fn not_animating_while_a_save_waits() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    let field = centre_of(&rt, "template-field");
    click(&mut rt, field);
    // The focus ring's spring, before the edit.
    run_out(&mut rt);
    chord(&mut rt, 'a');
    typed(&mut rt, "Explain {selection}");
    let due = rt.clock() + 0.5;
    let wake = rt.wake_deadline().expect("a wake for the save");
    assert!(
        wake <= due + 1e-9,
        "the first wake ({wake}) is no later than the save ({due})"
    );

    while rt.clock() < due - 1e-9 {
        assert!(
            !rt.animating,
            "a frame was asked for at {} while the save waits",
            rt.clock()
        );
        rt.frame(FRAME);
    }
    rt.frame(FRAME);
    assert_eq!(saved_template(&library).as_deref(), Some("Explain {selection}"));

    let heading = centre_of(&rt, "template-heading");
    click(&mut rt, heading);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "after the save, the editor let go");
}

/// The save after typing stops is a wake of its own at the deadline (`Tx::wake_at_key`), so a host
/// that sleeps until it's woken still saves. Pinned in an unfocused window, where no caret blinks
/// and so no other wake hides it (Rune blinks carets only in a focused window); the editor keeps
/// its focus within the window, so nothing saves early.
#[test]
fn the_save_waits_on_its_own_wake_in_an_unfocused_window() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    rt.window_focus(false);
    open_ai(&mut rt, click);
    let field = centre_of(&rt, "template-field");
    click(&mut rt, field);
    run_out(&mut rt);
    assert_eq!(rt.wake_deadline(), None, "nothing waits before the edit");

    chord(&mut rt, 'a');
    typed(&mut rt, "Explain {selection}");
    let due = rt.clock() + 0.5;

    assert_eq!(rt.wake_deadline(), Some(due));
    assert!(testing::template_waiting(&rt));
}

/// Text an input method commits (a CJK composition, dictation) is an edit like typing: it's saved
/// once typing stops. The marked text before the commit is not.
#[test]
fn committed_input_method_text_is_saved() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    select_template(&mut rt);

    rt.ime(Ime::Preedit("にほん".to_owned(), Some((9, 9)), Vec::new()));
    rt.frame(0.0);
    assert!(!testing::template_waiting(&rt), "marked text isn't an edit yet");
    rt.ime(Ime::Commit("日本 {selection}".to_owned()));
    rt.frame(0.0);
    wait(&mut rt, 0.6);

    assert_eq!(saved_template(&library).as_deref(), Some("日本 {selection}"));
}

/// The window losing focus saves a waiting edit at once: on a Mac quit (⌘Q) and an iOS
/// backgrounding the display link stops, so the 0.5 s wake may never come. Rune's `on_blur` fires
/// on window deactivation too.
#[test]
fn template_saved_when_the_window_loses_focus() {
    let library = TestLibrary::new();
    let mut rt = mac_over(library.services());
    open_ai(&mut rt, click);
    retype_template(&mut rt, "Explain {selection}");
    assert!(testing::template_waiting(&rt));
    assert_eq!(saved_template(&library), None, "not saved yet");

    rt.window_focus(false);
    rt.frame(0.0);

    assert_eq!(saved_template(&library).as_deref(), Some("Explain {selection}"));
    assert!(!testing::template_waiting(&rt));
}
