//! The chat panel (slice 11's tracer, #266; GLOSSARY **Chat panel**): Ask AI in the chrome opens
//! it over the book, a composer sends the question, and the reply streams in as plain selectable
//! text. Markdown, Stop, Reset and the model picker come in later tickets (#267, #269).
//!
//! **The passage (#268).** Ask AI (the chrome's, or the selection menu's) takes the selection:
//! what Copy copies, trimmed, blank read as none. It renders it into the book's **prompt
//! template** (`ook_ai::prompt::render`, which caps it at 4,000 chars), clears the selection,
//! opens the panel and sends it. With no passage it opens an empty chat. Nothing of the passage is
//! logged.
//!
//! **The runtime.** A reply streams on tokio, which reqwest needs: one current-thread runtime on
//! its own thread (`ook-chat`), built when the first message is sent, never at launch
//! (`launch_starts_no_chat_runtime`), and kept for as long as the app. Each reply is one task. The
//! task reads the key (`Services::providers`, `ook_ai::provider_for` in the apps), so the UI thread
//! never holds one (ADR-0007). Closing the panel, or the book, aborts it.
//!
//! **The bridge.** The task pushes each piece into the chat's [`Inbox`], tagged with its
//! generation: a piece from a task aborted since is dropped (`late_deltas_after_stop_are_dropped`).
//! It calls the app's `Waker` only when the inbox goes from empty to not empty, and only while the
//! inbox is *waking*. `poll` drains it into the [`Conversation`] at most every 1/30 s on the frame
//! clock: a wake under 1/30 s after the last drain waits on a keyed wake ([`CHAT_DRAIN`]) at the
//! last drain + 1/30 s instead, and the inbox stops waking until then, so a fast reply is one frame
//! per drain and a slow one one frame per piece (`wakes_coalesced_to_30hz`). Once a reply settles
//! nothing is drawn (`no_frames_at_rest_after_stream`). `poll` returns `true` only when the text or
//! the status changed.
//!
//! **Nothing of a chat is logged:** no `log::` call here takes a message, a reply or a `ChatError`
//! (a 401's message echoes a masked key; ADR-0007, #259). The error line is `ChatError`'s
//! `Display`: one short line in the provider's words, never its body.
//!
//! **What no headless test reaches:** reqwest's `send()` and the live socket (`just smoke`), the
//! tokio runtime on a device, and the `Waker`'s hop to the main queue in `RuneView`. The user's look
//! in #266's PR (a real reply on the Mac) and the walk (#272) cover them.

use std::sync::{Arc, Mutex, MutexGuard};

use ook_ai::chat::{Conversation, Status};
use ook_ai::prompt::{self, Passage};
use ook_ai::{AnyProvider, ChatError, ChatProvider, Message, Progress, Reply, Role};
use ook_core::ai::{ChatModel, DEFAULT_PROMPT_TEMPLATE};
use ook_core::library::PromptTemplateScope;
use ook_core::secrets::{SecretError, SecretStore};
use rune::{Cx, El, Icon, TextEdit, TextStyle, Tx, WakeKey, Waker, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, TextArea, glyphs};

use crate::State;
use crate::theme::{ink, paper, quiet, toc_current};

/// Builds the provider a chat model streams from, with its provider's key from the store, or
/// `None` when no key is kept: `ook_ai::provider_for` in the apps, a scripted provider in tests
/// (`testing::with_replies`). It blocks on the store, so only the reply's task calls it.
pub type Providers =
    Arc<dyn Fn(&dyn SecretStore, &ChatModel) -> Result<Option<AnyProvider>, SecretError> + Send + Sync>;

/// The apps' [`Providers`]: `ook_ai::provider_for`.
pub fn providers() -> Providers {
    Arc::new(|store, model| ook_ai::provider_for(store, model))
}

/// The wake for the next drain of a streaming reply.
pub(crate) const CHAT_DRAIN: WakeKey = WakeKey::new(7);

/// The least time between two drains, on the frame clock: ≤ 30 frames a second while a reply
/// streams (#20's budget, #264).
const DRAIN_EVERY: f64 = 1.0 / 30.0;

