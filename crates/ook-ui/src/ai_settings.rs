//! Settings › AI (slice 10, #246): each provider's group, with its API key row, laid out as
//! ook-reader's (`ui/settings.rs`: `ProviderSettings`, `ApiKeyControl`, `KeyStatus`).
//!
//! The key lives only in the keychain (ADR-0007), reached through `Services::secrets`. Every
//! call to it blocks, so each runs off the UI thread on a [`Latest`], and its answer lands in
//! `poll`. Launch never reads the store (decision 9 on #244): the status is asked for when the
//! AI section opens, and it's blank until the answer lands, never a wrong *Not set*. Save and
//! Forget run the same way and show their result when it lands.
//!
//! The key field is secure (masked, no undo, copy, IME, predictions or autocorrect, no value in
//! the accessibility tree, a redacted `Debug`), with no autofill: an API key isn't a login.
//! There's no reveal toggle, no "test key" button and no confirm on Forget (decision 4).

use std::sync::Arc;

use ook_core::ai::Provider;
use ook_core::secrets::{SecretError, SecretStore, api_key};
use rune::{Autofill, El, Latest, LiveRegion, TextEdit, TextStyle, Tx, Waker, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};
use zeroize::Zeroizing;

use crate::State;
use crate::theme::{ink, quiet};

/// What the app is given to keep keys in: the keychain in the apps, a fake in tests.
pub type Secrets = Arc<dyn SecretStore + Send + Sync>;

/// The one provider until ticket 8 (#253) adds Gemini's group.
const PROVIDER: Provider = Provider::OpenAi;

/// Under the OpenAI group, as ook-reader showed it.
const OPENAI_NOTE: &str = "OpenAI keeps API requests for 30 days by default.";

/// Where the provider's key stands, as the row says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyStatus {
    /// There's no store, or it failed: nothing can be saved.
    Unavailable,
    NotSet,
    Set,
}

impl KeyStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            KeyStatus::Unavailable => "Secret store unavailable",
            KeyStatus::NotSet => "Not set",
            KeyStatus::Set => "Key set",
        }
    }
}

/// What a store call was, so its answer is announced only when the reader asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Read,
    Save,
    Forget,
}

/// A store call's answer: whether a key is kept afterwards.
struct Answer {
    call: Call,
    set: Result<bool, SecretError>,
}

/// The AI section's state, kept in `State` across screens: the key field's draft, the status,
/// and the store call in flight.
pub(crate) struct Keys {
    /// `None` until the first answer since the section opened lands.
    status: Option<KeyStatus>,
    /// Whether the read as the section opened failed: the store can't be used until it's opened
    /// again. A failed Save or Forget shows *Secret store unavailable* too, but leaves Save on, so
    /// the kept text can be tried again.
    read_failed: bool,
    /// The key being typed or pasted. Cleared once a Save of it lands, kept if the Save failed
    /// (ook-reader's), and cleared when the section opens or the screen goes back. Secure: Rune's `text_input` reads
    /// every protection (masking, no undo, copy, IME or predictions, no accessibility value, a
    /// redacted `Debug`, zeroized buffers) from the model's `is_secure`, so this is the field's
    /// one `secure` (rune-kit's `TextInput::secure` would only repeat it).
    draft: TextEdit,
    /// The store call in flight. A newer call supersedes an older one's answer.
    call: Latest<Answer>,
    /// Counts the call's wakes, so `testing::settle` waits on the answers the app gets.
    #[cfg(feature = "testing")]
    probe: crate::testing::WakeProbe,
}

impl Default for Keys {
    fn default() -> Keys {
        Keys {
            status: None,
            read_failed: false,
            draft: TextEdit::default().secure(),
            call: Latest::default(),
            #[cfg(feature = "testing")]
            probe: crate::testing::WakeProbe::default(),
        }
    }
}

