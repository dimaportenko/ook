//! The chat panel in full (#267): Markdown replies, the composer's Enter rule, Stop and Reset,
//! following the end, the panel per platform (the scrim, the swipe right, a resize), VoiceOver,
//! and the input overlaps of spec #264's table (ADR-0005's #267 addendum). Replies come from the
//! scripted provider, as in `chat` (#266). Input goes in as the platform sends it; what's
//! asserted is what the reader sees and hears: the text and roles in the tree, the pixels, the
//! page under the panel, what the provider was sent, and the frames drawn on the virtual clock.

use ook_core::Theme;
use ook_core::ai::Provider;
use ook_ui::testing::{self, Script, settle};
use rune::accesskit::Role as A11yRole;
use rune::{Ime, Key, KeyEvent, Mods, TouchPhase, WheelEvent};

use crate::chat::{
    PHONE, PLAIN_REPLY, ask, blur, keyed, long_reply, mac_with, node, on_screen, open_chat, phone_with, plain,
    reply_shown, text_of,
};
use crate::selection::copy;
use crate::settings::{Rt, centre_of, click, press, tap};
use crate::theme::{assert_still_for, capture, pixel, run_out};

/// A reply from `deltas`, one piece each, in OpenAI's wire format, ending with `[DONE]`.
pub(crate) fn reply_of(deltas: &[&str]) -> Script {
    let chunks = deltas
        .iter()
        .map(|delta| {
            let event = serde_json::json!({"choices": [{"index": 0, "delta": {"content": delta}}]});
            format!("data: {event}\n\n").into_bytes()
        })
        .chain(std::iter::once(b"data: [DONE]\n\n".to_vec()));
    Script::new(Provider::OpenAi, chunks)
}

/// A short reply with a heading, emphasis, a list and a code fence.
const MARKDOWN: [&str; 4] = [
    "# The city\n\nIt is **old** and *loud*.\n\n",
    "- Ankh\n- Morpork\n\n",
    "```\nlet river = \"thick\";\n",
    "```\n",
];

/// The (role, name) of every node under the one keyed `key`, depth first.
fn roles_in(rt: &Rt, key: &str) -> Vec<(String, String)> {
    fn walk(v: &serde_json::Value, out: &mut Vec<(String, String)>) {
        let field = |f: &str| v.get(f).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        out.push((field("role"), field("name")));
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    if let Some(n) = node(rt, key) {
        walk(&n, &mut out);
    }
    out
}

/// The page on screen.
fn page(rt: &Rt) -> usize {
    rt.state.book().unwrap().current()
}

/// What the screen reader was last asked to say, raw: Rune alternates a trailing zero-width space
/// so the same words said again are a change, so a second announcement changes this.
pub(crate) fn announced_raw(rt: &Rt) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == A11yRole::Status)
        .and_then(|(_, n)| n.label().map(str::to_owned))
}

pub(crate) fn announced(rt: &Rt) -> Option<String> {
    announced_raw(rt).map(|l| l.trim_end_matches('\u{200b}').to_owned())
}

/// A key with `mods`, then a frame.
fn key_with(rt: &mut Rt, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
}

/// The vertical scroll offset of the messages, and how far they can scroll.
fn list_scroll(rt: &Rt) -> (f64, f64) {
    let (_, y) = rt.scroll_offset_f64("chat-list").expect("the list scrolls");
    let (_, max) = rt.scroll_max_f64("chat-list").expect("the list scrolls");
    (y, max)
}

/// A reply renders as Markdown (decision 5, #16): a heading, emphasis, a list and a code block,
/// read by a screen reader as their text, without the `#`, `**`, `- ` or fences; the reply in
/// progress too, as it streams.
#[test]
fn reply_renders_markdown() {
    let script = reply_of(&MARKDOWN);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Describe the city");

    script.release(2);
    testing::take_reply(&mut rt, &script);
    let streaming = roles_in(&rt, "chat-reply");
    assert!(
        streaming.contains(&("heading".to_owned(), "The city".to_owned())),
        "the streaming reply's heading: {streaming:?}"
    );

    script.release_all();
    testing::take_reply(&mut rt, &script);
    let roles = roles_in(&rt, "chat-message-1");
    assert!(
        roles.contains(&("heading".to_owned(), "The city".to_owned())),
        "{roles:?}"
    );
    let said = text_of(&rt, "chat-message-1");
    for words in ["It is ", "old", "loud", "Ankh", "Morpork", "let river = \"thick\";"] {
        assert!(said.contains(words), "{words:?} isn't in the reply: {said:?}");
    }
    for marker in ["# ", "**", "*loud*", "- Ankh", "```"] {
        assert!(!said.contains(marker), "{marker:?} is drawn: {said:?}");
    }
    // The reader's own message is Markdown too (ook-reader's): a passage's `> ` is a quote.
    assert_eq!(text_of(&rt, "chat-message-0"), "Describe the city");
}

/// An image in a reply draws as its alt text, with nothing fetched and no broken-image glyph:
/// the app gives Rune no pictures (#264).
#[test]
fn a_reply_s_image_is_alt_text() {
    let script = reply_of(&[
        "See the map:\n\n",
        "![A map of the old town](https://example.invalid/map.png)\n",
    ]);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Show me");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    let roles = roles_in(&rt, "chat-message-1");
    assert!(
        roles
            .iter()
            .any(|(role, name)| role == "image" && name == "A map of the old town"),
        "the image's alt text: {roles:?}"
    );
    assert!(
        !text_of(&rt, "chat-message-1").contains("example.invalid"),
        "the image's address is drawn"
    );
    // The alt text alone, at the reply's leading edge: no broken-image glyph before it.
    fn alt_label_x(v: &serde_json::Value) -> Option<f64> {
        if v["role"] == "label" && v["name"] == "A map of the old town" {
            return v["bounds"][0].as_f64();
        }
        v.get("children")?.as_array()?.iter().find_map(alt_label_x)
    }
    let reply = node(&rt, "chat-message-1").expect("the reply");
    let left = reply["bounds"][0].as_f64().unwrap();
    assert_eq!(alt_label_x(&reply), Some(left), "a glyph sits before the alt text");
}