/// How early a frame can be and still be the drain's: a wake lands on the frame clock, whose sums
/// round, so the one for the drain may read a hair under its deadline.
const EARLY: f64 = 1e-6;

/// The panel's width on a wide window: `42rem`, ook-reader's drawer's.
const PANEL_WIDTH: f32 = 672.0;
/// Below this window width the panel fills it (fog: #264).
const NARROW: f32 = 720.0;
/// The panel's inner padding.
const PAD: f32 = 16.0;
/// The composer's height in lines.
const COMPOSER_ROWS: usize = 3;

/// Ask AI's glyph (fog): a speech bubble with a spark in it.
static ASK_AI_ICON: Icon = Icon {
    name: "ook-ask-ai",
    view: 16.0,
    body: r#"<path d="M3 3.5H13C13.55 3.5 14 3.95 14 4.5V10.5C14 11.05 13.55 11.5 13 11.5H7L4 14V11.5H3C2.45 11.5 2 11.05 2 10.5V4.5C2 3.95 2.45 3.5 3 3.5Z" fill="none" stroke="currentColor" stroke-linejoin="round"/><path d="M8 5.5L8.6 7L10 7.5L8.6 8L8 9.5L7.4 8L6 7.5L7.4 7Z" fill="currentColor"/>"#,
};

/// What a reply's task hands the UI thread.
enum Piece {
    Thinking,
    Text(String),
    /// The provider's answer: the whole reply, or why it didn't come.
    Settled(Result<Reply, ChatError>),
    /// The reply never started: no key, no store (`Conversation::fail`).
    Failed(String),
}

/// Where a reply's task leaves its pieces for `poll`.
struct Inbox {
    /// The reply the pieces are for: bumped when a task is aborted, so its late pieces are dropped.
    generation: u64,
    pieces: Vec<Piece>,
    /// Whether a piece landing in the empty inbox wakes the app. Off while a drain's wake is set:
    /// that wake drains it.
    waking: bool,
}

impl Inbox {
    fn new() -> Inbox {
        Inbox {
            generation: 0,
            pieces: Vec::new(),
            waking: true,
        }
    }
}

/// The inbox and the app's waker, shared with each reply's task.
#[derive(Clone)]
struct Mailbox {
    inbox: Arc<Mutex<Inbox>>,
    wake: Waker,
}

impl Mailbox {
    fn lock(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `piece` for reply `generation`: dropped if that reply was aborted since. Wakes the app when
    /// it's the first piece in the inbox and the inbox is waking.
    fn push(&self, generation: u64, piece: Piece) {
        let wake = {
            let mut inbox = self.lock();
            if inbox.generation != generation {
                return;
            }
            let first = inbox.pieces.is_empty();
            inbox.pieces.push(piece);
            first && inbox.waking
        };
        if wake {
            (self.wake)();
        }
    }
}

/// The chat's tokio runtime: its handle, and the way to end its thread when the app goes.
struct ChatRuntime {
    handle: tokio::runtime::Handle,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl ChatRuntime {
    /// One current-thread runtime on a thread of its own, running until the app drops it.
    fn start() -> std::io::Result<ChatRuntime> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let handle = runtime.handle().clone();
        let (shutdown, ended) = tokio::sync::oneshot::channel::<()>();
        std::thread::Builder::new().name("ook-chat".to_owned()).spawn(move || {
            // Runs the replies' tasks, parked between them, on this one thread; the sender
            // dropped (the app dropped the chat) ends it.
            runtime.block_on(async move {
                let _ = ended.await;
            });
        })?;
        Ok(ChatRuntime {
            handle,
            shutdown: Some(shutdown),
        })
    }
}

impl Drop for ChatRuntime {
    fn drop(&mut self) {
        drop(self.shutdown.take());
    }
}

/// The chat panel's state, in `State`.
pub(crate) struct Chat {
    open: bool,
    conversation: Conversation,
    draft: TextEdit,
    mailbox: Option<Mailbox>,
    /// The reply streaming now: its task.
    task: Option<tokio::task::JoinHandle<()>>,
    /// Built at the first send.
    runtime: Option<ChatRuntime>,
    /// The frame clock of the last drain.
    last_drain: f64,
    /// The drain's wake ([`CHAT_DRAIN`]), while it's set.
    due: Option<f64>,
    /// Counts the reply tasks alive, for `testing`'s waits.
    #[cfg(feature = "testing")]
    pub(crate) live: crate::testing::Live,
}

impl Default for Chat {
    fn default() -> Chat {
        Chat {
            open: false,
            conversation: Conversation::default(),
            draft: TextEdit::default(),
            mailbox: None,
            task: None,
            runtime: None,
            last_drain: f64::NEG_INFINITY,
            due: None,
            #[cfg(feature = "testing")]
            live: crate::testing::Live::default(),
        }
    }
}

impl Chat {
    /// Takes the app's waker (`setup`): a reply's first piece wakes the app with it.
    pub(crate) fn set_waker(&mut self, wake: Waker) {
        #[cfg(feature = "testing")]
        let wake = self.live.probe.wrap(wake);
        self.mailbox = Some(Mailbox {
            inbox: Arc::new(Mutex::new(Inbox::new())),
            wake,
        });
    }