impl Keys {
    /// Takes the app's waker (`setup`), so a landed answer runs `poll`.
    pub(crate) fn set_waker(&self, wake: Waker) {
        #[cfg(feature = "testing")]
        let wake = self.probe.wrap(wake);
        self.call.set_waker(wake);
    }

    /// Whether a store call hasn't landed yet, or landed and `poll` hasn't taken it.
    pub(crate) fn busy(&self) -> bool {
        self.call.is_busy()
    }

    /// Whether a store call is still running (its answer hasn't landed).
    #[cfg(feature = "testing")]
    pub(crate) fn pending(&self) -> bool {
        self.call.is_pending()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn status(&self) -> Option<KeyStatus> {
        self.status
    }

    #[cfg(feature = "testing")]
    pub(crate) fn draft_is_empty(&self) -> bool {
        self.draft.text.is_empty()
    }

    /// The call's wakes so far.
    #[cfg(feature = "testing")]
    pub(crate) fn wakes(&self) -> u64 {
        self.probe.count()
    }

    /// Waits up to `timeout` for more than `seen` wakes.
    #[cfg(feature = "testing")]
    pub(crate) fn wait_past(&self, seen: u64, timeout: std::time::Duration) -> bool {
        self.probe.wait_past(seen, timeout).is_some()
    }
}

/// Runs `work` against the store off the UI thread. A test's `Services::secrets_hold` holds it
/// back first (`testing::hold_secrets`); the apps have none.
fn ask(s: &State, call: Call, work: impl FnOnce(&dyn SecretStore) -> Result<bool, SecretError> + Send + 'static) {
    let Some(store) = s.services.secrets.clone() else {
        return;
    };
    let hold = s.services.secrets_hold.clone();
    s.keys.call.request(store, move |store| {
        if let Some(hold) = hold {
            hold.wait_open();
        }
        Answer {
            call,
            set: work(store.as_ref()),
        }
    });
}

/// The AI section opened: forget what the last visit showed and ask the store where the key
/// stands. With no store it's unavailable at once. With a call still in flight (a Save or Forget
/// made before the section was left), it asks nothing: a read now could finish before that write
/// and show the wrong status (#257's review), so the status stays blank until the call's own
/// answer lands.
pub(crate) fn opened(s: &mut State) {
    clear_draft(s);
    s.keys.read_failed = false;
    s.keys.status = if s.services.secrets.is_some() {
        None
    } else {
        Some(KeyStatus::Unavailable)
    };
    if !s.keys.busy() {
        ask(s, Call::Read, |store| api_key::is_set(store, PROVIDER));
    }
}

/// Drops a typed key that wasn't saved (the section opening, the screen going back).
pub(crate) fn clear_draft(s: &mut State) {
    s.keys.draft.clear();
}

/// Whether Save would do anything: a key typed, a store to keep it in, and no call in flight.
fn can_save(s: &State) -> bool {
    !s.keys.draft.text.trim().is_empty() && available(s) && !s.keys.busy()
}

/// Whether the store can be used: there is one, and its read as the section opened didn't fail.
fn available(s: &State) -> bool {
    s.services.secrets.is_some() && !s.keys.read_failed
}

/// Save (and Enter in the field): keeps the typed key, trimmed, and lets go of the focus (the
/// phone's keyboard goes down; the caret stops blinking). The field clears when the Save lands;
/// if it failed, the key stays to be tried again.
fn save(s: &mut State, tx: &mut Tx) {
    if !can_save(s) {
        return;
    }
    // The worker's copy is wiped when the call is done with it.
    let key = Zeroizing::new(s.keys.draft.text.to_string());
    tx.blur();
    ask(s, Call::Save, move |store| {
        api_key::save(store, PROVIDER, &key).map(|_| true)
    });
    tx.instant();
}

/// Forget: removes the key from the store. No confirm (decision 4, ook-reader's). The button goes
/// once the answer lands, so it lets go of the focus now: Rune would otherwise hand the focus on
/// to the key field, whose caret would blink (and on the phone, its keyboard rise).
fn forget(s: &mut State, tx: &mut Tx) {
    if !available(s) || s.keys.busy() {
        return;
    }
    tx.blur();
    ask(s, Call::Forget, |store| {
        api_key::forget(store, PROVIDER).map(|()| false)
    });
    tx.instant();
}

/// Takes a landed store answer into the status. True when the view has to run again.
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(answer) = s.keys.call.take() else { return false };
    let status = match answer.set {
        Ok(true) => KeyStatus::Set,
        Ok(false) => KeyStatus::NotSet,
        Err(error) => {
            // The store's message says how it failed, never what a key is (ADR-0007).
            log::warn!("the {} API key ({:?}): {error}", PROVIDER.label(), answer.call);
            s.keys.read_failed |= answer.call == Call::Read;
            KeyStatus::Unavailable
        }
    };
    if answer.call == Call::Save && status == KeyStatus::Set {
        s.keys.draft.clear();
    }
    s.keys.status = Some(status);
    // Save and Forget were asked for: say how they went. The read as the section opens is the
    // row's own text.
    if answer.call != Call::Read {
        tx.announce(status.label(), LiveRegion::Polite);
    }
    true
}

