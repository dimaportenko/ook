//! The chat panel, slice 11's tracer (#266): Ask AI in the chrome opens it, Enter sends, and the
//! reply streams in (as Markdown since #267, whose tests are `chat_panel`'s) from a scripted provider: a recorded transcript replayed through
//! `ook-ai`'s real `read_stream` and parser, chunks released by the test, never the network
//! (`testing::with_replies`). The key comes from a `Memory` store with a made-up key; a store that
//! counts or holds its calls shows when it's read. Input goes in as the platform sends it: a click
//! on the Mac, a finger on the phone, typing and Enter as key events. What's asserted is what the
//! reader sees (the panel, the text in the tree), what the provider was sent, and the frames drawn
//! on the virtual clock.

use std::sync::Arc;

use ook_core::ai::Provider;
use ook_core::secrets::{Memory, SecretError, SecretStore, api_key};
use ook_ui::testing::{self, CountingStore, Script, TestLibrary, settle};
use ook_ui::{Secrets, Services};
use rune::{Key, KeyEvent, Mods};

use crate::selection::edge_word;
use crate::settings::{Rt, centre_of, click, league, open_panel, panel_open, press, tap, toc_open};
use crate::theme::{assert_still_for, run_out};

const PLAIN: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/plain.sse");
const REASONING: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/reasoning.sse");
pub(crate) const PLAIN_REPLY: &str = "Ankh-Morpork — Анк-Морпорк.";

pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

/// A store holding a made-up OpenAI key.
pub(crate) fn keyed() -> Arc<Memory> {
    let store = Arc::new(Memory::default());
    api_key::save(store.as_ref(), Provider::OpenAi, "sk-test").expect("the memory store saves");
    store
}

/// The Red-Headed League on the Mac, with `store` as the key store and `scripts` as the replies.
pub(crate) fn mac_with(store: Secrets, scripts: impl IntoIterator<Item = Script>) -> Rt {
    league(testing::with_replies(
        testing::with_secrets(testing::services(), store),
        scripts,
    ))
}

/// The same on the phone, in portrait.
pub(crate) fn phone_with(store: Secrets, scripts: impl IntoIterator<Item = Script>) -> Rt {
    let services = testing::with_replies(testing::with_secrets(testing::services(), store), scripts);
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ios: true,
            ..services
        },
        PHONE,
        3.0,
    );
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// OpenAI's plain transcript, one event a chunk, nothing released yet.
pub(crate) fn plain() -> Script {
    Script::events(Provider::OpenAi, PLAIN)
}

/// Opens the chat with a click on Ask AI, and waits for the store's answer on the key (#269), so
/// the conversation and the composer show (or the note does).
pub(crate) fn open_chat(rt: &mut Rt) {
    let ask = centre_of(rt, "chrome-ask-ai");
    click(rt, ask);
    assert!(testing::chat_open(rt), "Ask AI opened the chat");
    settle(rt);
}

/// Types `text` into the focused composer and presses Enter.
pub(crate) fn ask(rt: &mut Rt, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.0);
}

/// Whether the composer's editor has the keyboard focus.
pub(crate) fn composer_focused(rt: &Rt) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .is_some_and(|e| e.path.contains("chat-composer/"))
}

pub(crate) fn on_screen(rt: &Rt, key: &str) -> bool {
    rt.presented(key).is_some()
}

/// The accessibility node keyed `key`, if it's in the tree.
pub(crate) fn node(rt: &Rt, key: &str) -> Option<serde_json::Value> {
    fn find(v: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
        if v.get("key").and_then(|k| k.as_str()) == Some(key) {
            return Some(v.clone());
        }
        v.get("children")?.as_array()?.iter().find_map(|c| find(c, key))
    }
    find(&crate::a11y_json(rt), key)
}

