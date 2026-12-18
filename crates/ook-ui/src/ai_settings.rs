//! Settings › AI (slice 10, #246, #253): each provider's group (OpenAI's, then Gemini's), with its
//! API key row, laid out as ook-reader's (`ui/settings.rs`: `ProviderSettings`, `ApiKeyControl`,
//! `KeyStatus`). Each provider's row is its own: its status, its field, and its store calls, so
//! saving or forgetting one key never waits on, or touches, the other.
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
use rune_kit::TextInput;
use zeroize::Zeroizing;

use crate::State;
use crate::theme::{field_text, ink, quiet};

/// What the app is given to keep keys in: the keychain in the apps, a fake in tests.
pub type Secrets = Arc<dyn SecretStore + Send + Sync>;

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

/// The chat panel's answer on whether a provider's key is set (#269): the note's, never the key.
pub(crate) struct ChatKey {
    pub(crate) provider: Provider,
    pub(crate) set: Result<bool, SecretError>,
}

/// The AI section's state, kept in `State` across screens: each provider's key row, in
/// [`Provider::ALL`]'s order, and the chat panel's check of its model's key.
#[derive(Default)]
pub(crate) struct Keys {
    rows: [KeyRow; Provider::ALL.len()],
    /// The chat panel's store call (`chat::check_key`): kept here, beside the rows, so whatever
    /// waits on the store's answers (`testing::settle`, `--snap --settle`) waits on it too.
    pub(crate) chat: Latest<ChatKey>,
    /// Counts the calls' wakes, every row's, so `testing::settle` waits on the answers the app
    /// gets.
    #[cfg(feature = "testing")]
    probe: crate::testing::WakeProbe,
    /// A test's store that answers at once (`testing::store_answers_at_once`): the chat's check
    /// waits on the UI thread for its answer, so it lands before that frame's `poll`.
    #[cfg(feature = "testing")]
    pub(crate) at_once: bool,
}

/// One provider's key row: the key field's draft, the status, and the store call in flight.
struct KeyRow {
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
}

impl Default for KeyRow {
    fn default() -> KeyRow {
        KeyRow {
            status: None,
            read_failed: false,
            draft: TextEdit::default().secure(),
            call: Latest::default(),
        }
    }
}

/// Where `provider`'s row is in [`Keys::rows`].
fn index(provider: Provider) -> usize {
    Provider::ALL
        .iter()
        .position(|&p| p == provider)
        .expect("every provider is in Provider::ALL")
}

impl Keys {
    fn row(&self, provider: Provider) -> &KeyRow {
        &self.rows[index(provider)]
    }

    fn row_mut(&mut self, provider: Provider) -> &mut KeyRow {
        &mut self.rows[index(provider)]
    }

    /// Takes the app's waker (`setup`), so a landed answer runs `poll`.
    pub(crate) fn set_waker(&self, wake: Waker) {
        #[cfg(feature = "testing")]
        let wake = self.probe.wrap(wake);
        for row in &self.rows {
            row.call.set_waker(wake.clone());
        }
        self.chat.set_waker(wake);
    }

    /// Whether any store call hasn't landed yet, or landed and `poll` hasn't taken it.
    pub(crate) fn busy(&self) -> bool {
        self.rows.iter().any(|row| row.call.is_busy()) || self.chat.is_busy()
    }

    /// Whether a store call is owed to the app: one that's landed and not taken, or one still
    /// running that a test's gate isn't holding back (`held`).
    #[cfg(feature = "testing")]
    pub(crate) fn owed(&self, held: bool) -> bool {
        self.rows
            .iter()
            .map(|row| (row.call.is_busy(), row.call.is_pending()))
            .chain([(self.chat.is_busy(), self.chat.is_pending())])
            .any(|(busy, pending)| busy && !(held && pending))
    }

    /// Which calls' answers have landed and `poll` hasn't taken them yet: each row's, then the
    /// chat's.
    #[cfg(feature = "testing")]
    pub(crate) fn untaken(&self) -> [bool; Provider::ALL.len() + 1] {
        let mut untaken = [false; Provider::ALL.len() + 1];
        for (slot, row) in untaken.iter_mut().zip(&self.rows) {
            *slot = row.call.is_busy() && !row.call.is_pending();
        }
        untaken[Provider::ALL.len()] = self.chat.is_busy() && !self.chat.is_pending();
        untaken
    }

    #[cfg(feature = "testing")]
    pub(crate) fn status(&self, provider: Provider) -> Option<KeyStatus> {
        self.row(provider).status
    }