    /// Whether the panel is open.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the chat's runtime has been built.
    #[cfg(feature = "testing")]
    pub(crate) fn runtime_started(&self) -> bool {
        self.runtime.is_some()
    }

    /// The composer's text, for tests.
    #[cfg(feature = "testing")]
    pub(crate) fn draft(&self) -> &str {
        &self.draft.text
    }

    /// The conversation, for tests.
    #[cfg(feature = "testing")]
    pub(crate) fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    /// Aborts the reply streaming now, if any: its task, and any piece it sent or sends.
    fn abort(&mut self, tx: &mut Tx) {
        // The generation first: the aborted task's guard ([`Unsettled`]) pushes as it's dropped on
        // the runtime's thread, maybe before `abort` returns, and that piece must be stale.
        if let Some(mailbox) = &self.mailbox {
            let mut inbox = mailbox.lock();
            inbox.generation += 1;
            inbox.pieces.clear();
            inbox.waking = true;
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if self.due.take().is_some() {
            tx.cancel_wake(CHAT_DRAIN);
        }
    }
}

/// Ask AI (the chrome's button): asks about the page's selection, if any ([`ask_about`]).
pub(crate) fn ask_ai(s: &mut State, tx: &mut Tx) {
    let selected = tx.text_selection().map(|selection| selection.text().to_owned());
    ask_about(s, selected.as_deref(), tx);
}

/// Ask AI with `selected` (the selection as Copy copies it; the chrome's button or the selection
/// menu's item). The ToC or the reading settings panel closes first (one surface at a time; the
/// panel saves its template edit first, so the passage gets it). A passage (`selected`, unless
/// blank) clears the selection, opens the chat panel and is sent in the book's template; with none,
/// the panel opens empty. On the Mac the composer takes the focus; on the iPhone it doesn't, so the
/// keyboard doesn't rise over the book (ook-reader's, #264).
///
/// **With the panel open** (decision 3 on #264): the passage is the chat's next message, or, while
/// a reply streams, the composer's draft. No input reaches Ask AI then: the panel is a modal, and
/// Rune hides the chrome from VoiceOver too (`the_book_under_the_chat_is_out_of_reach`). It's
/// here in case a later Rune or a non-modal panel lets it through.
pub(crate) fn ask_about(s: &mut State, selected: Option<&str>, tx: &mut Tx) {
    s.toc_open = false;
    crate::panel::close(s, tx);
    let message = selected.and_then(|selected| passage_message(s, selected));
    if message.is_some() {
        // Rune drops the page's selection itself as the panel's modal mounts, so no test sees this
        // line today; a non-modal panel (the cut list) would need it.
        tx.clear_text_selection();
    }
    if !s.chat.open {
        s.chat.open = true;
        if !cfg!(target_os = "ios") {
            tx.focus(COMPOSER, false);
        }
    }
    if let Some(message) = message {
        let busy = matches!(s.chat.conversation.status(), Status::Thinking | Status::Replying(_));
        if busy {
            // Undoable, so what the reader had typed comes back with ⌘Z.
            s.chat.draft.replace_text_recorded(message);
        } else {
            send_text(s, &message, tx);
        }
    }
    tx.instant();
}

/// What Ask AI sends for `selected` in the open book: its **prompt template** rendered around the
/// passage. `None` with no book open, or a blank selection.
fn passage_message(s: &State, selected: &str) -> Option<String> {
    let book = s.book.as_ref()?;
    let library = crate::library::store(s);
    let reading = crate::library::reading_id(s);
    let template = template(library, reading);
    let row = reading.and_then(|id| s.shelf.books().iter().find(|b| b.id == id));
    let (title, author) = match row {
        Some(row) => (row.title.as_str(), row.author.as_deref()),
        None => book.byline(),
    };
    ask_message(&template, title, author, book.toc_chapter(), selected)
}

/// The template a passage goes in: the library book's own (or what it follows: the global one,
/// else the default); for a loose book, the global one when there's a library, else the default.
fn template(library: Option<&ook_core::Library>, reading: Option<i64>) -> String {
    let Some(library) = library else {
        return DEFAULT_PROMPT_TEMPLATE.to_owned();
    };
    let scope = reading.map_or(PromptTemplateScope::Global, PromptTemplateScope::Book);
    match library.prompt_template(scope) {
        Ok(view) => view.text,
        Err(e) => {
            // The database's error, never the template or the passage.
            log::warn!("couldn't read the prompt template: {e}; using the default");
            DEFAULT_PROMPT_TEMPLATE.to_owned()
        }
    }
}

/// The message a passage becomes: `template` rendered around `selected`, trimmed. `None` for a
/// blank selection, which asks nothing. Ported from ook-reader's `ui/reader.rs` at `549b83d`.
fn ask_message(
    template: &str,
    title: &str,
    author: Option<&str>,
    chapter: Option<&str>,
    selected: &str,
) -> Option<String> {
    let text = selected.trim();
    (!text.is_empty()).then(|| {
        prompt::render(
            template,
            &Passage {
                title,
                author,
                chapter,
                text,
            },
        )
    })
}

/// The composer's key.
const COMPOSER: &str = "chat-composer";

/// Closes the panel and ends the chat: its reply's task is aborted and the conversation goes
/// (nothing of a chat is kept). The Close button, the scrim, Escape and closing the book.
pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    let chat = &mut s.chat;
    chat.abort(tx);
    if !chat.open && chat.conversation.messages().is_empty() {
        return;
    }
    chat.open = false;
    chat.conversation = Conversation::default();
    chat.draft.clear();
    tx.instant();
}

/// Enter in the composer: the draft becomes the chat's next message, and its reply starts
/// streaming. A blank draft, or one sent while a reply streams, does nothing.
fn send(s: &mut State, tx: &mut Tx) {
    let draft = s.chat.draft.text.clone();
    if send_text(s, &draft, tx) {
        s.chat.draft.clear();
    }
}

/// `text` becomes the chat's next message, and its reply starts streaming. False (and nothing
/// sent) when it's blank or a reply streams.
fn send_text(s: &mut State, text: &str, tx: &mut Tx) -> bool {
    if !s.chat.conversation.ask(text) {
        return false;
    }
    let history = s.chat.conversation.messages().to_vec();
    let model = chat_model(s);
    let store = s.services.secrets.clone();
    let providers = s.services.providers.clone();
    let chat = &mut s.chat;
    let Some(mailbox) = chat.mailbox.clone() else {
        // Only before `setup`: a scene that never ran it.
        chat.conversation.fail("The chat isn't ready.");
        tx.instant();
        return true;
    };
    if chat.runtime.is_none() {
        match ChatRuntime::start() {
            Ok(runtime) => chat.runtime = Some(runtime),
            Err(e) => {
                // The OS's reason, never anything of the chat.
                log::error!("the chat's runtime didn't start: {e}");
                chat.conversation.fail("The chat couldn't start.");
                tx.instant();
                return true;
            }
        }
    }
    let generation = mailbox.lock().generation;
    #[cfg(feature = "testing")]
    let alive = chat.live.start();
    let handle = &chat.runtime.as_ref().expect("the runtime started").handle;
    chat.task = Some(handle.spawn(async move {
        #[cfg(feature = "testing")]
        let _alive = alive;
        let mut unsettled = Unsettled {
            mailbox: Some(mailbox.clone()),
            generation,
        };
        let outcome = reply(store, providers, &model, &history, |piece| {
            mailbox.push(generation, piece)
        })
        .await;
        mailbox.push(generation, outcome);
        unsettled.mailbox = None;
    }));
    tx.instant();
    true
}

/// A reply's task that ends without settling it (a panic in the provider or the store, #277's
/// review) settles it as stopped when this drops, so the chat never stays on "Thinking…" and takes
/// the next question. An aborted task's piece carries the old generation, and is dropped.
struct Unsettled {
    /// `None` once the reply settled.
    mailbox: Option<Mailbox>,
    generation: u64,
}

impl Drop for Unsettled {
    fn drop(&mut self) {
        if let Some(mailbox) = self.mailbox.take() {
            mailbox.push(self.generation, Piece::Failed("The reply stopped.".to_owned()));
        }
    }
}

/// The chat model the reply goes to: the library's (`Library::chat_model`), or the default with no
/// library open.
fn chat_model(s: &State) -> ChatModel {
    let Some(library) = crate::library::store(s) else {
        return ChatModel::default();
    };
    library.chat_model().unwrap_or_else(|e| {
        log::warn!("couldn't read the chat model: {e}; using the default");
        ChatModel::default()
    })
}

/// A reply, on the chat's runtime: the key read and the provider built (`providers`), then its
/// stream, each piece to `push`. What it ends with is the returned piece.
async fn reply(
    store: Option<crate::Secrets>,
    providers: Providers,
    model: &ChatModel,
    history: &[Message],
    push: impl Fn(Piece),
) -> Piece {
    let Some(store) = store else {
        return Piece::Failed(crate::ai_settings::KeyStatus::Unavailable.label().to_owned());
    };
    // Blocks the runtime's thread while the keychain answers (it may show a prompt): an abort
    // meanwhile lands only once this returns, at the stream's first wait.
    let provider = match providers(store.as_ref(), model) {
        Ok(Some(provider)) => provider,
        Ok(None) => return Piece::Failed(missing_key(model)),
        Err(e) => {
            // The store's message says how it failed, never what a key is (ADR-0007).
            log::warn!("the {} API key: {e}", model.provider.label());
            return Piece::Failed(crate::ai_settings::KeyStatus::Unavailable.label().to_owned());
        }
    };
    let outcome = provider
        .stream(history, |progress| {
            push(match progress {
                Progress::Thinking => Piece::Thinking,
                Progress::Text(delta) => Piece::Text(delta.to_owned()),
            })
        })
        .await;
    Piece::Settled(outcome)
}

/// What the reply says with no key for the model's provider (ook-reader's note; #269 makes it the
/// panel's).
fn missing_key(model: &ChatModel) -> String {
    format!("Add your {} key in settings to chat.", model.provider.label())
}

/// Takes the inbox's pieces into the conversation, at most every [`DRAIN_EVERY`]. True when the
/// text or the status changed.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let chat = &mut s.chat;
    let Some(mailbox) = &chat.mailbox else { return false };
    let pieces = {
        let mut inbox = mailbox.lock();
        if inbox.pieces.is_empty() {
            // The drain's wake, with nothing come since: the reply slowed down, so its next piece
            // wakes the app again.
            if chat.due.is_some_and(|due| clock + EARLY >= due) {
                chat.due = None;
                inbox.waking = true;
            }
            return false;
        }
        let next = chat.last_drain + DRAIN_EVERY;
        if clock + EARLY < next {
            // Too soon after the last drain: its wake drains it, and nothing wakes the app before.
            inbox.waking = false;
            if chat.due.is_none() {
                chat.due = Some(next);
                tx.wake_at_key(CHAT_DRAIN, next);
            }
            return false;
        }
        // A drain on its own wake (or a frame past it) means the reply is coming fast: the next
        // drain is a wake 1/30 s on, and the pieces till then wait for it. One that a piece woke
        // means it's slow: the next piece wakes the app again.
        let fast = chat.due.is_some();
        inbox.waking = !fast;
        chat.due = fast.then_some(clock + DRAIN_EVERY);
        std::mem::take(&mut inbox.pieces)
    };
    chat.last_drain = clock;
    if let Some(due) = chat.due {
        tx.wake_at_key(CHAT_DRAIN, due);
    }
    let before = (chat.conversation.messages().len(), chat.conversation.status().clone());
    for piece in pieces {
        match piece {
            Piece::Thinking => chat.conversation.think(),
            Piece::Text(delta) => chat.conversation.append(&delta),
            Piece::Settled(outcome) => {
                chat.conversation.settle(outcome);
                chat.task = None;
            }
            Piece::Failed(reason) => {
                chat.conversation.fail(reason);
                chat.task = None;
            }
        }
    }
    if chat.task.is_none() {
        // Settled: nothing more is coming.
        if chat.due.take().is_some() {
            tx.cancel_wake(CHAT_DRAIN);
        }
        mailbox.lock().waking = true;
    }
    (chat.conversation.messages().len(), chat.conversation.status()) != (before.0, &before.1)
}

