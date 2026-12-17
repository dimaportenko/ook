//! The chat panel (slice 11, #266 and #267; GLOSSARY **Chat panel**): Ask AI in the chrome opens
//! it over the book, a composer sends the question, and the reply streams in as Markdown.
//!
//! **The panel (#267).** Top to bottom: a header (the title, the model picker and Close), the
//! messages, the error line, and the composer with **Reset** and **Send** (**Stop** while a reply
//! streams).
//!
//! **The model and the key (#269).** The picker lists `chat_models()` under each provider's name;
//! a pick is saved in the library (`Library::save_chat_model`; a loose book with no library keeps
//! it in memory) and the next message goes to it, the conversation kept. When the panel opens and
//! when the model changes, the store is asked off the UI thread whether that provider's key is set
//! ([`check_key`], a `Latest` beside Settings › AI's): until it answers the panel shows neither the
//! conversation nor a note; with no key, "Add your {provider} key in settings to chat." in place
//! of both; with the store unavailable, *Secret store unavailable*. The note is announced once.
//! Only whether it's set comes back: the key itself is still read by each reply's task. Ask AI's
//! passage waits for that answer ([`deliver`]): sent with a key, else left in the composer, so
//! nothing is sent, and no runtime starts, for a send that can't happen. The answer gives the
//! composer the focus only if the focus is still where the panel left it.
//!
//! The iPhone's "the composer never takes the focus" (`cfg!(target_os = "ios")`) follows the
//! host the tests build for, so no headless test reaches its iOS arm; the simulator and the walk
//! do.
//! - Every message is `rune_kit::Markdown` (the `markdown` feature only, so code is plain
//!   monospace: decision 5), selectable, in the theme's [`MarkdownStyle`]. The reply in progress
//!   is `streaming(true)` with no motion and no reveal (decision 4): its words appear as they're
//!   drained, and nothing is drawn between drains. An image draws as its alt text and is never
//!   fetched (no `images` callback).
//! - **Links** (#270): only what `ook_ai::links::safe_href` allows is a link (`http`, `https`,
//!   `mailto`; an e-mail autolink as `mailto:`), and it opens through it ([`open_link`]); any other
//!   draws as its text (`link_targets`). Rune's own Open Link / Copy Link menu stays: its Open Link
//!   runs the same handler. A reply still streaming, or kept cut off (Stop, an error after text),
//!   has no links at all: its last address may be half of one ([`bubble`]).
//! - **The reader's own type** (decision 13 on #264): messages and the composer are set in the
//!   reading settings' family, size and line spacing, the page's ([`reading_type`]); headings
//!   scale from that size, and code stays monospace at 0.9 × it. The chrome (the title, Close,
//!   Reset, Send/Stop) and the quiet lines stay in the UI face. The panel reads the settings as
//!   it opens: a change in the "Aa" panel (never open with it) shows the next time it opens.
//! - "Thinking…" is a static line, until the reply's first words.
//! - The list follows the end while a reply streams, unless the reader scrolled up (decision 9):
//!   Rune's `ScrollSpec::stick_bottom`, which follows only while the list is at its end, so
//!   scrolling back down resumes it.
//! - Stop keeps what came (decision 6); Reset clears the chat and keeps the panel (decision 11).
//! - **Per platform** (decision 2): on a wide window the panel sits on the right, 42rem wide, over
//!   a scrim that dims the book; on a narrow one (the iPhone) it fills the width, and a finger's
//!   swipe right closes it ([`swipe`]). The composer sits above the software keyboard
//!   (`Cx::keyboard_inset`). On the Mac the composer takes the focus as the panel opens; closing
//!   gives it back to Ask AI.
//! - **The panel holds the keyboard** (ADR-0005's #267 addendum): it's a modal, so the turn keys
//!   are text in the composer and nothing outside it; Escape is an input method's while it
//!   composes, otherwise it closes the panel and ends the chat.
//! - **VoiceOver** (decision 10): the panel is a dialog labelled "Chat", each message a group
//!   labelled "You" or "Reply". The list is no live region: "Thinking…", a settled reply (its
//!   first [`ANNOUNCE_CAP`] characters, as text) and the error line are each announced once.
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
//! clock ([`DRAIN_EVERY`]): a wake under 1/30 s after the last drain waits on a keyed wake
//! ([`CHAT_DRAIN`]) at the last drain + 1/30 s instead, and the inbox stops waking until then, so a
//! fast reply is one frame per drain and a slow one one frame per piece, and Rune's iOS display
//! link rests between drains (`streaming_lets_the_ios_display_link_rest`). Once a reply settles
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

use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard};

use ook_ai::chat::{Conversation, Status};
use ook_ai::links::safe_href;
use ook_ai::prompt::{self, Passage};
use ook_ai::{AnyProvider, ChatError, ChatProvider, Message, Progress, Reply, Role};
use ook_core::ai::{ChatModel, DEFAULT_PROMPT_TEMPLATE, Provider, chat_models};
use ook_core::library::PromptTemplateScope;
use ook_core::secrets::{SecretError, SecretStore, api_key};
use ook_core::{Theme, Typography};
use rune::{
    Color, Cx, Drag, El, Family, Icon, Live, LiveRegion, Phase, Shadow, TextEdit, TextStyle, Tx, WakeKey, Waker, col,
    el, row, text,
};
use rune_kit::markdown::Rendered;
use rune_kit::{
    Kit, Markdown, MarkdownStyle, MissingImage, SelectOption, SelectState, TextArea, TextAreaMetrics, glyphs,
};
use rune_motion::VelocityTracker;