/// **Stop** ends a reply mid-stream and keeps what came as the reply (decision 6): the stream is
/// aborted, Send is back, and the next question sends the partial as history.
#[test]
fn stop_keeps_partial() {
    let (first, second) = (plain(), plain());
    let mut rt = mac_with(keyed(), [first.clone(), second.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    assert!(
        on_screen(&rt, "chat-stop") && !on_screen(&rt, "chat-send"),
        "Send became Stop"
    );
    first.release(2);
    testing::take_reply(&mut rt, &first);

    let stop = centre_of(&rt, "chat-stop");
    click(&mut rt, stop);
    testing::wait_no_reply(&rt);
    first.release_all();
    run_out(&mut rt);
    assert_eq!(first.ended(), 0, "the stream was read to its end");
    assert_eq!(
        testing::chat_messages(&rt),
        [(true, "Which city?".to_owned()), (false, "Ankh-Morpork".to_owned())]
    );
    assert_eq!(reply_shown(&rt), None);
    assert!(
        on_screen(&rt, "chat-send") && !on_screen(&rt, "chat-stop"),
        "Stop became Send"
    );
    assert!(!on_screen(&rt, "chat-error"), "a stop isn't an error");

    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    ask(&mut rt, "And its river?");
    second.release_all();
    testing::take_reply(&mut rt, &second);
    let sent: Vec<_> = second.sent()[0].iter().map(|m| m.text().to_owned()).collect();
    assert_eq!(sent, ["Which city?", "Ankh-Morpork", "And its river?"]);
}

/// A reply that fails before any text shows one short error line in the panel, under the
/// question, never the provider's body; the question stays, to be asked again.
#[test]
fn error_shows_inline() {
    let script = plain().fail_after(0);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release_all();
    testing::wait_no_reply(&rt);
    run_out(&mut rt);
    assert_eq!(text_of(&rt, "chat-error"), "The connection to OpenAI dropped.");
    assert_eq!(testing::chat_messages(&rt), [(true, "Which city?".to_owned())]);
    let ([_, question_y, _, _], _) = rt.presented("chat-message-0").unwrap();
    let ([_, error_y, _, _], _) = rt.presented("chat-error").unwrap();
    assert!(error_y > question_y, "the error is under the question");
}

/// A reply that fails after some text keeps the text as the reply, with the error line under it
/// (decision 6): a dropped connection, and a mid-stream error payload.
#[test]
fn error_after_text_keeps_the_partial() {
    const ERROR: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/error.sse");
    let cases = [
        (
            plain().fail_after(2),
            "Ankh-Morpork",
            "The connection to OpenAI dropped.",
        ),
        (
            Script::events(Provider::OpenAi, ERROR),
            "Ankh-",
            "OpenAI stopped the reply: The server had an error while processing your request. Sorry about that!",
        ),
    ];
    for (script, partial, error) in cases {
        let mut rt = mac_with(keyed(), [script.clone()]);
        open_chat(&mut rt);
        ask(&mut rt, "Which city?");
        script.release_all();
        testing::wait_no_reply(&rt);
        run_out(&mut rt);
        assert_eq!(
            testing::chat_messages(&rt),
            [(true, "Which city?".to_owned()), (false, partial.to_owned())]
        );
        assert_eq!(text_of(&rt, "chat-message-1"), partial);
        assert_eq!(text_of(&rt, "chat-error"), error);
        let ([_, partial_y, _, _], _) = rt.presented("chat-message-1").unwrap();
        let ([_, error_y, _, _], _) = rt.presented("chat-error").unwrap();
        assert!(error_y > partial_y, "the error is under the partial");
    }
}

/// **Reset** (decision 11) clears the chat and keeps the panel open, with "No messages yet." It's
/// off while the chat is empty and while a reply streams.
#[test]
fn reset_clears_the_chat() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    assert!(on_screen(&rt, "chat-empty"), "\"No messages yet.\" on an empty chat");
    assert_eq!(text_of(&rt, "chat-empty"), "No messages yet.");
    let reset = centre_of(&rt, "chat-reset");
    click(&mut rt, reset);
    assert!(testing::chat_open(&rt));

    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    ask(&mut rt, "Which city?");
    assert!(!on_screen(&rt, "chat-empty"));
    script.release(2);
    testing::take_reply(&mut rt, &script);
    click(&mut rt, reset);
    assert_eq!(testing::chat_messages(&rt).len(), 1, "Reset took a streaming chat");
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork"));

    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert_eq!(testing::chat_messages(&rt).len(), 2);
    click(&mut rt, reset);
    assert!(testing::chat_messages(&rt).is_empty(), "Reset cleared the chat");
    assert!(testing::chat_open(&rt), "the panel stays open");
    assert!(on_screen(&rt, "chat-empty"));
    assert!(!on_screen(&rt, "chat-message-0"));
}

/// The composer's Enter rule (ook-reader's `sends` and its three tests, over Rune's key events):
/// Enter sends; Shift+Enter is a newline; the Enter that ends an input method's composition only
/// ends it; and no other key sends. Since Rune `c329937` (rune#7186) the iPhone's soft Return is
/// `Key::Enter` too. Send is off while the draft is blank.
#[test]
fn enter_shift_enter_and_ime() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script]);
    open_chat(&mut rt);
    let plain_mods = Mods::default();
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let send_enabled = |rt: &Rt| node(rt, "chat-send").is_some_and(|n| !n["states"].to_string().contains("disabled"));
    assert!(!send_enabled(&rt), "Send is off with a blank draft");

    // Only Enter sends (`only_enter_sends`).
    key_with(&mut rt, Key::Text("Which city?".to_owned()), plain_mods);
    key_with(&mut rt, Key::Tab, plain_mods);
    assert!(testing::chat_messages(&rt).is_empty(), "a key other than Enter sent");
    assert!(send_enabled(&rt), "Send is on with a draft");
    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    key_with(&mut rt, Key::End, plain_mods);

    // Shift+Enter is a newline (`enter_sends_but_shift_enter_breaks_the_line`).
    key_with(&mut rt, Key::Enter, shift);
    assert!(testing::chat_messages(&rt).is_empty(), "Shift+Enter sent");
    assert_eq!(testing::chat_draft(&rt), "Which city?\n");

    // The Enter that confirms a composition (`enter_that_confirms_an_ime_composition_does_not_send`).
    rt.ime(Ime::Preedit("にほん".to_owned(), Some((9, 9)), Vec::new()));
    rt.frame(0.0);
    key_with(&mut rt, Key::Enter, plain_mods);
    assert!(
        testing::chat_messages(&rt).is_empty(),
        "Enter during a composition sent"
    );
    rt.ime(Ime::Commit("日本".to_owned()));
    rt.frame(0.0);
    assert!(testing::chat_messages(&rt).is_empty(), "the composition's commit sent");
    assert_eq!(testing::chat_draft(&rt), "Which city?\n日本");

    // Enter sends, and the composer is cleared.
    key_with(&mut rt, Key::Enter, plain_mods);
    assert_eq!(
        testing::chat_messages(&rt),
        [(true, "Which city?\n日本".to_owned())],
        "Enter didn't send"
    );
    assert_eq!(testing::chat_draft(&rt), "");
}