    #[cfg(feature = "testing")]
    pub(crate) fn draft_is_empty(&self, provider: Provider) -> bool {
        self.row(provider).draft.text.is_empty()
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

    /// With [`Keys::at_once`], waits for the answer to a call made after `seen` wakes to land.
    #[cfg(feature = "testing")]
    pub(crate) fn land_at_once(&self, seen: u64) {
        if self.at_once && !self.wait_past(seen, std::time::Duration::from_secs(30)) {
            panic!("the secret store didn't answer the chat's check for 30 s (is it held?)");
        }
    }
}

/// Runs `work` against the store off the UI thread. A test's `Services::secrets_hold` holds it
/// back first (`testing::hold_secrets`); the apps have none.
fn ask(
    s: &State,
    provider: Provider,
    call: Call,
    work: impl FnOnce(&dyn SecretStore) -> Result<bool, SecretError> + Send + 'static,
) {
    let Some(store) = s.services.secrets.clone() else {
        return;
    };
    let hold = s.services.secrets_hold.clone();
    s.keys.row(provider).call.request(store, move |store| {
        if let Some(hold) = hold {
            hold.wait_open();
        }
        Answer {
            call,
            set: work(store.as_ref()),
        }
    });
}

/// The AI section opened: forget what the last visit showed and ask the store where each key
/// stands. With no store they're unavailable at once. With a row's call still in flight (a Save or
/// Forget made before the section was left), that row asks nothing: a read now could finish
/// before that write and show the wrong status (#257's review), so its status stays blank until
/// the call's own answer lands.
pub(crate) fn opened(s: &mut State) {
    clear_draft(s);
    let has_store = s.services.secrets.is_some();
    for provider in Provider::ALL {
        let row = s.keys.row_mut(provider);
        row.read_failed = false;
        row.status = if has_store { None } else { Some(KeyStatus::Unavailable) };
        if !row.call.is_busy() {
            ask(s, provider, Call::Read, move |store| api_key::is_set(store, provider));
        }
    }
}

/// Drops the typed keys that weren't saved (the section opening, the screen going back).
pub(crate) fn clear_draft(s: &mut State) {
    for row in &mut s.keys.rows {
        row.draft.clear();
    }
}

/// Whether Save would do anything: a key typed, a store to keep it in, and no call in flight.
fn can_save(s: &State, provider: Provider) -> bool {
    let row = s.keys.row(provider);
    !row.draft.text.trim().is_empty() && available(s, provider) && !row.call.is_busy()
}

/// Whether the store can be used: there is one, and its read as the section opened didn't fail.
fn available(s: &State, provider: Provider) -> bool {
    s.services.secrets.is_some() && !s.keys.row(provider).read_failed
}

/// Save (and Enter in the field): keeps the typed key, trimmed, and lets go of the focus (the
/// phone's keyboard goes down; the caret stops blinking). The field clears when the Save lands;
/// if it failed, the key stays to be tried again.
fn save(s: &mut State, provider: Provider, tx: &mut Tx) {
    if !can_save(s, provider) {
        return;
    }
    // The worker's copy is wiped when the call is done with it.
    let key = Zeroizing::new(s.keys.row(provider).draft.text.to_string());
    tx.blur();
    ask(s, provider, Call::Save, move |store| {
        api_key::save(store, provider, &key).map(|_| true)
    });
    tx.instant();
}

/// Forget: removes the key from the store. No confirm (decision 4, ook-reader's). The button goes
/// once the answer lands, so it lets go of the focus now: Rune would otherwise hand the focus on
/// to the key field, whose caret would blink (and on the phone, its keyboard rise).
fn forget(s: &mut State, provider: Provider, tx: &mut Tx) {
    if !available(s, provider) || s.keys.row(provider).call.is_busy() {
        return;
    }
    tx.blur();
    ask(s, provider, Call::Forget, move |store| {
        api_key::forget(store, provider).map(|()| false)
    });
    tx.instant();
}

/// Takes each row's landed store answer into its status. True when the view has to run again.
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    for provider in Provider::ALL {
        let row = s.keys.row_mut(provider);
        let Some(answer) = row.call.take() else { continue };
        let status = match answer.set {
            Ok(true) => KeyStatus::Set,
            Ok(false) => KeyStatus::NotSet,
            Err(error) => {
                // The store's message says how it failed, never what a key is (ADR-0007).
                log::warn!("the {} API key ({:?}): {error}", provider.label(), answer.call);
                row.read_failed |= answer.call == Call::Read;
                KeyStatus::Unavailable
            }
        };
        if answer.call == Call::Save && status == KeyStatus::Set {
            row.draft.clear();
        }
        row.status = Some(status);
        // Save and Forget were asked for: say how they went. The read as the section opens is the
        // row's own text.
        if answer.call != Call::Read {
            tx.announce(status.label(), LiveRegion::Polite);
        }
        changed = true;
    }
    changed
}

/// The section's body: each provider's group (OpenAI's, then Gemini's), then the prompt
/// template's (#248), each a group of glass (`group` wraps it, with its stem: `openai`, `gemini`,
/// `template`). `form` says how its rows fit.
pub(crate) fn section(s: &State, form: Form, group: impl Fn(El, &str) -> El) -> El {
    Provider::ALL
        .into_iter()
        .fold(col().key("ai-groups").w_full(), |groups, provider| {
            groups.child(group(provider_group(s, provider, form), provider.slug()))
        })
        .child(group(
            crate::prompt_template::group(s, crate::prompt_template::Which::Global, form.compact, form.reduced),
            "template",
        ))
}