use crate::State;
use crate::ai_settings::{ChatKey, KeyStatus};
use crate::slide::{REST_PIXELS, SPRING};
use crate::theme::{Backdrop, FOCUS_RING, Layer, glass, ink, quiet, roles, selection};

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
/// streams (#20's budget, #264), on the iPhone too (#289).
///
/// On iOS that holds because Rune's host (`47afa67`, since rune#7951 at `dd9ea02`) keeps its
/// `CADisplayLink` running after a frame only while the next wake is at most `1.25 ×` the refresh
/// period from the frame's own clock (`platform/ios/machine.rs`, `keep_link_wake_threshold_secs`):
/// ~10.4 ms at 120 Hz, ~20.8 ms at 60 Hz. A drain's wake, 1/30 s off, is further than that at
/// either rate, so the link pauses until it behind a strict timer that draws on time (rune#6972).
/// Rune `c329937` measured its span (2/60 s) from the frame's *end*, so a 1/30 s wake never paused
/// the link (~115 frames a second, #289), and this was 1/20 s until rune#7932 was fixed.
/// `streaming_lets_the_ios_display_link_rest` pins it on a model of the host, at 120 and 60 Hz.
pub(crate) const DRAIN_EVERY: f64 = 1.0 / 30.0;

/// How early a frame can be and still be the drain's: a wake lands on the frame clock, whose sums
/// round, so the one for the drain may read a hair under its deadline.
const EARLY: f64 = 1e-6;

/// The panel's width on a wide window: `42rem`, ook-reader's drawer's (#318 §8: 672).
const PANEL_WIDTH: f32 = 672.0;
/// Below this window width the panel fills it (#318 §8; the study's `max-width: 719px`).
const NARROW: f32 = 720.0;
/// The floating panel's exposed leading corners (#318 §8).
const CORNER: f32 = 26.0;
/// Between the header, the messages and the composer's row (#318 §8).
const GROUP_GAP: f32 = 16.0;
/// Between two messages (#318 §8: 18).
const MESSAGE_GAP: f32 = 18.0;
/// The title: the study's dialog heading (#318 §3: 29), its line.
const TITLE_SIZE: f32 = 29.0;
const TITLE_LINE: f32 = 34.0;
/// The model picker's capsule: the longest model id (`gemini-3.5-flash-lite`) whole, at 15 pt.
const PICKER_WIDTH: f32 = 210.0;
/// The reader's message (#318 §8): its wash's corners and its padding, vertical then horizontal.
const YOU_RADIUS: f32 = 18.0;
const YOU_PAD: (f32, f32) = (13.0, 16.0);
/// A reply, directly on the paper: the study's `#messages p` padding (`8px 2px`).
const REPLY_PAD: (f32, f32) = (8.0, 2.0);
/// The composer (#318 §8): its corners, and its padding, vertical then horizontal.
const COMPOSER_RADIUS: f32 = 20.0;
const COMPOSER_PAD: (f32, f32) = (15.0, 17.0);
/// How far above the composer's row's bottom the messages end: its round ends' radius (the
/// pills', the larger), so a message scrolled under the row never peeks out below a corner.
const UNDER_ROUNDS: f32 = 22.0;
/// The composer's height in lines: it starts at the first, grows with the draft to the second,
/// then scrolls (ook-reader's 6-row textarea; #318 §8: "about six lines").
const COMPOSER_ROWS: (usize, usize) = (2, 6);
/// A short window (#318 §8: "reduce padding and visible lines in short windows"; the study's
/// `max-height: 480px`, of what the keyboard leaves): the composer's padding and lines.
const SHORT: f32 = 480.0;
const COMPOSER_PAD_SHORT: (f32, f32) = (10.0, 14.0);
const COMPOSER_ROWS_SHORT: (usize, usize) = (1, 3);
/// A disabled control's opacity (#318 §3: "mute toward 50 %").
const DISABLED: f32 = 0.5;
/// How much of a settled reply VoiceOver is given to read, in characters (fog: #264). The rest
/// is the reply's, read by moving into it.
pub(crate) const ANNOUNCE_CAP: usize = 300;
/// The quiet lines' type ("No messages yet.", "Thinking…", the error): the UI's, as the chrome's.
const NOTE_SIZE: f32 = 15.0;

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
    /// A press landed in the panel since the last `poll`: [`refocus_after_press`] looks at where
    /// it left the focus.
    pressed: bool,
    /// The panel's offset while a finger swipes it right (narrow windows, [`swipe`]): `[x, 0]`.
    swipe: Live<[f32; 2]>,
    /// The swipe's speed, for its release.
    swipe_speed: VelocityTracker<f32>,
    /// The reading settings the chat reads in (decision 13), as they were when the panel opened:
    /// a change in the "Aa" panel shows the next time it opens (the two are never open together).
    typography: Typography,
    /// The messages' and the composer's look, for the theme and typography it was made for: made
    /// once for each, not once per view run (a drain's frame runs the view).
    look: RefCell<Option<Look>>,
    /// The chat model the next message goes to (#269): read from the library as the panel opens,
    /// changed by the picker. `None` until the panel first opens. A loose book with no library
    /// keeps its pick here, for as long as the app runs.
    model: Option<ChatModel>,
    /// The store's last answer on whether a provider's key is set (the note's), asked as the
    /// panel opens and as the model changes ([`check_key`]). It counts only for the chat model's
    /// provider ([`key_status`]): `None` there, and the panel shows neither the conversation nor
    /// the note.
    key: Option<(Provider, KeyStatus)>,
    /// Ask AI's passage while the store hasn't said yet whether there's a key: sent, or put in
    /// the composer, when it does ([`deliver`]).
    pending: Option<String>,
    /// The picker's listbox, open or not.
    picker: SelectState,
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
            pressed: false,
            swipe: Live::new([0.0; 2]),
            swipe_speed: VelocityTracker::new(),
            typography: Typography::default(),
            look: RefCell::new(None),
            model: None,
            key: None,
            pending: None,
            picker: SelectState::new(),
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
        // A swipe that closed it left it where the finger let go.
        s.chat.swipe.snap([0.0; 2]);
        s.chat.typography = s.settings.typography;
        reading_faces(s.chat.typography, tx);
        s.chat.model = Some(saved_model(s));
        // Asked afresh each time it opens: a key saved or forgotten in Settings › AI since shows.
        // The composer takes the focus (on the Mac) once the answer shows it ([`take_key`]).
        s.chat.key = None;
        check_key(s);
    }
    if let Some(message) = message {
        deliver(s, message, tx);
    }
    tx.instant();
}