/// A long reply streaming into a short panel keeps its end in view (decision 9).
#[test]
fn follows_the_end_while_streaming() {
    let script = long_reply(1600);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count");
    script.release(400);
    for _ in 0..8 {
        script.release(150);
        testing::take_reply(&mut rt, &script);
        let (y, max) = list_scroll(&rt);
        assert!(max > 0.0, "the reply outgrew the list");
        assert!((max - y).abs() < 1.0, "the end is out of view: {y} of {max}");
    }
}

/// A reader who scrolled up stays where they are while the reply streams on (decision 9);
/// scrolling back down to the end follows again.
#[test]
fn scrolling_up_stops_following() {
    let script = long_reply(1600);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count");
    script.release(600);
    testing::take_reply(&mut rt, &script);
    let (x, y) = centre_of(&rt, "chat-list");
    rt.wheel_event(WheelEvent::new(0.0, 200.0).at(x, y));
    run_out(&mut rt);
    let (up, max) = list_scroll(&rt);
    assert!(up < max - 100.0, "the wheel scrolled up: {up} of {max}");

    script.release(300);
    testing::take_reply(&mut rt, &script);
    let (still, longer) = list_scroll(&rt);
    assert!(longer > max, "the reply grew");
    assert!((still - up).abs() < 1.0, "the list followed the reply: {up} → {still}");

    rt.wheel_event(WheelEvent::new(0.0, -100_000.0).at(x, y));
    run_out(&mut rt);
    script.release(300);
    testing::take_reply(&mut rt, &script);
    let (back, end) = list_scroll(&rt);
    assert!(
        (end - back).abs() < 1.0,
        "back at the end, it follows again: {back} of {end}"
    );
}

/// A press on the scrim (the dimmed book) closes the chat and does nothing else: by click and by
/// a finger, in an edge zone, no page turns (rule 1).
#[test]
fn tap_on_scrim_closes_chat_without_turning() {
    for finger in [false, true] {
        let mut rt = mac_with(keyed(), []);
        let before = page(&rt);
        open_chat(&mut rt);
        // The left edge zone of the page, under the scrim.
        if finger {
            tap(&mut rt, (30.0, 300.0));
        } else {
            click(&mut rt, (30.0, 300.0));
        }
        run_out(&mut rt);
        assert!(!testing::chat_open(&rt), "finger {finger}: the scrim closed the chat");
        assert_eq!(page(&rt), before, "finger {finger}: the page turned");
        assert!(!testing::tap_waiting(&rt), "finger {finger}: a turn waits");
    }
}

/// The wheel and the trackpad over the open chat scroll its list, and never turn the page: over
/// the panel, or over the scrim beside it (rule 1).
#[test]
fn wheel_over_chat_scrolls_it_never_turns() {
    let script = long_reply(1200);
    let mut rt = mac_with(keyed(), [script.clone()]);
    let before = page(&rt);
    open_chat(&mut rt);
    ask(&mut rt, "Count");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    let (top, _) = list_scroll(&rt);

    let (x, y) = centre_of(&rt, "chat-list");
    rt.wheel_event(WheelEvent::new(0.0, 120.0).at(x, y));
    run_out(&mut rt);
    let (scrolled, _) = list_scroll(&rt);
    assert!(scrolled < top - 50.0, "the wheel scrolled the list: {top} → {scrolled}");

    for (k, at) in [(x, y), (60.0, 300.0)].into_iter().enumerate() {
        for i in 0..4 {
            rt.wheel_event(
                WheelEvent::new(-60.0, 0.0)
                    .at(at.0, at.1)
                    .time(Some(k as f64 * 10.0 + i as f64 * 0.5)),
            );
            rt.frame(1.0 / 60.0);
        }
    }
    run_out(&mut rt);
    assert_eq!(page(&rt), before, "a sideways wheel turned the page");
    assert!(testing::chat_open(&rt));
}

/// With the chat open the panel holds the keyboard (rule 6): in the composer the turn keys are
/// text and caret moves; after a click in a reply (the focus off the composer) they, Space and
/// Enter do nothing but scroll the list: never a turn, and never Close's press, which would end
/// the chat (#282's review: the modal's fallback focus was Close).
#[test]
fn turn_keys_never_turn_with_chat_open() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    let before = page(&rt);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    let keys = [
        Key::Right,
        Key::Left,
        Key::PageDown,
        Key::PageUp,
        Key::Text(" ".to_owned()),
    ];
    for key in keys {
        press(&mut rt, key);
    }
    assert_eq!(testing::chat_draft(&rt), " ", "Space is a space in the composer");
    assert_eq!(page(&rt), before, "a key turned the page from the composer");

    for key in [
        Key::Right,
        Key::Left,
        Key::PageDown,
        Key::PageUp,
        Key::Down,
        Key::Up,
        Key::Text(" ".to_owned()),
        Key::Enter,
    ] {
        let ([x, y, _, h], _) = rt.presented("chat-message-1").unwrap();
        click(&mut rt, (x + 20.0, y + h / 2.0));
        run_out(&mut rt);
        press(&mut rt, key.clone());
        run_out(&mut rt);
        assert!(
            testing::chat_open(&rt),
            "a click in the reply, then {key:?}, closed the chat"
        );
        assert_ne!(
            rt.presented_focus_key(),
            Some("chat-close"),
            "{key:?}: the focus is on Close"
        );
    }
    assert_eq!(page(&rt), before, "a key turned the page from the panel");
    assert_eq!(testing::chat_messages(&rt).len(), 2, "the chat was lost");
}

/// With the focus on the messages' list (after a click in a reply), Space and PageDown scroll it,
/// as in any scrolling list: the book's window key handler must not take them as turn keys while
/// the chat is open (#282's review round 2), or they'd do nothing at all.
#[test]
fn space_and_page_down_scroll_the_focused_chat_list() {
    for key in [Key::Text(" ".to_owned()), Key::PageDown] {
        let script = long_reply(1600);
        let mut rt = mac_with(keyed(), [script.clone()]);
        let before = page(&rt);
        open_chat(&mut rt);
        ask(&mut rt, "Count");
        script.release_all();
        testing::take_reply(&mut rt, &script);
        // To the start of the reply first, so there's room below, then a click in it.
        let (x, y) = centre_of(&rt, "chat-list");
        rt.wheel_event(WheelEvent::new(0.0, 100_000.0).at(x, y));
        run_out(&mut rt);
        let (at, end) = list_scroll(&rt);
        assert!(end - at > 500.0, "{key:?}: there's room to scroll: {at} of {end}");
        let ([x, y, _, _], _) = rt.presented("chat-message-1").expect("the reply");
        click(&mut rt, (x + 20.0, y + 20.0));
        run_out(&mut rt);
        assert_eq!(
            rt.presented_focus_key(),
            Some("chat-list"),
            "{key:?}: the list isn't focused"
        );
        let (at, _) = list_scroll(&rt);
        press(&mut rt, key.clone());
        run_out(&mut rt);
        let (after, _) = list_scroll(&rt);
        assert!(after > at + 50.0, "{key:?} didn't scroll the list: {at} → {after}");
        assert_eq!(page(&rt), before, "{key:?} turned the page");
        assert!(testing::chat_open(&rt));
    }
}