/// The chrome's Ask AI button. A press on it leaves the page's selection as it is, so Ask AI can
/// read it: without `keeps_text_selection`, Rune clears it on the press, before `on_press`, as a
/// click on plain content does.
pub(crate) fn ask_ai_button(s: &State) -> El {
    IconButton::new(&ASK_AI_ICON)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::ExtraLarge)
        .label("Ask AI")
        .on_press(ask_ai)
        .build(s.kit())
        .keeps_text_selection()
        .key("chrome-ask-ai")
}

/// The panel, over the whole view, into `layer` while it's open: a scrim over the book (a press on
/// it closes the panel, and reaches nothing under it), and the panel at the trailing edge,
/// [`PANEL_WIDTH`] wide or the window's whole width when it's narrow, inside the safe area and
/// above the software keyboard. It's a modal: it holds the focus and the keys, and Escape closes it.
pub(crate) fn panel(s: &State, cx: &mut Cx<State>, layer: &mut Vec<El>) {
    if !s.chat.open {
        return;
    }
    let (theme, kit) = (s.theme(), s.kit());
    let [top, right, bottom, left] = cx.safe_area();
    let band = crate::top_band(cx);
    let (window_width, _) = cx.window_size();
    let narrow = window_width < NARROW;
    let width = if narrow { window_width } else { PANEL_WIDTH };
    let keyboard = cx.keyboard_inset();
    let chat = &s.chat;

    let header = row()
        .key("chat-header")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text("Chat")
                .key("chat-title")
                .role("heading")
                .level(2)
                .font(TextStyle::new(17.0, 600.0))
                .color(ink(theme))
                .grow(1.0),
        )
        .child(
            IconButton::new(&glyphs::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .label("Close chat")
                .on_press(close)
                .build(kit)
                .key("chat-close"),
        );

    let mut messages = col().key("chat-messages").w_full().gap(12.0);
    for (i, message) in chat.conversation.messages().iter().enumerate() {
        messages = messages.child(bubble(
            format!("chat-message-{i}"),
            message.role(),
            message.text(),
            theme,
        ));
    }
    match chat.conversation.status() {
        Status::Thinking => messages = messages.child(thinking(theme)),
        Status::Replying(reply) if reply.is_empty() => messages = messages.child(thinking(theme)),
        Status::Replying(reply) => {
            messages = messages.child(bubble("chat-reply".to_owned(), Role::Assistant, reply, theme));
        }
        Status::Idle | Status::Failed(_) => {}
    }
    if let Status::Failed(error) = chat.conversation.status() {
        messages = messages.child(
            text(error.clone())
                .key("chat-error")
                .font(TextStyle::new(14.0, 400.0))
                .color(quiet(theme))
                .selectable(true)
                .wrap()
                .w_full(),
        );
    }
    let list = col()
        .key("chat-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(messages);

    let composer = TextArea::new(&chat.draft)
        .label("Message")
        .placeholder("Ask about this book")
        .rows(COMPOSER_ROWS)
        .width(None)
        .on_edit(|s: &mut State| &mut s.chat.draft)
        .on_submit(send)
        // The iPhone's soft keyboard Return: Rune sends a multi-line field's as the text "\n",
        // never `Key::Enter` (rune-kit's Return-submits default reaches only hardware keys), so it
        // sends here. Shift+Enter is `Key::Enter` with Shift, and stays the field's. A Rune gap,
        // drafted on #277 and not posted yet: remove this at the Rune bump whose iOS text input sends
        // `Key::Enter` for a soft Return in a field that doesn't insert newlines.
        .on_key_preview(|s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
            let soft_return = matches!(&ev.key, rune::Key::Text(t) if t == "\n") && ev.mods == rune::Mods::default();
            if soft_return {
                send(s, tx);
            }
            soft_return
        })
        .build(kit)
        .key(COMPOSER);

    let panel = col()
        .key("chat-panel")
        .role("dialog")
        .label("Chat")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(width)
        .pt(top + band + 4.0)
        .pr(right + PAD)
        .pl(if narrow { left + PAD } else { PAD })
        .pb(bottom.max(keyboard) + PAD)
        .gap(12.0)
        .fill(paper(theme))
        // Its presses are its own: nothing passes to the scrim or the page.
        .on_background_press(|_: &mut State| {})
        .modal_tx(true, close)
        .child(header)
        .child(list)
        .child(composer);
    layer.push(
        el().key("chat-scrim")
            .w_full()
            .h_full()
            .absolute(0.0, 0.0)
            .fill(scrim(theme))
            .on_background_press(|_: &mut State| {})
            .child(panel),
    );
}