/// A passage's message, by where the chat model's key stands (#269's review):
/// - not known yet (the panel just opened): it waits, and [`take_key`] delivers it when the
///   store answers;
/// - set, and no reply streaming: it's sent;
/// - set while a reply streams (decision 3), or no key, or no store: it waits in the composer,
///   sent by hand once a model with a key is picked (ook-reader's `submit` returned early and left
///   it in the draft). Nothing reads the store or starts the runtime for a send that can't happen.
fn deliver(s: &mut State, message: String, tx: &mut Tx) {
    match key_status(&s.chat) {
        None => s.chat.pending = Some(message),
        Some(KeyStatus::Set) if !busy(&s.chat) => {
            send_text(s, &message, tx);
        }
        Some(_) => {
            // Undoable, so what the reader had typed comes back with ⌘Z.
            s.chat.draft.replace_text_recorded(message);
        }
    }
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
/// The composer's row's key: the composer, Reset and Send (Stop).
const COMPOSE: &str = "chat-compose";
/// The messages' list's key.
const LIST: &str = "chat-list";

/// Closes the panel and ends the chat ([`end`]), then gives the keyboard focus back to Ask AI,
/// which opened it: the Close button, the scrim, Escape and the swipe.
pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    let was_open = s.chat.open;
    end(s, tx);
    if was_open {
        tx.focus(ASK_AI, false);
    }
}

/// Ends the chat: its reply's task is aborted, the conversation goes (nothing of a chat is kept)
/// and the panel closes. [`close`], and closing or opening a book (whose chrome goes with it).
pub(crate) fn end(s: &mut State, tx: &mut Tx) {
    let chat = &mut s.chat;
    chat.abort(tx);
    chat.pending = None;
    if !chat.open && chat.conversation.messages().is_empty() {
        return;
    }
    chat.open = false;
    chat.conversation = Conversation::default();
    chat.draft.clear();
    chat.picker = SelectState::new();
    tx.instant();
}

/// **Stop:** the reply streaming now ends, and what came of it stays as the reply (decision 6).
fn stop(s: &mut State, tx: &mut Tx) {
    let chat = &mut s.chat;
    chat.abort(tx);
    chat.conversation.stop();
    tx.instant();
}

/// **Reset** (decision 11): the chat starts over, the panel stays open, and the draft stays.
/// Its button is off while the chat is empty or a reply streams.
fn reset(s: &mut State, tx: &mut Tx) {
    let chat = &mut s.chat;
    chat.abort(tx);
    chat.conversation = Conversation::default();
    tx.instant();
}