/// Escape during an input method's composition is the input method's: the chat stays open.
#[test]
fn escape_during_composition_does_not_close_chat() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
    rt.ime(Ime::Preedit("´".to_owned(), Some((2, 2)), Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(testing::chat_open(&rt), "Escape closed the chat mid-composition");

    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!testing::chat_open(&rt), "then Escape closed it");
}

/// Escape mid-reply closes the panel, ends the chat and stops its stream; the keyboard focus goes
/// back to Ask AI, which opened it.
#[test]
fn escape_closes_chat_and_stops_the_reply() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);

    press(&mut rt, Key::Escape);
    assert!(!testing::chat_open(&rt));
    testing::wait_no_reply(&rt);
    script.release_all();
    run_out(&mut rt);
    assert_eq!(script.ended(), 0, "the stream was read to its end");
    assert_eq!(
        rt.presented_focus_key(),
        Some("chrome-ask-ai"),
        "the focus went back to Ask AI"
    );

    open_chat(&mut rt);
    assert!(testing::chat_messages(&rt).is_empty(), "the chat opened empty");
}

/// A finger dragging the panel from `x` by `dx` points over `seconds`, in 10 moves, then lifting.
fn swipe(rt: &mut Rt, (x, y): (f32, f32), dx: f32, seconds: f64) {
    let mut t = 0.0;
    rt.touch(1, TouchPhase::Started, x, y, t);
    rt.frame(1.0 / 120.0);
    for i in 1..=10 {
        t += seconds / 10.0;
        rt.touch(1, TouchPhase::Moved, x + dx * i as f32 / 10.0, y, t);
        rt.frame(seconds / 10.0);
    }
    rt.touch(1, TouchPhase::Ended, x + dx, y, t);
    rt.frame(1.0 / 120.0);
}

/// On the phone a swipe right on the panel closes it, as Close does; a short, slow one springs
/// back and leaves it open, and so does a swipe left. The page under it never turns.
#[test]
fn swipe_right_closes_chat() {
    let script = plain();
    let mut rt = phone_with(keyed(), [script.clone()]);
    let before = page(&rt);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    let (x, _) = centre_of(&rt, "chat-panel");
    let at = (x, 400.0);

    swipe(&mut rt, at, 20.0, 0.5);
    run_out(&mut rt);
    assert!(testing::chat_open(&rt), "a short, slow swipe closed the chat");
    let ([left, _, _, _], _) = rt.presented("chat-panel").unwrap();
    assert!(left.abs() < 0.5, "the panel sprang back: at {left}");

    swipe(&mut rt, at, -120.0, 0.2);
    run_out(&mut rt);
    assert!(testing::chat_open(&rt), "a swipe left closed the chat");

    let composer = centre_of(&rt, "chat-composer");
    tap(&mut rt, composer);
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);
    swipe(&mut rt, at, 120.0, 0.2);
    run_out(&mut rt);
    assert!(!testing::chat_open(&rt), "the swipe right didn't close the chat");
    testing::wait_no_reply(&rt);
    script.release_all();
    run_out(&mut rt);
    assert_eq!(script.ended(), 0, "the reply streamed on");
    assert_eq!(page(&rt), before, "the page turned");
}

/// On the phone the composer sits above the software keyboard, and the messages' end stays in
/// view as it rises (the inset set headless, as UIKit reports it; the real keyboard is the
/// simulator's and the device's).
#[test]
fn composer_stays_above_the_keyboard() {
    let script = long_reply(800);
    let mut rt = phone_with(keyed(), [script.clone()]);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    let composer = centre_of(&rt, "chat-composer");
    tap(&mut rt, composer);
    ask(&mut rt, "Count");
    script.release_all();
    testing::take_reply(&mut rt, &script);

    const KEYBOARD: f32 = 336.0;
    rt.set_keyboard_inset(KEYBOARD);
    run_out(&mut rt);
    let ([_, y, _, h], _) = rt.presented("chat-composer").expect("the composer");
    assert!(
        y + h <= PHONE.1 - KEYBOARD,
        "the keyboard covers the composer: its bottom at {} of {}",
        y + h,
        PHONE.1 - KEYBOARD
    );
    let (at, end) = list_scroll(&rt);
    assert!((end - at).abs() < 1.0, "the end went out of view: {at} of {end}");
}

/// On the phone a sideways swipe over the composer (a finger moving the caret, or just a sloppy
/// swipe there) never closes the chat or drops the draft: the compose row isn't the swipe's, as
/// ook-reader's drawer stopped its swipe on the composer (#282's review).
#[test]
fn swipe_over_the_composer_keeps_the_chat() {
    let mut rt = phone_with(keyed(), []);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    let composer = centre_of(&rt, "chat-composer");
    tap(&mut rt, composer);
    rt.key(KeyEvent {
        key: Key::Text("Which city".to_owned()),
        mods: Mods::default(),
    });
    run_out(&mut rt);
    for at in [composer, centre_of(&rt, "chat-reset")] {
        swipe(&mut rt, (20.0, at.1), 150.0, 0.2);
        run_out(&mut rt);
        assert!(
            testing::chat_open(&rt),
            "a swipe right over the compose row closed the chat"
        );
    }
    assert_eq!(testing::chat_draft(&rt), "Which city", "the draft was dropped");
}

/// On the phone a sideways swipe on a code block wider than the panel scrolls the block, and the
/// panel stays open (Rune's inner scroll takes its own axis before the panel's claim).
#[test]
fn swipe_on_a_wide_code_block_scrolls_it() {
    let script = reply_of(&[
        "```\n",
        "let a_long_line_of_code = [\"wider\", \"than\", \"the\", \"phone\", \"is\", \"wide\", \"by\", \"far\"];\n",
        "```\n",
    ]);
    let mut rt = phone_with(keyed(), [script.clone()]);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    let composer = centre_of(&rt, "chat-composer");
    tap(&mut rt, composer);
    ask(&mut rt, "Some code");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    let code = box_of(&rt, "chat-message-1-text", "code", "");
    let at = ((code[0] + code[2] / 2.0) as f32, (code[1] + code[3] / 2.0) as f32);
    let line =
        "let a_long_line_of_code = [\"wider\", \"than\", \"the\", \"phone\", \"is\", \"wide\", \"by\", \"far\"];";
    let line_x = |rt: &Rt| box_of(rt, "chat-message-1-text", "label", line)[0];
    let start = line_x(&rt);
    // A swipe to the left: the block shows its line's end.
    swipe(&mut rt, at, -150.0, 0.2);
    run_out(&mut rt);
    assert!(testing::chat_open(&rt), "the swipe left closed the chat");
    let scrolled = line_x(&rt);
    assert!(scrolled < start - 50.0, "the block didn't scroll: {start} → {scrolled}");
    // Then right, as a close would be: the block scrolls back, and the panel stays.
    swipe(&mut rt, at, 150.0, 0.2);
    run_out(&mut rt);
    assert!(testing::chat_open(&rt), "the swipe on the code block closed the chat");
    let back = line_x(&rt);
    assert!(
        back > scrolled + 50.0,
        "the block didn't scroll back: {scrolled} → {back}"
    );
}