/// How Settings › AI's forms fit (#318 §9): `inner`, a group's width inside its padding, decides
/// whether a key row's actions sit beside its field or stack below it; `compact` steps the pills
/// down (#318 §3); `reduced` is Reduce Transparency.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Form {
    pub(crate) inner: f32,
    pub(crate) compact: bool,
    pub(crate) reduced: bool,
}

/// The narrowest a key field gets beside its actions: under it, they stack below (#318 §9).
const FIELD_MIN: f32 = 160.0;
/// A key row's actions' widths, near enough (15 pt medium words between 15 pt pads; 14 pt between
/// 11 compact), for that choice: nothing is measured here.
const SAVE_WIDTH: [f32; 2] = [66.0, 54.0];
const FORGET_WIDTH: [f32; 2] = [82.0, 68.0];
/// The key field's height: its 16 pt type on a 1.4 line, 12 above and below, and its edge (the
/// study's `input`, 48.4).
const FIELD_HEIGHT: f32 = 48.0;

/// The key field's draft for `provider`, for its `on_edit`.
fn draft(provider: Provider) -> impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static {
    move |s| &mut s.keys.row_mut(provider).draft
}

/// A provider's group (#318 §9, the study's `.prefs-card`): its heading, the key row (12 above the
/// form), the key form, and OpenAI's note 10 below it. The form's actions stack below a field
/// that would be narrower than [`FIELD_MIN`] beside them.
fn provider_group(s: &State, provider: Provider, form: Form) -> El {
    use crate::library::{destructive_pill, primary_pill};
    use crate::prompt_template::{form_pill, group_heading, group_note};
    let (theme, kit) = (s.theme(), s.kit());
    let slug = provider.slug();
    let name = provider.label();
    let keys = s.keys.row(provider);
    let status = keys.status;
    let key_set = status == Some(KeyStatus::Set);
    let compact = form.compact;

    let status_row = row()
        .key(format!("{slug}-key-row"))
        .w_full()
        .gap(12.0)
        .items_center()
        .mb(12.0)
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
                .font(group_note())
                .color(quiet(theme))
                .wrap()
                .shrink(),
        );

    let field = TextInput::new(&keys.draft)
        .label(format!("{name} API key"))
        .description(status.map_or("", KeyStatus::label))
        .placeholder(if key_set { "Replace key" } else { "Paste your key" })
        .autofill(Autofill::Off)
        .width(None)
        // Our own box: [`theme::field`]'s paper, edge, corners and ring.
        .plain()
        .text_style(field_text())
        .height(FIELD_HEIGHT)
        .on_edit(draft(provider))
        .on_submit(move |s: &mut State, tx: &mut Tx| save(s, provider, tx))
        .build(kit);
    let field = crate::theme::field(field, theme)
        .key(format!("{slug}-key-field"))
        .grow(1.0)
        .min_w(0.0);
    let save_key = format!("{slug}-key-save");
    let save_button = primary_pill(
        form_pill(compact, theme),
        &save_key,
        "Save",
        compact,
        !can_save(s, provider),
        theme,
    )
    .on_press(move |s: &mut State, tx: &mut Tx| save(s, provider, tx))
    .build()
    .key(save_key.clone());
    let mut actions = vec![save_button];
    if key_set {
        let forget_key = format!("{slug}-key-forget");
        actions.push(
            destructive_pill(
                form_pill(compact, theme),
                &forget_key,
                "Forget",
                compact,
                keys.call.is_busy(),
                theme,
            )
            .on_press(move |s: &mut State, tx: &mut Tx| forget(s, provider, tx))
            .build()
            .key(forget_key.clone()),
        );
    }
    let i = usize::from(compact);
    let beside = SAVE_WIDTH[i] + if key_set { FORGET_WIDTH[i] + 8.0 } else { 0.0 } + 8.0;
    let stacked = form.inner - beside < FIELD_MIN;
    let form_el = if stacked {
        col()
            .key(format!("{slug}-key-form"))
            .w_full()
            .gap(8.0)
            .child(field.w_full())
            .child(
                row()
                    .key(format!("{slug}-key-actions"))
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .children(actions),
            )
    } else {
        row()
            .key(format!("{slug}-key-form"))
            .w_full()
            .gap(8.0)
            .items_center()
            .child(field)
            .children(actions)
    };

    let mut group = col()
        .key(format!("{slug}-group"))
        .w_full()
        .child(group_heading(name, format!("{slug}-heading"), theme))
        .child(status_row)
        .child(form_el);
    if provider == Provider::OpenAi {
        group = group.child(
            text(OPENAI_NOTE)
                .key(format!("{slug}-note"))
                .font(group_note())
                .color(quiet(theme))
                .wrap()
                .w_full()
                .mt(10.0),
        );
    }
    group
}