/// The section's body: the OpenAI group, then the prompt template's (#248).
pub(crate) fn section(s: &State) -> El {
    col()
        .key("ai-groups")
        .w_full()
        .gap(8.0)
        .child(provider_group(s, PROVIDER))
        .child(crate::prompt_template::group(s, crate::prompt_template::Which::Global))
}

/// A provider's group: its heading, the key row, the key form and its note.
fn provider_group(s: &State, provider: Provider) -> El {
    let (theme, kit) = (s.theme(), s.kit());
    let slug = provider.slug();
    let name = provider.label();
    let status = s.keys.status;
    let key_set = status == Some(KeyStatus::Set);

    let status_row = row()
        .key(format!("{slug}-key-row"))
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text("API key")
                .a11y_hidden()
                .font(TextStyle::new(15.0, 400.0))
                .color(ink(theme))
                .grow(1.0),
        )
        .child(
            // Blank until the store's answer lands: never a wrong "Not set".
            text(status.map_or("", KeyStatus::label))
                .key(format!("{slug}-key-status"))
                .font(TextStyle::new(15.0, 400.0))
                .color(quiet(theme)),
        );

    let field = TextInput::new(&s.keys.draft)
        .label(format!("{name} API key"))
        .description(status.map_or("", KeyStatus::label))
        .placeholder(if key_set { "Replace key" } else { "Paste your key" })
        .autofill(Autofill::Off)
        .width(None)
        .on_edit(|s: &mut State| &mut s.keys.draft)
        .on_submit(save)
        .build(kit)
        .key(format!("{slug}-key-field"))
        .grow(1.0)
        .min_w(0.0);
    let save_button = Button::new("Save")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .disabled(!can_save(s))
        .on_press(save)
        .build(kit)
        .key(format!("{slug}-key-save"));
    let mut form = row()
        .key(format!("{slug}-key-form"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(field)
        .child(save_button);
    if key_set {
        form = form.child(
            Button::new("Forget")
                .variant(ButtonVariant::Danger)
                .control_size(ControlSize::Large)
                .disabled(s.keys.busy())
                .on_press(forget)
                .build(kit)
                .key(format!("{slug}-key-forget")),
        );
    }

    let mut group = col()
        .key(format!("{slug}-group"))
        .w_full()
        .gap(8.0)
        .child(
            text(name)
                .key(format!("{slug}-heading"))
                .role("heading")
                .level(3)
                .font(TextStyle::new(17.0, 600.0))
                .color(ink(theme))
                .pt(8.0),
        )
        .child(status_row)
        .child(form);
    if provider == Provider::OpenAi {
        group = group.child(
            text(OPENAI_NOTE)
                .key(format!("{slug}-note"))
                .font(TextStyle::new(13.0, 400.0))
                .color(quiet(theme))
                .wrap()
                .w_full(),
        );
    }
    group
}