/// Whether a reply is on its way: "Thinking…", or its words streaming.
fn busy(chat: &Chat) -> bool {
    matches!(chat.conversation.status(), Status::Thinking | Status::Replying(_))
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
    // Once: the reply's words aren't announced as they stream, only once it settles ([`poll`]).
    tx.announce("Thinking…", LiveRegion::Polite);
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

/// The chat model the next message goes to: the panel's pick ([`Chat::model`]).
fn chat_model(s: &State) -> ChatModel {
    s.chat.model.clone().unwrap_or_default()
}

/// The chat model as the panel opens: the library's (`Library::chat_model`, which falls back to
/// Luna for a model the catalogue no longer offers, #244), or with no library the pick made since
/// launch, else the default.
fn saved_model(s: &State) -> ChatModel {
    let Some(library) = crate::library::store(s) else {
        return chat_model(s);
    };
    library.chat_model().unwrap_or_else(|e| {
        log::warn!("couldn't read the chat model: {e}; using the default");
        ChatModel::default()
    })
}

/// The picker's choice (`id` is a [`ChatModel::key`]): the chat model from now on, saved in the
/// library (one row, on the UI thread, as the template's save is; a loose book with no library
/// keeps it in memory). The conversation stays, so the next message goes to the new model with
/// the conversation so far (ook-reader's). The store is asked whether the new model's provider
/// has a key.
fn pick(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(model) = chat_models().into_iter().find(|m| m.key() == id) else {
        return;
    };
    if s.chat.model.as_ref() == Some(&model) {
        return;
    }
    if let Some(library) = crate::library::store(s)
        && let Err(e) = library.save_chat_model(&model)
    {
        // The database's error; the pick still holds for this run.
        log::warn!("couldn't save the chat model: {e}");
    }
    s.chat.model = Some(model);
    check_key(s);
    tx.instant();
}

/// Asks the store, off the UI thread, whether the chat model's provider has a key: the answer
/// lands in [`take_key`]. A newer ask supersedes an older one. With no store it's unavailable at
/// once. Only whether it's set comes back, never the key: the reply's task reads that itself.
fn check_key(s: &mut State) {
    let provider = chat_model(s).provider;
    let Some(store) = s.services.secrets.clone() else {
        s.chat.key = Some((provider, KeyStatus::Unavailable));
        return;
    };
    let hold = s.services.secrets_hold.clone();
    s.keys.chat.request(store, move |store| {
        if let Some(hold) = hold {
            hold.wait_open();
        }
        ChatKey {
            provider,
            set: api_key::is_set(store.as_ref(), provider),
        }
    });
}

/// Where the chat model's provider's key stands, as the store last said: `None` until it answers.
fn key_status(chat: &Chat) -> Option<KeyStatus> {
    let provider = chat.model.as_ref()?.provider;
    chat.key.filter(|(p, _)| *p == provider).map(|(_, status)| status)
}

/// Takes the store's answer on the key, if it landed. When it brings the composer up (a key is
/// set), the composer takes the keyboard focus on the Mac, as the panel opening or a pick asked
/// for it; on the iPhone it doesn't, so the keyboard doesn't rise over the reply (ook-reader's).
/// True when the panel has to show it.
fn take_key(s: &mut State, tx: &mut Tx) -> bool {
    let Some(answer) = s.keys.chat.take() else {
        return false;
    };
    let chat = &mut s.chat;
    let was = key_status(chat);
    let status = match answer.set {
        Ok(true) => KeyStatus::Set,
        Ok(false) => KeyStatus::NotSet,
        Err(e) => {
            // The store's message says how it failed, never what a key is (ADR-0007).
            log::warn!("the {} API key (the chat's check): {e}", answer.provider.label());
            KeyStatus::Unavailable
        }
    };
    chat.key = Some((answer.provider, status));
    let now = key_status(chat);
    if !chat.open || was == now {
        return false;
    }
    match now {
        // Only if the focus is still where the panel left it (nothing, or the picker after a
        // pick): a reader who moved it meanwhile (Tab to Close while a keychain prompt was up)
        // keeps it there.
        Some(KeyStatus::Set) if !cfg!(target_os = "ios") && tx.focused().is_none_or(|k| k == "chat-model-trigger") => {
            tx.focus(COMPOSER, false);
        }
        Some(KeyStatus::Set) | None => {}
        // Once, as the error line is (decision 10).
        Some(_) => {
            if let Some(words) = key_note(chat) {
                tx.announce(words, LiveRegion::Polite);
            }
        }
    }
    if now.is_some()
        && let Some(message) = s.chat.pending.take()
    {
        deliver(s, message, tx);
    }
    true
}

/// What the panel says in place of the conversation, if it does: the missing-key note, or the
/// store being unavailable. `None` with a key, or until the store answers.
fn key_note(chat: &Chat) -> Option<String> {
    match key_status(chat)? {
        KeyStatus::Set => None,
        KeyStatus::NotSet => Some(missing_key(chat.model.as_ref()?)),
        KeyStatus::Unavailable => Some(KeyStatus::Unavailable.label().to_owned()),
    }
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

/// What the panel says with no key for the chat model's provider (ook-reader's note), in place of
/// the conversation; and what a reply settles as if the key went between that check and the send.
fn missing_key(model: &ChatModel) -> String {
    format!("Add your {} key in settings to chat.", model.provider.label())
}

/// After a press in the panel that left nothing focused (a click in a reply: its text takes the
/// press for a selection, and the composer lets go), the keyboard focus goes to the messages'
/// list. Else Rune's rescue would hand it to the modal's first control, Close, as the view
/// commits, and Space or Enter would close the chat and lose it (#282's review). A focus asked
/// for in `poll` outranks that rescue (#231). A press on the composer or a control keeps its focus.
pub(crate) fn refocus_after_press(s: &mut State, tx: &mut Tx) {
    if !std::mem::take(&mut s.chat.pressed) || !s.chat.open || key_status(&s.chat) != Some(KeyStatus::Set) {
        // No list to take it: the note, or nothing yet, shows in its place.
        return;
    }
    if tx.focused().is_none_or(|k| k == "chat-close") {
        tx.focus(LIST, false);
    }
}

/// Takes the store's answer on the key ([`take_key`]), and the inbox's pieces into the
/// conversation, at most every [`DRAIN_EVERY`]. True when the note, the text or the status changed.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let key_changed = take_key(s, tx);
    drain(s, clock, tx) || key_changed
}

/// [`poll`]'s drain of the inbox.
fn drain(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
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
    announce_settled(&chat.conversation, &before.1, tx);
    (chat.conversation.messages().len(), chat.conversation.status()) != (before.0, &before.1)
}

/// What VoiceOver hears as a reply ends (decision 10): a reply that settled, once, as text, its
/// first [`ANNOUNCE_CAP`] characters; or the error line as it appears. `was` is the status before
/// this drain. The pieces as they stream are never announced: the list is no live region.
fn announce_settled(conversation: &Conversation, was: &Status, tx: &mut Tx) {
    if !matches!(was, Status::Thinking | Status::Replying(_)) {
        return;
    }
    match conversation.status() {
        Status::Idle => {
            if let Some(reply) = conversation.messages().last().filter(|m| m.role() == Role::Assistant) {
                tx.announce(announcement(reply.text()), LiveRegion::Polite);
            }
        }
        Status::Failed(error) => tx.announce(error.clone(), LiveRegion::Polite),
        Status::Thinking | Status::Replying(_) => {}
    }
}

/// A reply as VoiceOver is given it: its Markdown as the text it draws (no `#`, `**` or fences),
/// one block a line, cut at [`ANNOUNCE_CAP`] characters with "…".
pub(crate) fn announcement(markdown: &str) -> String {
    let rendered = Rendered::new(markdown);
    let mut text = String::new();
    for block in rendered.texts() {
        let block = block.trim();
        if block.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(block);
    }
    match text.char_indices().nth(ANNOUNCE_CAP) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}

/// Ask AI's key: closing the panel gives it the keyboard focus back.
const ASK_AI: &str = "chrome-ask-ai";

/// The chrome's Ask AI button (#339): an icon button like Aa and the ToC's (rune-kit's ghost icon
/// button, 44 pt, the ink and the hover, press and focus ring they have), with no accent and no
/// words, still named "Ask AI". A press on it leaves the page's selection as it is, so Ask AI can
/// read it: without `keeps_text_selection`, Rune clears it on the press, before `on_press`, as a
/// click on plain content does.
pub(crate) fn ask_ai_button(s: &State) -> El {
    crate::chrome_button(s, &ASK_AI_ICON, "Ask AI")
        .on_press(ask_ai)
        .build(s.kit())
        .radius(crate::CHROME_BUTTON / 2.0)
        .keeps_text_selection()
        .key(ASK_AI)
}

/// The panel, over the whole view, into `layer` while it's open: a scrim over the book (a press on
/// it closes the panel, and reaches nothing under it), and the panel at the trailing edge,
/// [`PANEL_WIDTH`] wide or the window's whole width when it's narrow, inside the safe area and
/// above the software keyboard. It's a modal: it holds the focus and the keys, and Escape closes it.
///
/// **Its look (#318 §8, #325).** Opaque paper, its exposed leading corners rounded [`CORNER`]
/// (square when it fills the width), with a rim and a long soft drop over the scrim. Top to
/// bottom, [`GROUP_GAP`] apart inside [`pads`]: the header (the title, the model picker, Close),
/// then the messages, which run on under the composer's row: it floats over their end, so a reply
/// scrolled up passes under its glass. That glass is the only blur in the panel ([`controls`]).
pub(crate) fn panel(s: &State, cx: &mut Cx<State>, layer: &mut Vec<El>) {
    if !s.chat.open {
        return;
    }
    let theme = s.theme();
    let r = roles(theme);
    let [top, right, bottom, left] = cx.safe_area();
    let band = crate::top_band(cx);
    let (window_width, window_height) = cx.window_size();
    let narrow = window_width < NARROW;
    let width = if narrow { window_width } else { PANEL_WIDTH };
    let keyboard = cx.keyboard_inset();
    let reduced = cx.system_reduced_transparency();
    // What the window shows of the panel's height, the keyboard's off it.
    let short = window_height - keyboard <= SHORT;
    let chat = &s.chat;
    let busy = busy(chat);
    let backdrop = controls(busy);
    let pad = pads(narrow);

    // The picker's listbox, over the panel: pushed after it.
    let mut popups = Vec::new();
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
                // The study's dialog heading (#318 §3: 29), in the UI face.
                .font(TextStyle::new(TITLE_SIZE, 600.0).lh(TITLE_LINE))
                .color(r.ink)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(model_picker(s, reduced, &mut popups))
        .child(
            // Over the paper, above the messages: the flat composite (decision 5).
            rune_kit::headless::Button::new(crate::library::round_tool(theme, reduced, &glyphs::CLOSE))
                .label("Close chat")
                .on_press(close)
                .build()
                .key("chat-close"),
        );

    let Look {
        markdown: style,
        composer: composer_kit,
        ..
    } = look(chat, theme, s.kit());
    // Room under the last message for the composer's row, which floats over the list's end, and
    // the gap between them: at the end, nothing is under the composer. Re-read only when the row's
    // height changes (a line more or less), never in a streaming frame.
    let compose_height = cx.layout_with(COMPOSE, |rect| rect[3].round() as i32).unwrap_or(0);
    let mut messages = col()
        .key("chat-messages")
        .w_full()
        .gap(MESSAGE_GAP)
        .pb((compose_height as f32 + GROUP_GAP - UNDER_ROUNDS).max(0.0));
    let status = chat.conversation.status();
    if chat.conversation.messages().is_empty() && matches!(status, Status::Idle) {
        messages = messages.child(note("chat-empty", "No messages yet.", theme));
    }
    for (i, message) in chat.conversation.messages().iter().enumerate() {
        messages = messages.child(bubble(
            format!("chat-message-{i}"),
            message.role(),
            message.text(),
            Drawn::Settled {
                cut: chat.conversation.is_partial(i),
            },
            &style,
            theme,
        ));
    }
    match status {
        Status::Thinking => messages = messages.child(note("chat-thinking", "Thinking…", theme)),
        Status::Replying(reply) if reply.is_empty() => {
            messages = messages.child(note("chat-thinking", "Thinking…", theme));
        }
        Status::Replying(reply) => {
            messages = messages.child(bubble(
                "chat-reply".to_owned(),
                Role::Assistant,
                reply,
                Drawn::Streaming,
                &style,
                theme,
            ));
        }
        Status::Idle | Status::Failed(_) => {}
    }
    if let Status::Failed(error) = status {
        // Under the partial reply, if one came (decision 6).
        messages = messages.child(
            text(error.clone())
                .key("chat-error")
                .font(TextStyle::new(14.0, 400.0))
                .color(r.quiet)
                .selectable(true)
                .wrap()
                .w_full(),
        );
    }
    // Follows the end while it's at the end (decision 9): a reply streaming in keeps its last
    // line in view, a reader who scrolled up stays where they are, and scrolling back down to the
    // end follows again. A wheel or a drag over it scrolls it, never the page (the panel's a modal).
    let list = col()
        .key(LIST)
        // A focus target of its own, never by a press (a press is a selection's): a press in the
        // panel off its controls, a reply's text included, puts the keyboard here, so the
        // modal's fallback focus (Close, its first control) never takes Space or Enter after a
        // click in a reply (#282's review). Here they scroll the list or do nothing.
        .focusable(true)
        .keyboard_focus_only()
        // The whole body, under the composer's row too, but for the row's round bottom ends:
        // nothing shows below its controls.
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(UNDER_ROUNDS))
        .scroll(rune::ScrollSpec::stick_bottom())
        .child(messages);

    let (composer_pad, rows) = if short {
        (COMPOSER_PAD_SHORT, COMPOSER_ROWS_SHORT)
    } else {
        (COMPOSER_PAD, COMPOSER_ROWS)
    };
    let composer = TextArea::new(&chat.draft)
        .label("Message")
        .placeholder("Ask about this book")
        .auto_grow(rows.0, rows.1)
        .width(None)
        // Our own field: the glass is its fill and edge, and its ring the accent's.
        .plain()
        .on_edit(|s: &mut State| &mut s.chat.draft)
        // Return sends; Shift+Return is a newline; the Return that ends an input method's
        // composition only ends it (Rune's composer rule: `enter_shift_enter_and_ime`).
        .on_submit(send)
        .build(&composer_kit)
        .key(COMPOSER)
        .py(composer_pad.0)
        .px(composer_pad.1)
        .radius(COMPOSER_RADIUS)
        // The study's `textarea:focus` outline, as every ring (#318 §3): on a click too, as a
        // field's is.
        .focus_within_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus);
    let composer = glass(composer, theme, Layer::Control, backdrop, reduced)
        .grow(1.0)
        .min_w(0.0);
    let send_or_stop = if busy {
        neutral_pill("chat-stop", "Stop", narrow, false, theme, backdrop, reduced).on_press(stop)
    } else {
        // The primary action: ink with paper lettering (#318 §3). Off, it's muted halfway to the
        // paper, still opaque: it floats over the messages, which mustn't show through it.
        let blank = chat.draft.text.trim().is_empty();
        let fill = if blank { muted(r.ink, r.paper) } else { r.ink };
        let look = crate::library::pill(narrow, r.focus)
            .fill(fill)
            .hover(Color { a: 0.14, ..r.paper })
            .press(Color { a: 0.24, ..r.paper })
            .child(pill_label("chat-send-label", "Send", narrow, r.paper));
        rune_kit::headless::Button::new(look)
            .label("Send")
            .disabled(blank)
            .on_press(send)
    };
    let reset_button = neutral_pill(
        "chat-reset",
        "Reset",
        narrow,
        busy || chat.conversation.messages().is_empty(),
        theme,
        backdrop,
        reduced,
    )
    .on_press(reset);
    let compose = row()
        .key(COMPOSE)
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .gap(8.0)
        .items_end()
        .child(composer)
        .child(
            col()
                .gap(8.0)
                .child(reset_button.build().key("chat-reset"))
                .child(send_or_stop.build().key(if busy { "chat-stop" } else { "chat-send" })),
        );
    let compose = if narrow {
        // Not the panel's swipe: a sideways finger here (moving the caret, or a sloppy swipe)
        // never closes the chat and drops the draft (#282's review; ook-reader's drawer stopped
        // its swipe on the composer). The innermost element claiming the axis takes the drag, and
        // this one does nothing with it.
        compose
            .on_drag(|_: &mut State, _: &mut Drag, _: &mut Tx| {})
            .claims_drag_axis(true)
    } else {
        compose
    };
    // The messages, and the composer's row over their end.
    let body = el()
        .key("chat-body")
        .role("none")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(list)
        .child(compose);

    let panel = col()
        .key("chat-panel")
        .role("dialog")
        .label("Chat")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(width)
        .pt(top + band + pad.top)
        .pr(right + pad.side)
        .pl(if narrow { left + pad.side } else { pad.side })
        .pb(bottom.max(keyboard) + pad.bottom)
        .gap(GROUP_GAP)
        .fill(r.paper)
        // Its presses are its own: nothing passes to the scrim or the page (the modal holds
        // them). One that leaves nothing focused (on a reply, the heading, the gaps) takes the
        // keyboard focus to the list ([`refocus_after_press`]).
        .on_any_press(
            |s: &mut State, _: rune::PointerButton, _: rune::PointerEvent, _: &mut Tx| {
                s.chat.pressed = true;
            },
        )
        .modal_tx(true, close)
        .child(header);
    let panel = if narrow {
        panel
    } else {
        // Floating: its leading corners round, a rim (the study's `dialog` edge) and a modal's
        // long drop over the scrim.
        panel
            .corners([CORNER, 0.0, 0.0, CORNER])
            .border(1.0, r.glass.clear.rim)
            .box_shadow(Shadow {
                y: 18.0,
                blur: 90.0,
                color: Color {
                    a: 0x22 as f32 / 255.0,
                    ..Color::BLACK
                },
                ..Shadow::default()
            })
    };
    // The conversation only once the store has said the model's provider has a key; the note in
    // its place without one; neither until it answers, so a wrong note never shows (#269).
    let mut panel = match (key_status(chat), key_note(chat)) {
        (Some(KeyStatus::Set), _) => panel.child(body),
        (_, Some(words)) => panel.child(
            text(words)
                .key("chat-key-note")
                .font(TextStyle::new(NOTE_SIZE, 400.0))
                .color(r.quiet)
                .wrap()
                .w_full(),
        ),
        // Until the store answers.
        (_, None) => panel,
    };
    if narrow {
        // A finger's swipe right closes it (ADR-0005's #267 addendum: the panel's, not the
        // arbiter's). A code block or table that scrolls sideways takes the swipe first (Rune's
        // inner scroll), and a long press still selects.
        panel = panel
            .on_drag(swipe)
            .claims_drag_axis(true)
            // Within half a device pixel of rest on a 3× screen, the phone's: the panel's edge has
            // stopped moving.
            .live_offset(chat.swipe.smooth(SPRING).rest_within(REST_PIXELS / 3.0));
    }
    layer.push(
        el().key("chat-scrim")
            .w_full()
            .h_full()
            .absolute(0.0, 0.0)
            .fill(r.scrim)
            .on_background_press(|_: &mut State| {})
            .child(panel),
    );
    layer.extend(popups);
}