/// All the text a screen reader reads inside the element keyed `key`.
pub(crate) fn text_of(rt: &Rt, key: &str) -> String {
    fn gather(v: &serde_json::Value, out: &mut String) {
        if let Some(name) = v.get("name").and_then(|n| n.as_str()) {
            out.push_str(name);
        }
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
            gather(c, out);
        }
    }
    let mut out = String::new();
    // A message's text: its Markdown (`<key>-text`), not the group's own name ("You", "Reply").
    if let Some(node) = node(rt, &format!("{key}-text")).or_else(|| node(rt, key)) {
        gather(&node, &mut out);
    }
    out
}

/// What the panel shows of the reply in progress: "Thinking…", its text, or nothing.
pub(crate) fn reply_shown(rt: &Rt) -> Option<String> {
    if on_screen(rt, "chat-thinking") {
        Some("Thinking…".to_owned())
    } else {
        on_screen(rt, "chat-reply").then(|| text_of(rt, "chat-reply"))
    }
}

/// Lets go of the composer's focus (a click on the panel's title), so its caret's blink doesn't
/// count as the chat drawing.
pub(crate) fn blur(rt: &mut Rt) {
    let title = centre_of(rt, "chat-title");
    click(rt, title);
    run_out(rt);
}

/// Ask AI opens the chat panel over the book: on the Mac at the window's trailing edge, 42rem
/// wide, with the composer focused; on the phone across the whole width. The book stays under it,
/// on the same page.
#[test]
fn ask_ai_opens_the_chat_panel() {
    let mut rt = mac_with(keyed(), []);
    let page = rt.state.book().unwrap().current();
    open_chat(&mut rt);
    let ([x, _, w, _], _) = rt.presented("chat-panel").expect("the panel is on screen");
    assert_eq!((x + w, w), (800.0, 672.0), "at the trailing edge, 42rem wide");
    assert!(on_screen(&rt, "chat-scrim"));
    assert!(
        rt.presented_focus_key()
            .is_some_and(|k| k.starts_with("chat-composer") || k == "input"),
        "the composer has the keyboard: {:?}",
        rt.presented_focus_key()
    );
    assert_eq!(rt.state.book().unwrap().current(), page, "the book didn't move");

    let mut rt = phone_with(keyed(), []);
    let ask = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask);
    let ([x, _, w, _], _) = rt.presented("chat-panel").expect("the panel is on screen");
    assert_eq!((x, w), (0.0, PHONE.0), "the whole width on the phone");
}

/// The reply streams in piece by piece as the provider sends it, then settles as the chat's
/// second message, under the question.
#[test]
fn stream_appends_and_settles() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");

    // The opener and the first piece, then the second.
    script.release(2);
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork"));
    script.release(1);
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork — Анк-"));

    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt), None, "settled: no reply in progress");
    assert_eq!(
        testing::chat_messages(&rt),
        [(true, "Which city?".to_owned()), (false, PLAIN_REPLY.to_owned())]
    );
    assert_eq!(text_of(&rt, "chat-message-0"), "Which city?");
    assert_eq!(text_of(&rt, "chat-message-1"), PLAIN_REPLY);
    assert_eq!(testing::chat_tasks(&rt), 0, "the reply's task ended");
}