/// A reply's text is selectable, and ⌘C copies the selection: here a word, by double click.
#[test]
fn copy_from_a_reply() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    // A double click selects a word of the reply.
    let ([x, y, _, h], _) = rt.presented("chat-message-1").unwrap();
    let at = (x + 20.0, y + h / 2.0);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.05);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    let copied = copy(&mut rt).expect("⌘C copied");
    assert!(
        !copied.is_empty() && PLAIN_REPLY.contains(copied.trim()),
        "copied {copied:?}"
    );
}

/// A resize mid-reply re-lays out the panel (to the full width, narrow), and the reply streams on
/// to its end.
#[test]
fn resize_keeps_the_chat() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);

    rt.set_viewport(PHONE, 2.0);
    run_out(&mut rt);
    let ([x, _, w, _], _) = rt.presented("chat-panel").unwrap();
    assert_eq!((x, w), (0.0, PHONE.0), "narrow: the whole width");
    assert_eq!(reply_shown(&rt).as_deref(), Some("Ankh-Morpork"));

    script.release_all();
    testing::take_reply(&mut rt, &script);
    assert_eq!(
        testing::chat_messages(&rt),
        [(true, "Which city?".to_owned()), (false, PLAIN_REPLY.to_owned())]
    );
}

/// Closing the book ends its chat and stops its reply. No input reaches Close past the panel
/// (`the_book_under_the_chat_is_out_of_reach`), so this goes through Close's own handler
/// (`testing::close_book`).
#[test]
fn closing_the_book_ends_the_chat() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);

    testing::close_book(&mut rt);
    settle(&mut rt);
    assert!(rt.state.book().is_none(), "the book closed");
    assert!(!testing::chat_open(&rt));
    testing::wait_no_reply(&rt);
    script.release_all();
    run_out(&mut rt);
    assert_eq!(script.ended(), 0, "the reply streamed on");
}