/// The panel's padding: the study's `#chat` (#318 §8), 20 top, 24 at the sides, 22 at the
/// bottom, and 14, 16 and 18 on a narrow window (its `max-width: 719px`). Inside the safe area,
/// and above the keyboard.
struct Pads {
    top: f32,
    side: f32,
    bottom: f32,
}

fn pads(narrow: bool) -> Pads {
    if narrow {
        Pads {
            top: 14.0,
            side: 16.0,
            bottom: 18.0,
        }
    } else {
        Pads {
            top: 20.0,
            side: 24.0,
            bottom: 22.0,
        }
    }
}

/// The composer's row's glass (decision 5 on #318): a real blur of the messages scrolled under it,
/// except while a reply streams, when it's the tint over the paper, opaque, and blurs nothing, so
/// no streaming frame runs a blur, and the reply's words never show through.
fn controls(busy: bool) -> Backdrop {
    if busy { Backdrop::Streaming } else { Backdrop::Changing }
}

/// The words on a pill: 15 pt medium, 14 on a narrow window (#318 §3), out of the a11y tree (the
/// button carries the name).
fn pill_label(key: &'static str, words: &'static str, narrow: bool, color: Color) -> El {
    text(words)
        .key(key)
        .font(TextStyle::new(if narrow { 14.0 } else { 15.0 }, 500.0))
        .color(color)
        .a11y_hidden()
}