/// The scrim's colour: the theme's ink at a low alpha over the book (fog).
fn scrim(theme: ook_core::Theme) -> rune::Color {
    rune::Color { a: 0.25, ..ink(theme) }
}

/// "Thinking…", until the reply's first words.
fn thinking(theme: ook_core::Theme) -> El {
    text("Thinking…")
        .key("chat-thinking")
        .font(TextStyle::new(15.0, 400.0))
        .color(quiet(theme))
}

/// One message, as plain selectable text (Markdown is #267's): the reader's on a quiet fill, the
/// model's on the paper.
fn bubble(key: String, role: Role, body: &str, theme: ook_core::Theme) -> El {
    let message = text(body.to_owned())
        .font(TextStyle::new(15.0, 400.0))
        .color(ink(theme))
        .selectable(true)
        .wrap()
        .w_full();
    let bubble = col().key(key).w_full().radius(10.0).py(8.0).child(message);
    match role {
        Role::User => bubble.px(12.0).fill(toc_current(theme)),
        Role::Assistant => bubble,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ported from ook-reader's `ui/reader.rs` (`a_blank_ask_messages_nothing`): a blank selection
    /// asks nothing, and a real one is trimmed before it's quoted. Its two siblings are elsewhere:
    /// `a_page_with_no_toc_chapter_leaves_the_chapter_placeholder_empty` is the headless
    /// `a_loose_book_asks_with_the_default_template`, through the page, and
    /// `the_chapter_label_prefers_the_toc_entry_over_the_ordinal` is `ook_core::reader`'s.
    #[test]
    fn a_blank_ask_messages_nothing() {
        assert_eq!(
            ask_message(DEFAULT_PROMPT_TEMPLATE, "Dune", None, Some("Book I"), " \n\t"),
            None
        );
        let message = ask_message(
            "{title} {author} {chapter}: {selection}",
            "Dune",
            Some("Frank Herbert"),
            Some("Book I"),
            "  spice\n",
        )
        .expect("a real selection makes an ask message");
        assert_eq!(message, "Dune Frank Herbert Book I: > spice\n");
    }
}