/// "Thinking…" shows from the moment the question is sent, through the model's reasoning, until
/// its first words; then the words replace it.
#[test]
fn the_reply_shows_thinking_first() {
    let script = Script::events(Provider::OpenAi, REASONING);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Thinking…"), "before anything came");

    // The opener and the two reasoning chunks.
    script.release(3);
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Thinking…"), "while it reasons");

    script.release(1);
    testing::take_reply(&mut rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork."), "its first words");
}

/// A follow-up sends the whole conversation: the first question, its reply, then the new one.
#[test]
fn follow_up_sends_history() {
    let (first, second) = (plain(), plain());
    let mut rt = mac_with(keyed(), [first.clone(), second.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    first.release_all();
    testing::take_reply(&mut rt, &first);

    ask(&mut rt, "And its river?");
    second.release_all();
    testing::take_reply(&mut rt, &second);

    let sent = second.sent();
    assert_eq!(sent.len(), 1);
    let sent: Vec<_> = sent[0].iter().map(|m| (m.role(), m.text().to_owned())).collect();
    use ook_ai::Role::{Assistant, User};
    assert_eq!(
        sent,
        [
            (User, "Which city?".to_owned()),
            (Assistant, PLAIN_REPLY.to_owned()),
            (User, "And its river?".to_owned()),
        ]
    );
    assert_eq!(testing::chat_messages(&rt).len(), 4);
}

/// A reply of `n` one-word pieces, in OpenAI's wire format, ending with `[DONE]`.
pub(crate) fn long_reply(n: usize) -> Script {
    let chunks = (0..n)
        .map(|i| {
            format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"w{i} \"}}}}]}}\n\n").into_bytes()
        })
        .chain(std::iter::once(b"data: [DONE]\n\n".to_vec()));
    Script::new(Provider::OpenAi, chunks)
}

/// Rune's keep-link factor (`KEEP_LINK_WAKE_FACTOR`, `platform/ios/machine.rs`, since rune#7951):
/// the link stays on for a wake within this many refresh periods of the frame's clock.
const KEEP_LINK_FACTOR: f64 = 1.25;
/// The refresh rates the model runs at: ProMotion's 120 Hz, and 60 Hz (Low Power Mode, or a
/// 60 Hz iPhone; #296's "known risk: 60 Hz devices").
pub(crate) const IOS_REFRESH_RATES: [u32; 2] = [120, 60];
// The drain's wake is further off than the keep-link span at its largest, the span at any rate
// (Rune clamps the period to ≤ 1/60 s: 1.25 × 1/60 s, ~20.8 ms), so the link pauses between drains
// at either rate (#289, rune#7951).
const _: () = assert!(
    testing::CHAT_DRAIN_EVERY > KEEP_LINK_FACTOR / 60.0,
    "the drain's wake is within Rune's keep-link span at its largest"
);

/// The frames Rune's iOS host draws while `script`'s pieces are released evenly over 1 s of virtual
/// time, on a `CADisplayLink` at `hz`, as Rune `6069225` decides it (rune#7951, `dd9ea02`). After
/// each frame the link keeps running, a frame at every refresh, while the app animates or its next
/// wake is at most `1.25 ×` the refresh period from the frame's own clock (`platform/ios/machine.rs`,
/// `keep_link_wake_threshold_secs`; the span is `embed_frame.rs`'s `wake_from_clock_secs`, the
/// deadline − `rt.clock`, so the frame's work doesn't shrink it). Else the link pauses, and a frame
/// comes only for a wake that's due (a strict timer, rune#6972) or a `Waker` call since the last
/// frame. Returns the frames drawn and how many of them were animating.
///
/// Rune's rule is on the frame clock, so the model charges frames no work: a slow drain frame no
/// longer keeps the link on (it did at `c329937`, where the span ran from the frame's end, #289).
pub(crate) fn frames_on_ios_link(rt: &mut Rt, script: &Script, hz: u32) -> (usize, usize) {
    let refreshes = hz as usize;
    let vsync = 1.0 / f64::from(hz);
    let keep_link = KEEP_LINK_FACTOR * vsync;
    let pieces = script.len();
    let start = rt.clock();
    let mut last_frame = start;
    let mut wakes = testing::chat_wakes(rt);
    let (mut released, mut drawn, mut animating, mut link) = (0, 0, 0, false);
    for refresh in 1..=refreshes {
        let now = start + refresh as f64 * vsync;
        let due = (refresh * pieces / refreshes).min(pieces);
        if due > released {
            script.release(due - released);
            released = due;
            testing::reply_waits(rt, script);
        }
        let woken = testing::chat_wakes(rt) > wakes;
        let wake_due = rt.wake_deadline().is_some_and(|d| d <= now + 1e-9);
        if link || woken || wake_due || rt.animating {
            rt.frame(now - last_frame);
            last_frame = now;
            wakes = testing::chat_wakes(rt);
            drawn += 1;
            animating += usize::from(rt.animating);
            let clock = rt.clock();
            link = rt.animating || rt.wake_deadline().is_some_and(|d| d - clock <= keep_link);
        }
    }
    (drawn, animating)
}

/// The budget's frame count on the iPhone (#20, #264, #289): 600 pieces released evenly over 1 s
/// draw ≤ 31 frames on Rune's iOS display link ([`frames_on_ios_link`]), at `hz`: each drain's wake
/// is far enough off for the link to pause until it. Each frame drawn is counted. The composer is
/// unfocused, so no caret blink is counted.
///
/// 31, not 30, as `wakes_coalesced_to_30hz` allowed before #289: the 1 s window holds the first
/// piece's frame, the next piece's (woken before the drain's wake was set; the second frame draws
/// nothing new), then 29 drains 1/30 s apart. The steady rate is 30. Set `DRAIN_EVERY` under
/// `1.25 × 1/60 s` and the link stays on at 60 Hz (60 frames).
fn link_rests_while_streaming(hz: u32) {
    const PIECES: usize = 600;
    let script = long_reply(PIECES);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count to six hundred");
    blur(&mut rt);
    testing::reply_waits(&rt, &script);

    let (drawn, _) = frames_on_ios_link(&mut rt, &script, hz);
    assert!(drawn <= 31, "{hz} Hz: {PIECES} pieces over 1 s drew {drawn} frames");
    assert!(
        drawn >= 15,
        "{hz} Hz: the reply should draw as it streams, drew {drawn}"
    );
    let shown = reply_shown(&rt).unwrap_or_default();
    assert!(
        shown.split_whitespace().count() > 550,
        "{hz} Hz: the reply kept up: {} words",
        shown.split_whitespace().count()
    );
}

/// [`link_rests_while_streaming`] on a 120 Hz ProMotion display.
#[test]
fn streaming_lets_the_ios_display_link_rest() {
    link_rests_while_streaming(120);
}

/// [`link_rests_while_streaming`] at 60 Hz (Low Power Mode, or a 60 Hz iPhone; #296).
#[test]
fn streaming_lets_the_ios_display_link_rest_at_60_hz() {
    link_rests_while_streaming(60);
}

/// Once the reply settles nothing is drawn: no wake left, no animation, on the Mac and the phone.
#[test]
fn no_frames_at_rest_after_stream() {
    for phone in [false, true] {
        let script = long_reply(40);
        let mut rt = if phone {
            phone_with(keyed(), [script.clone()])
        } else {
            mac_with(keyed(), [script.clone()])
        };
        let press_at = if phone { tap } else { click };
        let ask_ai = centre_of(&rt, "chrome-ask-ai");
        press_at(&mut rt, ask_ai);
        let composer = centre_of(&rt, "chat-composer");
        press_at(&mut rt, composer);
        ask(&mut rt, "Count to forty");
        blur(&mut rt);
        // Pieces a few at a time, so drains' wakes are set as the reply ends.
        for _ in 0..10 {
            script.release(4);
            testing::reply_waits(&rt, &script);
            rt.frame(1.0 / 60.0);
        }
        script.release_all();
        testing::reply_waits(&rt, &script);
        // The frames up to the drain that settles it, and nothing after: no drain's wake is left.
        for _ in 0..10 {
            if testing::chat_messages(&rt).len() == 2 {
                break;
            }
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(testing::chat_messages(&rt).len(), 2, "phone {phone}: the reply settled");
        assert_eq!(
            rt.wake_deadline(),
            None,
            "phone {phone}: a wake left after the reply settled"
        );
        assert_still_for(
            &mut rt,
            10.0,
            if phone {
                "phone, after the reply"
            } else {
                "Mac, after the reply"
            },
        );
    }
}

/// While the reply hasn't sent anything, "Thinking…" is static: nothing is drawn.
#[test]
fn not_animating_while_waiting_for_the_first_piece() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    blur(&mut rt);
    testing::reply_waits(&rt, &script);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Thinking…"));
    assert_still_for(&mut rt, 5.0, "waiting for the first piece");
}

/// The chat's runtime isn't built at launch, nor when the panel opens: only when the first
/// message is sent.
#[test]
fn launch_starts_no_chat_runtime() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    assert!(!testing::chat_runtime_started(&rt), "launch built the chat runtime");
    open_chat(&mut rt);
    assert!(!testing::chat_runtime_started(&rt), "opening the panel built it");
    ask(&mut rt, "Which city?");
    assert!(testing::chat_runtime_started(&rt), "the first message builds it");
}

/// The key is read off the UI thread when the panel opens (whether it's set: the note's, #269)
/// and when a message is sent (by the reply's task), once each: not at launch, not when the book
/// opens, not while typing (ADR-0007).
#[test]
fn the_key_is_read_when_sending() {
    let store = Arc::new(CountingStore::default());
    store.set("openai-api-key", "sk-test").expect("the memory store saves");
    let calls = || store.calls() - 1;
    let script = plain();
    let mut rt = mac_with(store.clone(), [script.clone()]);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(calls(), 0, "the book opened without reading the store");
    open_chat(&mut rt);
    assert_eq!(calls(), 1, "opening the panel asked whether the key is set");
    rt.key(KeyEvent {
        key: Key::Text("Which city?".to_owned()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(calls(), 1, "typing read nothing");

    press(&mut rt, Key::Enter);
    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert_eq!(calls(), 2, "sending read the key once");
    assert_eq!(testing::chat_messages(&rt).len(), 2);
}

/// Closing the panel ends the chat: by Close, by a click on the scrim (which turns no page) and
/// by Escape. Its reply's task is aborted, the conversation goes, and the panel opens empty again.
#[test]
fn closing_the_panel_ends_the_chat_and_its_stream() {
    type Close = (&'static str, fn(&mut Rt));
    let ways: [Close; 3] = [
        ("Close", |rt| {
            let close = centre_of(rt, "chat-close");
            click(rt, close);
        }),
        // On the book, left of the panel.
        ("the scrim", |rt| click(rt, (60.0, 300.0))),
        ("Escape", |rt| press(rt, Key::Escape)),
    ];
    for (how, close) in ways {
        let script = plain();
        let mut rt = mac_with(keyed(), [script.clone()]);
        let page = rt.state.book().unwrap().current();
        open_chat(&mut rt);
        ask(&mut rt, "Which city?");
        script.release(2);
        testing::take_reply(&mut rt, &script);
        assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork"), "{how}");

        close(&mut rt);
        assert!(!testing::chat_open(&rt), "{how} closed the chat");
        assert!(!on_screen(&rt, "chat-panel"), "{how}");
        testing::wait_no_reply(&rt);
        script.release_all();
        run_out(&mut rt);
        assert_eq!(script.ended(), 0, "{how}: the stream was stopped, not read to its end");
        assert_eq!(rt.state.book().unwrap().current(), page, "{how} turned the page");

        open_chat(&mut rt);
        assert!(testing::chat_messages(&rt).is_empty(), "{how}: the chat opened empty");
        assert_eq!(reply_shown(&rt), None, "{how}");
    }
}

/// The panel is modal (decision 3 on #264): with it open, the book under it is out of reach.
/// VoiceOver can't press Close book, Ask AI (so #268's panel-open branch, which sends or drafts a
/// passage, has no input) or the page, and a turn key turns nothing.
#[test]
fn the_book_under_the_chat_is_out_of_reach() {
    let mut rt = mac_with(keyed(), []);
    let page = rt.state.book().unwrap().current();
    open_chat(&mut rt);

    assert!(
        !rt.accessibility_action("chrome-close", rune::a11y::Action::Click, None),
        "VoiceOver pressed Close book past the chat"
    );
    assert!(
        !rt.accessibility_action("chrome-ask-ai", rune::a11y::Action::Click, None),
        "VoiceOver pressed Ask AI past the chat: `ask_about`'s panel-open branch (#268) is reachable"
    );
    blur(&mut rt);
    press(&mut rt, Key::Right);
    assert!(rt.state.book().is_some() && testing::chat_open(&rt));
    assert_eq!(rt.state.book().unwrap().current(), page, "a turn key turned the page");
}

/// A store whose next read, once [`HeldStore::hold`] arms it, waits until [`HeldStore::open`]:
/// for "the key is still being read". Reads before it (the panel's check, #269) and after it
/// don't wait.
#[derive(Default)]
struct HeldStore {
    inner: Memory,
    /// Whether the held read has started, whether it may finish, and whether the next read is
    /// held.
    state: std::sync::Mutex<(bool, bool, bool)>,
    changed: std::sync::Condvar,
}

impl HeldStore {
    /// Holds the next read.
    fn hold(&self) {
        self.state.lock().unwrap().2 = true;
    }

    fn open(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }

    /// Waits until a read has started (and is held).
    fn wait_reading(&self) {
        let state = self.state.lock().unwrap();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, std::time::Duration::from_secs(30), |s| !s.0)
            .unwrap();
        assert!(state.0, "nothing read the store in 30 s");
    }
}

impl SecretStore for HeldStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        let mut state = self.state.lock().unwrap();
        if std::mem::take(&mut state.2) {
            state.0 = true;
            self.changed.notify_all();
            drop(self.changed.wait_while(state, |s| !s.1).unwrap());
        } else {
            drop(state);
        }
        self.inner.get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.inner.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.inner.forget(name)
    }
}

/// A reply whose task was stopped (the panel closed) but sent its pieces anyway, here because it
/// was still reading the key, can't abort till then and then streams to its end without waiting:
/// what it sends after the stop is dropped, so the chat opened again stays empty.
#[test]
fn late_deltas_after_stop_are_dropped() {
    let store = Arc::new(HeldStore::default());
    api_key::save(&store.inner, Provider::OpenAi, "sk-test").expect("the memory store saves");
    let script = plain();
    script.release_all();
    let mut rt = mac_with(store.clone(), [script.clone()]);
    open_chat(&mut rt);
    store.hold();
    ask(&mut rt, "Which city?");
    // The reply's task is reading the key, where an abort can't stop it.
    store.wait_reading();
    press(&mut rt, Key::Escape);
    open_chat(&mut rt);

    store.open();
    testing::wait_no_reply(&rt);
    assert_eq!(script.ended(), 1, "the stopped task streamed its reply after all");
    run_out(&mut rt);

    assert!(testing::chat_messages(&rt).is_empty(), "the stopped reply landed");
    assert_eq!(reply_shown(&rt), None);
    assert!(!on_screen(&rt, "chat-message-0"));
}

/// A reply whose task panics (here the provider hook, as a store or a provider might) settles as
/// stopped, never stays on "Thinking…", and the chat takes the next question (#277's review).
#[test]
fn a_panicking_reply_settles_as_stopped() {
    let services = testing::with_secrets(testing::services(), keyed());
    let mut rt = league(Services {
        providers: Arc::new(|_, _| panic!("a test fault: the provider hook panics")),
        ..services
    });
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    testing::wait_no_reply(&rt);
    run_out(&mut rt);

    assert_eq!(reply_shown(&rt), None, "still thinking");
    assert_eq!(text_of(&rt, "chat-error"), "The reply stopped.");
    ask(&mut rt, "Which city, again?");
    testing::wait_no_reply(&rt);
    run_out(&mut rt);
    assert_eq!(testing::chat_messages(&rt).len(), 2, "the next question was taken");
}

/// A key forgotten after the panel saw it (the note's check, #269) and before a send: the reply's
/// task finds no key for the chat model's provider (OpenAI's Luna, the default), and the reply
/// settles as the line saying to add one; the question stays.
#[test]
fn missing_key_settles_with_the_note() {
    let store = keyed();
    let mut rt = mac_with(store.clone(), []);
    open_chat(&mut rt);
    api_key::forget(store.as_ref(), Provider::OpenAi).expect("the memory store forgets");
    ask(&mut rt, "Which city?");
    testing::wait_no_reply(&rt);
    run_out(&mut rt);

    assert_eq!(text_of(&rt, "chat-error"), "Add your OpenAI key in settings to chat.");
    assert_eq!(testing::chat_messages(&rt), [(true, "Which city?".to_owned())]);
    assert_eq!(reply_shown(&rt), None);
}

/// One surface at a time: Ask AI (reached by VoiceOver past the open surface's scrim) closes the
/// reading settings panel, saving its book template edit first, and the ToC.
#[test]
fn ask_ai_closes_the_reading_settings_panel() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("league");
    let mut rt = testing::headless(library.services(), (800.0, 1100.0), 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    open_panel(&mut rt);
    let field = centre_of(&rt, "book-template-field");
    click(&mut rt, field);
    rt.key(KeyEvent {
        key: Key::Text("Explain ".to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(testing::book_template_waiting(&rt));

    assert!(rt.accessibility_action("chrome-ask-ai", rune::a11y::Action::Click, None));
    settle(&mut rt);
    assert!(!panel_open(&rt), "Ask AI closed the panel");
    assert!(testing::chat_open(&rt));
    assert!(!testing::book_template_waiting(&rt), "the edit was saved first");

    press(&mut rt, Key::Escape);
    let toc = centre_of(&rt, "chrome-toc");
    click(&mut rt, toc);
    assert!(toc_open(&rt));
    assert!(rt.accessibility_action("chrome-ask-ai", rune::a11y::Action::Click, None));
    settle(&mut rt);
    assert!(!toc_open(&rt), "Ask AI closed the ToC");
    assert!(testing::chat_open(&rt));
}

/// Ask AI pressed while an edge tap waits for the double-tap window drops the tap's turn, as the
/// ToC does: it never fires, with the chat open or after it closes.
#[test]
fn ask_ai_drops_held_tap() {
    let mut rt = phone_with(keyed(), []);
    let page = rt.state.book().unwrap().current();
    let (_, at) = edge_word(&rt, true);
    rt.touch(1, rune::TouchPhase::Started, at.0, at.1, 0.0);
    rt.frame(1.0 / 120.0);
    rt.touch(1, rune::TouchPhase::Ended, at.0, at.1, 0.0);
    rt.frame(1.0 / 120.0);
    assert!(testing::tap_waiting(&rt), "the edge tap waits");

    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    assert!(testing::chat_open(&rt));
    assert!(!testing::tap_waiting(&rt), "the tap's turn was dropped");
    press(&mut rt, Key::Escape);
    run_out(&mut rt);
    assert_eq!(
        rt.state.book().unwrap().current(),
        page,
        "the dropped tap turned the page"
    );
}

/// The chat's PNGs for the PR and the walk (#266, #267, #271, #325), headless (the CPU painter:
/// the listbox's blur is the GPU's to show): every state, wide (800×600 at 2×) and narrow
/// (390×844 at 3×), in each theme. The states: empty, missing key, unavailable store, Thinking,
/// streaming (scrolled up a little), stopped, failed,
/// settled (the plain reply), the long Markdown reply (`openai/markdown.sse`) settled and scrolled
/// up, and the picker open. Then the long reply in the reader's own type, Sans
/// at 150 % / 180 % (decision 13). By hand:
/// `OOK_CHAT_SNAPS=DIR cargo test -p ook-ui --test app -- --ignored chat::snap_chat_panel`.
#[test]
#[ignore = "writes PNGs for the PR, by hand"]
fn snap_chat_panel() {
    const MARKDOWN_SSE: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/markdown.sse");
    let dir = std::path::PathBuf::from(std::env::var("OOK_CHAT_SNAPS").expect("set OOK_CHAT_SNAPS to a folder"));
    let write = |rt: &mut Rt, name: &str| {
        let (width, rgba) = crate::theme::capture(rt, "book");
        let height = rgba.len() / 4 / width;
        ook_testkit::Image::new(width as u32, height as u32, rgba)
            .write_png(&dir.join(format!("{name}.png")))
            .expect("the PNG is written");
    };
    // Up the list a little, off its end.
    let scroll_up = |rt: &mut Rt, by: f32| {
        let (x, y) = centre_of(rt, "chat-list");
        rt.wheel_event(rune::WheelEvent::new(0.0, by).at(x, y));
        run_out(rt);
    };
    let states = [
        "empty",
        "missing-key",
        "unavailable",
        "thinking",
        "streaming",
        "stopped",
        "failed",
        "settled",
        "markdown",
        "picker",
    ];
    let runs = ook_core::Theme::ALL
        .into_iter()
        .flat_map(|theme| [("wide", false, theme), ("narrow", true, theme)])
        .flat_map(|run| states.map(|state| (run, state)));
    for ((size, phone, theme), state) in runs {
        let script = match state {
            "streaming" | "markdown" => Script::events(Provider::OpenAi, MARKDOWN_SSE),
            "failed" => Script::events(Provider::OpenAi, MARKDOWN_SSE).fail_after(40),
            _ => plain(),
        };
        let store: Secrets = match state {
            "missing-key" => Arc::new(Memory::default()),
            "unavailable" => Arc::new(testing::UnavailableStore),
            _ => keyed(),
        };
        let mut rt = if phone {
            phone_with(store, [script.clone()])
        } else {
            mac_with(store, [script.clone()])
        };
        testing::choose_theme(&mut rt, theme);
        settle(&mut rt);
        open_chat(&mut rt);
        match state {
            "thinking" => {
                ask(&mut rt, "Which city?");
                testing::reply_waits(&rt, &script);
                blur(&mut rt);
            }
            "streaming" => {
                ask(&mut rt, "Explain this passage");
                script.release(400);
                testing::take_reply(&mut rt, &script);
                blur(&mut rt);
                scroll_up(&mut rt, 120.0);
            }
            "stopped" => {
                ask(&mut rt, "Which city?");
                script.release(3);
                testing::take_reply(&mut rt, &script);
                let stop = centre_of(&rt, "chat-stop");
                click(&mut rt, stop);
                blur(&mut rt);
            }
            "failed" => {
                ask(&mut rt, "Explain this passage");
                script.release_all();
                testing::wait_no_reply(&rt);
                blur(&mut rt);
            }
            "settled" | "markdown" => {
                ask(&mut rt, "Which city?");
                script.release_all();
                testing::take_reply(&mut rt, &script);
                blur(&mut rt);
                if state == "markdown" {
                    scroll_up(&mut rt, 500.0);
                }
            }
            "picker" => {
                let picker = centre_of(&rt, "chat-model-trigger");
                click(&mut rt, picker);
            }
            _ => {}
        }
        run_out(&mut rt);
        write(
            &mut rt,
            &format!("chat-{state}-{size}-{}", ook_core::Choice::slug(theme)),
        );
        if state == "streaming" {
            // Let the reply end before the runtime goes.
            script.release_all();
            testing::wait_no_reply(&rt);
        }
    }
    // The reader's own type, large and in a non-default face (decision 13).
    let big = ook_core::Typography {
        font_family: ook_core::FontFamily::Sans,
        font_size: 150,
        line_height: 180,
        ..ook_core::Typography::default()
    };
    for (name, phone, theme) in [
        ("chat-markdown-sans-150-wide-day", false, ook_core::Theme::Day),
        ("chat-markdown-sans-150-narrow-sepia", true, ook_core::Theme::Sepia),
    ] {
        let script = Script::events(Provider::OpenAi, MARKDOWN_SSE);
        let mut rt = if phone {
            phone_with(keyed(), [script.clone()])
        } else {
            mac_with(keyed(), [script.clone()])
        };
        testing::choose_theme(&mut rt, theme);
        testing::choose_typography(&mut rt, big);
        settle(&mut rt);
        open_chat(&mut rt);
        ask(&mut rt, "Explain this passage");
        script.release_all();
        testing::take_reply(&mut rt, &script);
        blur(&mut rt);
        scroll_up(&mut rt, 500.0);
        write(&mut rt, name);
    }
}