/// Reset and Stop: a neutral pill of glass over the messages (`backdrop`, [`controls`]), with the
/// hover and press washes; a `disabled` one keeps its place, its words muted to half (#318 §3).
fn neutral_pill(
    key: &'static str,
    words: &'static str,
    narrow: bool,
    disabled: bool,
    theme: Theme,
    backdrop: Backdrop,
    reduced: bool,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    // Off, only its words are muted: the glass stays as it is, so what it covers doesn't show
    // through it.
    let ink = if disabled {
        Color { a: DISABLED, ..r.ink }
    } else {
        r.ink
    };
    let look = crate::library::pill(narrow, r.focus).child(pill_label(
        if key == "chat-stop" {
            "chat-stop-label"
        } else {
            "chat-reset-label"
        },
        words,
        narrow,
        ink,
    ));
    let look = crate::library::washed(glass(look, theme, Layer::Control, backdrop, reduced), theme);
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// `color` muted halfway toward `toward` (#318 §3: a disabled control "mutes toward 50 %"),
/// opaque, mixed in sRGB as the role table's mixes are.
fn muted(color: Color, toward: Color) -> Color {
    use rune::color::{srgb_decode, srgb_encode};
    let m = |a: f32, b: f32| srgb_decode(srgb_encode(a) + (srgb_encode(b) - srgb_encode(a)) * DISABLED);
    Color {
        r: m(color.r, toward.r),
        g: m(color.g, toward.g),
        b: m(color.b, toward.b),
        a: 1.0,
    }
}

/// The picker's key: its trigger is `chat-model-trigger`, its listbox `chat-model-content`, each
/// model's option `chat-model-option-<ChatModel::key>`.
const PICKER: &str = "chat-model";

/// The model picker, labelled "Model" (ook-reader's `select`): the shared reading controls'
/// picker (#318 §6, [`crate::panel::picker`]), its listbox glass over the messages, the
/// catalogue (`chat_models`) under each provider's name, each model by its id, the chat model
/// chosen. Its listbox goes into `popups`. Off while a reply streams: the reply goes on to the
/// model it was sent to, and a pick whose provider had no key would put the note over it, with no
/// Stop (deviation from ook-reader, whose `select` stayed on; Reset is off then too).
fn model_picker(s: &State, reduced: bool, popups: &mut Vec<El>) -> El {
    let current = chat_model(s);
    let options: Vec<SelectOption> = chat_models()
        .into_iter()
        .map(|model| SelectOption::new(model.key(), model.id.clone()).group(model.provider.label()))
        .collect();
    let width = crate::panel::ControlWidth::Fixed(PICKER_WIDTH);
    let select = crate::panel::picker(s, PICKER, "Model", (&current.key(), &current.id), width, busy(&s.chat))
        .options(options)
        .open_state(&s.chat.picker, |s: &mut State| &mut s.chat.picker)
        .on_choose(pick);
    crate::panel::with_listbox(s, select, width, reduced, popups)
}

/// A finger's swipe on the panel (narrow windows: the iPhone): the panel follows it right, never
/// left; let go far or fast enough to the right (the page swipe's rule, `gesture::commit`) and it
/// closes, else it springs back. A mouse never swipes it: on a narrow Mac window, Close, the scrim
/// and Escape close it.
fn swipe(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    if !d.touch() {
        return;
    }
    let chat = &mut s.chat;
    let t = d.time();
    match d.phase {
        Phase::Down => {
            chat.swipe_speed = VelocityTracker::new();
            chat.swipe_speed.add(t, 0.0);
        }
        Phase::Move => {
            chat.swipe_speed.add(t, d.dx);
            chat.swipe.snap([d.dx.max(0.0), 0.0]);
        }
        Phase::Up if d.cancelled() => {
            chat.swipe.set([0.0; 2]);
        }
        Phase::Up => {
            chat.swipe_speed.add(t, d.dx);
            let speed = chat.swipe_speed.velocity();
            if crate::gesture::commit(d.dx, d.dy, speed) < 0 {
                close(s, tx);
                return;
            }
            chat.swipe.set_with_velocity([0.0; 2], [speed, 0.0]);
        }
    }
    tx.live_only();
}

/// The messages' and the composer's look (decision 13): the reader's own font, size and line
/// spacing, the page's, in the theme's colours. Made once per theme and typography.
#[derive(Clone)]
struct Look {
    theme: Theme,
    typography: Typography,
    markdown: MarkdownStyle,
    /// The kit with the composer's type set to the reading type.
    composer: Kit,
}

/// The type a message's body text is set in: the reading settings' family (Publisher's is the
/// default reading face, Literata: a book's own faces are the page's only), its size, the page
/// body's (`ook_layout::style::BASE_FONT_SIZE` at its percentage), and its line spacing.
pub(crate) fn reading_type(typography: Typography) -> TextStyle {
    let (family, _) = ook_layout::reading_faces(typography.font_family);
    let size = ook_layout::style::BASE_FONT_SIZE * f32::from(typography.font_size) / 100.0;
    TextStyle::new(size, 400.0)
        .family(Family::Named(family))
        .lh(size * f32::from(typography.line_height) / 100.0)
}

/// Registers the reading family's four faces with Rune, so text can be set in it by name. Rune
/// keeps each once: registering it again costs nothing and lays nothing out again.
fn reading_faces(typography: Typography, tx: &mut Tx) {
    let (_, faces) = ook_layout::reading_faces(typography.font_family);
    for face in faces {
        tx.add_static_font(face);
    }
}

/// Headings' sizes, times the body's: ook-reader's chat (`h1` 1.3em, `h2` 1.18em, `h3` 1.08em,
/// deeper 1em).
const HEADING_SCALE: [f32; 4] = [1.3, 1.18, 1.08, 1.0];
/// Code's size, times the body's, and its line spacing: ook-reader's (`code, pre` at 0.9em).
const CODE_SCALE: f32 = 0.9;
const CODE_LINE: f32 = 1.4;

/// The [`Look`] for `theme` and the chat's typography: the kit's Markdown look, in the theme's ink
/// and quiet text; the body in the reading type; headings in it too, bold, scaled from the body;
/// code in Rune's monospace, scaled from the body (plain: decision 5), on a quiet shade of the
/// paper; the page's own selection colour. The composer's text is in the reading type too.
fn look(chat: &Chat, theme: Theme, kit: &Kit) -> Look {
    let mut cached = chat.look.borrow_mut();
    if let Some(look) = cached.as_ref()
        && look.theme == theme
        && look.typography == chat.typography
    {
        return look.clone();
    }
    let body = reading_type(chat.typography);
    let code_size = body.size * CODE_SCALE;
    let mut markdown = MarkdownStyle::from_kit(kit)
        .text(ink(theme))
        .muted(quiet(theme))
        .body_font(body)
        .code_block_font(
            TextStyle::new(code_size, 400.0)
                .family(Family::Mono)
                .lh(code_size * CODE_LINE),
        )
        // Neutral ink tints (#318 §2's hover and pressed washes, a separator's rule): the accent's
        // washes are for current rows and the reader's own messages.
        .code_block(roles(theme).hover, roles(theme).pressed)
        .inline_code_bg(roles(theme).pressed)
        .quote_rule(roles(theme).separator)
        .rule(roles(theme).separator)
        .selection(selection(theme));
    for (level, scale) in (1..).zip(HEADING_SCALE) {
        let size = body.size * scale;
        markdown = markdown.heading_font(
            level,
            TextStyle {
                weight: 600.0,
                size,
                line_height: size * 1.3,
                ..body
            },
        );
    }
    let mut composer = kit.clone();
    composer.metrics.text_area = Some(TextAreaMetrics {
        style: body,
        // The panel sets the composer's own (`COMPOSER_PAD`).
        padding: COMPOSER_PAD.0,
    });
    let look = Look {
        theme,
        typography: chat.typography,
        markdown,
        composer,
    };
    *cached = Some(look.clone());
    look
}

/// A quiet line in the list: "No messages yet.", "Thinking…" (static: no spinner, decision 4).
fn note(key: &'static str, words: &'static str, theme: Theme) -> El {
    text(words)
        .key(key)
        .font(TextStyle::new(NOTE_SIZE, 400.0))
        .color(quiet(theme))
}

/// How far a message's text has come, which decides whether its links are links (#270).
#[derive(Clone, Copy)]
enum Drawn {
    /// The reply still coming in.
    Streaming,
    /// A message in the list: `cut` for a reply kept cut off (Stop, or a failure after text).
    Settled { cut: bool },
}

/// One message as Markdown: the reader's on a quiet fill, the model's on the paper. A group named
/// for whose it is. While the reply is still coming ([`Drawn::Streaming`]): no motion and no
/// reveal, so it draws only on the drains (decision 4). Images draw as their alt text, never
/// fetched.
///
/// Links are links only in a whole message: Rune links an address as it stands, so a reply still
/// streaming, or one cut off, may end in half of one (`https://exa` for `https://example.com`, a
/// different host). Those draw every link as its text, a whole one above the cut too, since the
/// text can't tell which is whole; a streaming reply's links come once it ends. Settling redraws
/// them: Rune doesn't memoise a block with links while `link_targets` is set.
fn bubble(key: String, role: Role, body: &str, drawn: Drawn, style: &MarkdownStyle, theme: Theme) -> El {
    let streaming = matches!(drawn, Drawn::Streaming);
    let links = matches!(drawn, Drawn::Settled { cut: false });
    let markdown = Markdown::new(body)
        .key(format!("{key}-text"))
        .selectable(true)
        // A wide code block or table scrolls sideways in its own viewport (ook-reader's
        // `overflow-x: auto`): on the iPhone that sideways swipe is the block's, not the panel's.
        .scroll_wide(true)
        .missing_image(MissingImage::AltText)
        .streaming(streaming)
        .streaming_motion(false)
        .link_targets(move |dest| links && safe_href(dest).is_some())
        .on_link_tx(open_link)
        .render(style);
    let bubble = col()
        .key(key)
        .role("group")
        .label(match role {
            Role::User => "You",
            Role::Assistant => "Reply",
        })
        .w_full()
        .child(markdown);
    match role {
        // The reader's own words on the 10 % accent wash (#318 §8).
        Role::User => bubble
            .radius(YOU_RADIUS)
            .py(YOU_PAD.0)
            .px(YOU_PAD.1)
            .fill(roles(theme).wash),
        Role::Assistant => bubble.py(REPLY_PAD.0).px(REPLY_PAD.1),
    }
}

/// A reply's link, clicked, tapped, activated by key or VoiceOver, or picked in Rune's own menu
/// (its Open Link runs this handler): it opens only what [`safe_href`] makes of it (#270). The
/// rest never get here, as `link_targets` draws them as text. Nothing is logged: the URL is the
/// reply's, so the open is `open_url_redacted`, whose failure Rune logs without it.
fn open_link(_: &mut State, dest: &str, tx: &mut Tx) {
    if let Some(href) = safe_href(dest) {
        let _ = tx.open_url_redacted(&href);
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