/// VoiceOver hears "Thinking…" once as the question goes, nothing while the reply streams (the
/// list is no live region), then the settled reply once, as text (decision 10); an error line
/// is announced as it appears.
#[test]
fn settled_reply_is_announced_once() {
    let script = reply_of(&MARKDOWN);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Describe the city");
    assert_eq!(announced(&rt).as_deref(), Some("Thinking…"));
    let thinking = announced_raw(&rt);
    for _ in 0..3 {
        script.release(1);
        testing::take_reply(&mut rt, &script);
        assert_eq!(announced_raw(&rt), thinking, "a piece was announced as it streamed");
    }
    script.release_all();
    testing::take_reply(&mut rt, &script);
    let settled = announced_raw(&rt);
    assert_eq!(
        announced(&rt).as_deref(),
        Some("The city\nIt is old and loud.\nAnkh\nMorpork\nlet river = \"thick\";"),
    );
    run_out(&mut rt);
    assert_eq!(announced_raw(&rt), settled, "the reply was announced again");

    // An error line, as it appears.
    let failing = plain().fail_after(0);
    let mut rt = mac_with(keyed(), [failing.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    failing.release_all();
    testing::wait_no_reply(&rt);
    run_out(&mut rt);
    assert_eq!(announced(&rt).as_deref(), Some("The connection to OpenAI dropped."));
}

/// A settled reply longer than the cap is announced as its first 300 characters and "…", here
/// cut mid-word (Cyrillic, so a byte cut would split a character).
#[test]
fn a_long_reply_s_announcement_is_capped() {
    let long = "Анк-Мор ".repeat(100);
    let said = ook_ui::testing::chat_announcement(&long);
    let count = said.chars().count();
    assert!((250..=301).contains(&count), "{count} characters");
    assert!(said.ends_with("Анк-…"), "cut mid-word: {said:?}");
    assert!(long.starts_with(said.trim_end_matches('…')));
}

/// With the chat open and idle, nothing is drawn: on the Mac with the focus off the composer (a
/// focused field blinks its caret), and on the phone, where the composer isn't focused on open
/// either (no keyboard rising over the book: the compile-time iOS rule, so headless it's the
/// tap that blurs). After a reply, after Stop and after an error, too.
#[test]
fn not_animating_with_the_chat_open_and_idle() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
    blur(&mut rt);
    assert_still_for(&mut rt, 5.0, "Mac, the chat open and empty");

    let mut rt = phone_with(keyed(), []);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    blur(&mut rt);
    assert_still_for(&mut rt, 5.0, "phone, the chat open and empty");

    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release(2);
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    let stop = centre_of(&rt, "chat-stop");
    click(&mut rt, stop);
    blur(&mut rt);
    assert_still_for(&mut rt, 5.0, "after Stop");
}

/// The panel in each theme: the scrim dims the book (darker than its paper, in the theme's ink),
/// the panel is on the paper, and the reader's message sits on a quiet shade of it.
#[test]
fn chat_panel_paints_each_theme() {
    for theme in Theme::ALL {
        let script = plain();
        let mut rt = mac_with(keyed(), [script.clone()]);
        testing::choose_theme(&mut rt, theme);
        settle(&mut rt);
        open_chat(&mut rt);
        ask(&mut rt, "Which city?");
        script.release_all();
        testing::take_reply(&mut rt, &script);
        blur(&mut rt);
        let shot = capture(&mut rt, "book");
        let (paper, ink) = theme.colors();
        let dimmed = pixel(&shot, 2.0, (20.0, 590.0));
        let mixed = |amount: f32| -> [u8; 3] {
            std::array::from_fn(|c| (paper[c] as f32 + (ink[c] as f32 - paper[c] as f32) * amount).round() as u8)
        };
        let near = |a: [u8; 3], b: [u8; 3], by: u8| (0..3).all(|c| a[c].abs_diff(b[c]) <= by);
        assert!(
            near(dimmed, mixed(0.25), 6),
            "{theme:?}: the scrim over the book is {dimmed:?}, not the ink at a quarter over {paper:?}"
        );
        let ([x, y, w, _], _) = rt.presented("chat-panel").unwrap();
        let panel = pixel(&shot, 2.0, (x + w - 4.0, y + 4.0));
        assert!(near(panel, paper, 2), "{theme:?}: the panel's paper is {panel:?}");
        let ([bx, by, _, _], _) = rt.presented("chat-message-0").unwrap();
        let bubble = pixel(&shot, 2.0, (bx + 4.0, by + 4.0));
        assert!(
            near(bubble, mixed(0.1), 3),
            "{theme:?}: the reader's bubble is {bubble:?}"
        );
    }
}

/// The chat panel to a screen reader (decision 10): a dialog labelled "Chat" holding the heading,
/// Close, the messages (each a group, "You" or "Reply"), the composer with its placeholder, Reset
/// and Send, after a reply has settled. The book under it is out of the tree's reach.
#[test]
fn a11y_chat_panel() {
    let script = reply_of(&MARKDOWN);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Describe the city");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    run_out(&mut rt);
    let panel = node(&rt, "chat-panel").expect("the panel's in the tree");
    assert_eq!(panel["role"], "dialog");
    assert_eq!(panel["name"], "Chat");
    let roles = roles_in(&rt, "chat-panel");
    for group in ["You", "Reply"] {
        assert!(
            roles.contains(&("group".to_owned(), group.to_owned())),
            "{group}: {roles:?}"
        );
    }
    ook_testkit::assert_json_golden("crates/ook-ui/tests/golden/a11y/chat_panel.json", &panel);
}

/// The long Markdown reply (`openai/markdown.sse`, ~3,800 words with headings, lists, a quote, a
/// table and a code fence near its end) streamed into the panel on the Mac, a drain at a time:
/// each frame's view build + layout, as `just perf` prints them (#264's "frame's cost while
/// streaming", budget p95 ≤ 8 ms on the device; this is the Mac's reading). Gates nothing.
#[test]
#[ignore = "timing: `just perf`"]
fn chat_frame_long_reply() {
    const MARKDOWN_SSE: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/markdown.sse");
    let script = Script::events(Provider::OpenAi, MARKDOWN_SSE);
    let pieces = script.len();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Explain this passage");
    blur(&mut rt);
    let mut frames = Vec::new();
    // About 7 pieces a drain: 200 pieces/s at 30 drains/s.
    let mut released = 0;
    while released < pieces {
        let n = 7.min(pieces - released);
        script.release(n);
        released += n;
        testing::reply_waits(&rt, &script);
        let start = std::time::Instant::now();
        rt.frame(1.0 / 30.0);
        frames.push(start.elapsed().as_secs_f64() * 1e3);
    }
    testing::take_reply(&mut rt, &script);
    assert_eq!(testing::chat_messages(&rt).len(), 2, "the reply settled");
    frames.sort_by(f64::total_cmp);
    let at = |q: f64| frames[((frames.len() - 1) as f64 * q).round() as usize];
    println!(
        "chat_frame_long_reply: {} frames; median {:.2} ms, p95 {:.2} ms, max {:.2} ms (view + layout + headless draw)",
        frames.len(),
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

/// The chat's PNGs for the PR (#267): the panel wide (800×600 at 2×) and narrow (390×844 at 3×),
/// in each theme, with the long Markdown reply settled, and in Sans at 150 % / 180 % (decision 13). By hand:
/// `OOK_CHAT_SNAPS=DIR cargo test -p ook-ui --test app -- --ignored chat_panel::snap`.
#[test]
#[ignore = "writes PNGs for the PR, by hand"]
fn snap_chat_panel_markdown() {
    const MARKDOWN_SSE: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/markdown.sse");
    let dir = std::path::PathBuf::from(std::env::var("OOK_CHAT_SNAPS").expect("set OOK_CHAT_SNAPS to a folder"));
    let default = ook_core::Typography::default();
    let runs = Theme::ALL
        .into_iter()
        .flat_map(|theme| [("wide", false, theme, default), ("narrow", true, theme, default)])
        // Decision 13: the reader's own type, large and in a non-default face.
        .chain([
            ("wide-sans-150", false, Theme::Day, big_sans()),
            ("narrow-sans-150", true, Theme::Sepia, big_sans()),
        ]);
    for (name, phone, theme, typography) in runs {
        {
            let script = Script::events(Provider::OpenAi, MARKDOWN_SSE);
            let mut rt = if phone {
                phone_with(keyed(), [script.clone()])
            } else {
                mac_with(keyed(), [script.clone()])
            };
            testing::choose_theme(&mut rt, theme);
            testing::choose_typography(&mut rt, typography);
            settle(&mut rt);
            let ask_ai = centre_of(&rt, "chrome-ask-ai");
            tap(&mut rt, ask_ai);
            let composer = centre_of(&rt, "chat-composer");
            tap(&mut rt, composer);
            ask(&mut rt, "Explain this passage");
            script.release_all();
            testing::take_reply(&mut rt, &script);
            blur(&mut rt);
            // Partway up the reply: a table and a code block near its end.
            let (x, y) = centre_of(&rt, "chat-list");
            rt.wheel_event(WheelEvent::new(0.0, 500.0).at(x, y));
            run_out(&mut rt);
            let (width, rgba) = capture(&mut rt, "book");
            let height = rgba.len() / 4 / width;
            ook_testkit::Image::new(width as u32, height as u32, rgba)
                .write_png(&dir.join(format!("chat-{name}-{}.png", ook_core::Choice::slug(theme))))
                .expect("the PNG is written");
        }
    }
}

/// The walk's PNGs (#271): the panel in each state (empty, streaming, settled, failed, missing
/// key), wide (800×600 at 2×) and narrow (390×844 at 3×), in each theme, from the long Markdown
/// reply. By hand: `OOK_CHAT_SNAPS=DIR cargo test -p ook-ui --test app -- --ignored chat_panel::snap`.
#[test]
#[ignore = "writes PNGs for the walk, by hand"]
fn snap_chat_panel_states() {
    const MARKDOWN_SSE: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/markdown.sse");
    let dir = std::path::PathBuf::from(std::env::var("OOK_CHAT_SNAPS").expect("set OOK_CHAT_SNAPS to a folder"));
    for theme in Theme::ALL {
        for (size, phone) in [("wide", false), ("narrow", true)] {
            for state in ["empty", "streaming", "settled", "failed", "missing-key"] {
                let script = match state {
                    "failed" => Script::events(Provider::OpenAi, MARKDOWN_SSE).fail_after(150),
                    _ => Script::events(Provider::OpenAi, MARKDOWN_SSE),
                };
                let store: ook_ui::Secrets = if state == "missing-key" {
                    std::sync::Arc::new(ook_core::secrets::Memory::default())
                } else {
                    keyed()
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
                    "streaming" => {
                        ask(&mut rt, "Explain this passage");
                        script.release(200);
                        testing::take_reply(&mut rt, &script);
                        blur(&mut rt);
                    }
                    "settled" => {
                        ask(&mut rt, "Explain this passage");
                        script.release_all();
                        testing::take_reply(&mut rt, &script);
                        blur(&mut rt);
                        run_out(&mut rt);
                    }
                    "failed" => {
                        ask(&mut rt, "Explain this passage");
                        script.release_all();
                        testing::wait_no_reply(&rt);
                        blur(&mut rt);
                        run_out(&mut rt);
                    }
                    _ => run_out(&mut rt),
                }
                let (width, rgba) = capture(&mut rt, "book");
                let height = rgba.len() / 4 / width;
                ook_testkit::Image::new(width as u32, height as u32, rgba)
                    .write_png(&dir.join(format!("state-{state}-{size}-{}.png", ook_core::Choice::slug(theme))))
                    .expect("the PNG is written");
                if state == "streaming" {
                    // Let the reply end before the runtime goes.
                    script.release_all();
                    testing::wait_no_reply(&rt);
                }
            }
        }
    }
}

/// Every node under the one keyed `key`, depth first: (role, name, [x, y, w, h]).
fn boxes_in(rt: &Rt, key: &str) -> Vec<(String, String, [f64; 4])> {
    fn walk(v: &serde_json::Value, out: &mut Vec<(String, String, [f64; 4])>) {
        let field = |f: &str| v.get(f).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        let b = |i: usize| v["bounds"][i].as_f64().unwrap_or_default();
        out.push((field("role"), field("name"), [b(0), b(1), b(2), b(3)]));
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    if let Some(n) = node(rt, key) {
        walk(&n, &mut out);
    }
    out
}

/// The box of the node under `key` with `role` and `name`.
fn box_of(rt: &Rt, key: &str, role: &str, name: &str) -> [f64; 4] {
    let boxes = boxes_in(rt, key);
    boxes
        .iter()
        .find(|(r, n, _)| r == role && n == name)
        .unwrap_or_else(|| panic!("no {role} {name:?} under {key}: {boxes:?}"))
        .2
}

/// The chat, in `typography`, with the Markdown reply settled and the composer holding a word.
fn chat_in(typography: ook_core::Typography) -> Rt {
    let script = reply_of(&MARKDOWN);
    let mut rt = mac_with(keyed(), [script.clone()]);
    testing::choose_typography(&mut rt, typography);
    settle(&mut rt);
    open_chat(&mut rt);
    ask(&mut rt, "Describe the city");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    rt.key(KeyEvent {
        key: Key::Text("Ankh".to_owned()),
        mods: Mods::default(),
    });
    run_out(&mut rt);
    rt
}

/// The reading settings' (non-default) typography: Sans at 150 %, lines at 180 %.
fn big_sans() -> ook_core::Typography {
    ook_core::Typography {
        font_family: ook_core::FontFamily::Sans,
        font_size: 150,
        line_height: 180,
        ..ook_core::Typography::default()
    }
}

/// The chat reads in the reader's own type (decision 13): a message's lines are the reading size
/// times its line spacing (24 pt × 1.8 at Sans 150 % / 180 %, as the page's), its headings scale
/// from that size (1.3 × for `#`, ook-reader's), and its code stays monospace at 0.9 × the size.
#[test]
fn chat_follows_the_reading_size_and_spacing() {
    let rt = chat_in(big_sans());
    let near = |got: f64, want: f64, what: &str| assert!((got - want).abs() < 0.6, "{what}: {got}, not {want}");
    let [_, _, _, h] = box_of(&rt, "chat-message-0-text", "label", "Describe the city");
    near(h, 24.0 * 1.8, "the reader's message's line");
    let [_, _, _, h] = box_of(&rt, "chat-message-1-text", "label", "It is old and loud.");
    near(h, 24.0 * 1.8, "the reply's line");
    let [_, _, _, h] = box_of(&rt, "chat-message-1-text", "heading", "The city");
    near(h, 24.0 * 1.3 * 1.3, "the heading's line");
    let [_, _, _, h] = box_of(&rt, "chat-message-1-text", "label", "let river = \"thick\";");
    near(h, 24.0 * 0.9 * 1.4, "the code's line");
}

/// The chat reads in the reader's own family (decision 13): the same words draw differently in
/// Sans (Source Sans 3) and Humanist (Fira Sans) at the same size, in the reader's message, the
/// reply and the composer. Rune knows each family by the name `ook_layout::reading_faces` gives it.
#[test]
fn chat_follows_the_reading_family() {
    let measure = |family| {
        let mut rt = chat_in(ook_core::Typography {
            font_family: family,
            ..big_sans()
        });
        let mut drawn = |key: &str| {
            let pixels = rt.capture_subtree_pixels(key).expect("it draws");
            pixels.to_rgba().expect("CPU pixels").2
        };
        let (message, reply, composer) = (drawn("chat-message-0"), drawn("chat-message-1"), drawn("chat-composer"));
        // The faces Rune was given are named as `reading_faces`' list says, the chosen face first.
        let (list, faces) = ook_layout::reading_faces(family);
        let name = list.split(',').next().unwrap().trim();
        assert!(
            rt.add_static_font(faces[0]).iter().any(|n| n == name),
            "{family:?} isn't {name:?} to Rune"
        );
        (message, reply, composer)
    };
    let (sans, humanist) = (
        measure(ook_core::FontFamily::Sans),
        measure(ook_core::FontFamily::Humanist),
    );
    assert_ne!(
        sans.0, humanist.0,
        "the reader's message is in one family whatever the setting"
    );
    assert_ne!(sans.1, humanist.1, "the reply is in one family whatever the setting");
    assert_ne!(
        sans.2, humanist.2,
        "the composer draws its text in one family whatever the setting"
    );
}

/// The composer's text is in the reading size and spacing (decision 13): its two lines are
/// taller at Sans 150 % / 180 % than at the defaults, by two lines' difference.
#[test]
fn composer_follows_the_reading_type() {
    let height = |typography| {
        let rt = chat_in(typography);
        rt.presented("chat-composer").expect("the composer").0[3]
    };
    let (normal, big) = (height(ook_core::Typography::default()), height(big_sans()));
    let lines = 2.0 * (24.0 * 1.8 - 16.0 * 1.4);
    assert!(
        (big - normal - lines).abs() < 1.0,
        "the composer grew {} for {lines}",
        big - normal
    );
}

/// A change in the "Aa" panel shows the next time the chat opens (decision 13).
#[test]
fn a_typography_change_shows_when_the_chat_opens_again() {
    let mut rt = chat_in(ook_core::Typography::default());
    press(&mut rt, Key::Escape);
    testing::choose_typography(&mut rt, big_sans());
    settle(&mut rt);
    open_chat(&mut rt);
    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    ask(&mut rt, "Describe the city");
    run_out(&mut rt);
    let [_, _, _, h] = box_of(&rt, "chat-message-0-text", "label", "Describe the city");
    assert!((h - 24.0 * 1.8).abs() < 0.6, "the reopened chat's line is {h}");
}

/// The chat's chrome stays in the UI face whatever the reading type (decision 13): the title,
/// Close, Reset and Send draw the same, pixel for pixel, at the defaults, at Sans 150 % / 180 %
/// and at Modern 75 % / 100 %.
#[test]
fn the_chat_chrome_keeps_the_ui_face() {
    let chrome = |typography| {
        let mut rt = mac_with(keyed(), []);
        testing::choose_typography(&mut rt, typography);
        settle(&mut rt);
        open_chat(&mut rt);
        rt.key(KeyEvent {
            key: Key::Text("Ankh".to_owned()),
            mods: Mods::default(),
        });
        blur(&mut rt);
        ["chat-title", "chat-close", "chat-reset", "chat-send"].map(|key| {
            let pixels = rt.capture_subtree_pixels(key).expect("it draws");
            pixels.to_rgba().expect("CPU pixels")
        })
    };
    let normal = chrome(ook_core::Typography::default());
    for typography in [
        big_sans(),
        ook_core::Typography {
            font_family: ook_core::FontFamily::Modern,
            font_size: 75,
            line_height: 100,
            ..ook_core::Typography::default()
        },
    ] {
        let other = chrome(typography);
        for (key, (a, b)) in ["the title", "Close", "Reset", "Send"]
            .iter()
            .zip(normal.iter().zip(other.iter()))
        {
            assert!(a == b, "{key} changed with the reading type {typography:?}");
        }
    }
}

/// Under Modern (Charter, which has no Cyrillic), a Ukrainian message is set in Literata, as the
/// page sets the same characters (its stack ends in Literata): the message draws as it does under
/// Old style, Literata itself (#282's review). The user's prompt template is Ukrainian.
#[test]
fn cyrillic_under_modern_is_set_as_the_page_sets_it() {
    let drawn = |family| {
        let mut rt = mac_with(keyed(), []);
        testing::choose_typography(
            &mut rt,
            ook_core::Typography {
                font_family: family,
                ..ook_core::Typography::default()
            },
        );
        settle(&mut rt);
        open_chat(&mut rt);
        // One word: Charter has a space, which the page sets in Charter too.
        ask(&mut rt, "Поясни");
        run_out(&mut rt);
        let pixels = rt.capture_subtree_pixels("chat-message-0").expect("it draws");
        let (w, _, rgba) = pixels.to_rgba().expect("CPU pixels");
        ink(w as usize, &rgba)
    };
    let (modern, literata) = (
        drawn(ook_core::FontFamily::Modern),
        drawn(ook_core::FontFamily::OldStyle),
    );
    assert!(!literata.is_empty(), "nothing drawn");
    assert!(
        modern == literata,
        "the Ukrainian message under Modern isn't in Literata"
    );
}

/// The ink of an RGBA capture `w` pixels wide, cropped to its bounding box: the opaque pixels far
/// darker than the bubble's fill, as rows. Glyphs set alike crop alike wherever the line box put
/// them (its first family's ascent places the baseline).
fn ink(w: usize, rgba: &[u8]) -> Vec<Vec<[u8; 4]>> {
    let px = |x: usize, y: usize| -> [u8; 4] { std::array::from_fn(|c| rgba[(y * w + x) * 4 + c]) };
    let h = rgba.len() / 4 / w;
    // The text's ink is far darker than the bubble's fill (Day: ink on a light shade).
    let fill = px(w / 2, 2);
    let sum = |p: [u8; 4]| p[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
    let inked = |x, y| px(x, y)[3] == 255 && sum(px(x, y)) + 150 < sum(fill);
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| inked(x, y))).collect();
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| inked(x, y))).collect();
    let (Some(&top), Some(&bottom), Some(&left), Some(&right)) = (rows.first(), rows.last(), cols.first(), cols.last())
    else {
        return Vec::new();
    };
    (top..=bottom)
        .map(|y| (left..=right).map(|x| px(x, y)).collect())
        .collect()
}

/// The long Markdown reply (`openai/markdown.sse`) released evenly over 1 s of virtual time, on
/// iOS's host model as `wakes_coalesced_to_30hz` has it (a 120 Hz display drawing a frame only
/// when the app asks: animating, a wake due, or the `Waker` called): ≤ 31 frames, and none of
/// them asks for the next by animating (decision 4: no reveal, no streaming motion; #282's review).
/// Unoptimized its ~30 frames of a 3,800-word document take ~1.1 s (Rune's layout), over the
/// test budget, so `just perf` runs it, in release, where it asserts the same.
#[test]
#[ignore = "over 1 s unoptimized: `just perf` runs it in release"]
fn markdown_reply_draws_at_most_30_frames_a_second() {
    const MARKDOWN_SSE: &[u8] = include_bytes!("../../../ook-ai/tests/transcripts/openai/markdown.sse");
    const VSYNC: f64 = 1.0 / 120.0;
    let script = Script::events(Provider::OpenAi, MARKDOWN_SSE);
    let pieces = script.len();
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Explain this passage");
    blur(&mut rt);
    testing::reply_waits(&rt, &script);

    let start = rt.clock();
    let mut last_frame = start;
    let mut wakes = testing::chat_wakes(&rt);
    let (mut released, mut drawn, mut animating) = (0, 0, 0);
    for vsync in 1..=120 {
        let now = start + vsync as f64 * VSYNC;
        let due = (vsync * pieces / 120).min(pieces);
        if due > released {
            script.release(due - released);
            released = due;
            testing::reply_waits(&rt, &script);
        }
        let woken = testing::chat_wakes(&rt) > wakes;
        let wake_due = rt.wake_deadline().is_some_and(|d| d <= now + 1e-9);
        if woken || wake_due || rt.animating {
            rt.frame(now - last_frame);
            last_frame = now;
            wakes = testing::chat_wakes(&rt);
            drawn += 1;
            animating += usize::from(rt.animating);
        }
    }
    println!("markdown_reply_draws_at_most_30_frames_a_second: {pieces} pieces over 1 s drew {drawn} frames");
    assert!(drawn <= 31, "{pieces} pieces over 1 s drew {drawn} frames");
    assert!(drawn >= 20, "the reply should draw as it streams, drew {drawn}");
    assert_eq!(animating, 0, "{animating} frames asked for the next by animating");
}
