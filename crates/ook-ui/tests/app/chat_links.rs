//! Links in chat replies (#270, spec #264 story 14): a reply's link opens only what
//! `ook_ai::links::safe_href` allows (`http`, `https`, `mailto`, the scheme lowercased; an e-mail
//! autolink as `mailto:`), by a click, a tap or Rune's own Open Link; anything else draws as its
//! text and opens nothing. What's asserted is what the platform is asked to open
//! (`take_url_requests`: headless runs never open anything) and what the tree shows as a link.

use ook_ui::testing::{self, Script, settle};
use rune::TouchPhase;

use crate::chat::{ask, keyed, mac_with, open_chat, phone_with};
use crate::chat_panel::reply_of;
use crate::selection::right_click;
use crate::settings::{Rt, centre_of, click};

/// Opens the chat on the Mac (`phone` false) or the iPhone and asks, with `reply` coming one
/// piece at a time as the test releases it.
fn asked(reply: &[&str], phone: bool) -> (Rt, Script) {
    let script: Script = reply_of(reply);
    let mut rt = if phone {
        phone_with(keyed(), [script.clone()])
    } else {
        mac_with(keyed(), [script.clone()])
    };
    if phone {
        let ask_ai = centre_of(&rt, "chrome-ask-ai");
        tap(&mut rt, ask_ai);
        let composer = centre_of(&rt, "chat-composer");
        tap(&mut rt, composer);
    } else {
        open_chat(&mut rt);
    }
    ask(&mut rt, "Where can I read more?");
    (rt, script)
}

/// [`asked`], with `reply` arrived whole.
fn replied(reply: &[&str], phone: bool) -> Rt {
    let (mut rt, script) = asked(reply, phone);
    script.release_all();
    testing::take_reply(&mut rt, &script);
    settle(&mut rt);
    rt
}

/// The links drawn in the reply, by their destination as Rune keys them.
fn links_in_reply(rt: &Rt) -> Vec<String> {
    links_in(rt, "chat-message-1")
}

/// The links drawn in the message keyed `key` (`chat-reply`: the one streaming in).
fn links_in(rt: &Rt, key: &str) -> Vec<String> {
    let reply = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen")).0;
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "link" && !e.exiting && inside(e.rect, reply))
        .filter_map(|e| e.key)
        .collect()
}

fn inside([x, y, w, h]: [f32; 4], [rx, ry, rw, rh]: [f32; 4]) -> bool {
    x >= rx - 0.5 && y >= ry - 0.5 && x + w <= rx + rw + 0.5 && y + h <= ry + rh + 0.5
}

/// The centre of the link to `dest` in the reply.
fn link(rt: &Rt, dest: &str) -> (f32, f32) {
    rt.find(dest)
        .unwrap_or_else(|| panic!("no link to {dest:?}: {:?}", links_in_reply(rt)))
}

/// The centre of the reply's text element showing exactly `words` (a paragraph of its own).
fn words(rt: &Rt, words: &str) -> (f32, f32) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("no text {words:?} on screen"));
    let [x, y, w, h] = e.rect;
    (x + w * 0.5, y + h * 0.5)
}

/// A point a little inside the start of the text element whose text starts with `start`, on its
/// first line: on the first characters of a link that opens the paragraph.
fn start_of(rt: &Rt, start: &str) -> (f32, f32) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|t| t.trim_start_matches('\u{2066}').starts_with(start))
        })
        .unwrap_or_else(|| panic!("no text starting {start:?} on screen"));
    let [x, y, _, _] = e.rect;
    (x + 12.0, y + 8.0)
}

/// A finger tap, as the iPhone sends it.
fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

/// What the app asked the platform to open since the last call.
fn opened(rt: &mut Rt) -> Vec<String> {
    rt.take_url_requests()
}

/// A reply with a link of each safe kind, one to a paragraph: an inline link with its scheme in
/// capitals, a URL autolink and an e-mail autolink.
const SAFE: [&str; 4] = [
    "[the docs](HTTPS://Docs.example/a)\n\n",
    "<https://x.example/b>\n\n",
    "<me@example.com>\n\n",
    "[r2][b]\n\n[b]: HTTPS://ref.example\n",
];

/// Each safe link opens what `safe_href` makes of it, once: by a click on the Mac and a tap on
/// the iPhone. A reference link opens its definition's destination. The scheme goes lowercased, and the e-mail autolink, which Rune hands over as the
/// bare address (refused by `open_url` as it is), goes as `mailto:`.
#[test]
fn a_safe_reply_link_opens() {
    let cases = [
        ("HTTPS://Docs.example/a", "https://Docs.example/a"),
        ("https://x.example/b", "https://x.example/b"),
        ("me@example.com", "mailto:me@example.com"),
        ("HTTPS://ref.example", "https://ref.example"),
    ];
    for phone in [false, true] {
        let mut rt = replied(&SAFE, phone);
        let platform = if phone { "iPhone" } else { "Mac" };
        for (dest, opens) in cases {
            let at = link(&rt, dest);
            if phone {
                tap(&mut rt, at);
            } else {
                click(&mut rt, at);
            }
            assert_eq!(opened(&mut rt), [opens], "{platform}: {dest}");
        }
        assert!(testing::chat_open(&rt), "{platform}: a link left the chat open");
    }
}

/// Any other link draws as its text, with no link in the tree, and a click on it opens nothing:
/// `javascript:`, `file:`, a relative link, the app's own `ook:` scheme, and a reference link
/// whose definition is `javascript:` (the refusal half of ook-reader's
/// `reference_links_resolve_through_their_definitions`).
#[test]
fn an_unsafe_reply_link_opens_nothing() {
    let mut rt = replied(
        &[
            "[run](javascript:alert(1))\n\n",
            "[passwords](file:///etc/passwd)\n\n",
            "[notes](notes.md)\n\n",
            "[shelf](ook:library)\n\n",
            "[r1][a]\n\n[a]: javascript:x\n",
        ],
        false,
    );
    assert_eq!(links_in_reply(&rt), Vec::<String>::new(), "a refused link is no link");
    for label in ["run", "passwords", "notes", "shelf", "r1"] {
        let at = words(&rt, label);
        click(&mut rt, at);
        assert_eq!(opened(&mut rt), Vec::<String>::new(), "{label}");
    }
    assert!(testing::chat_open(&rt));
}

/// Rune's own link menu (a right-click on a link) is kept: its Open Link runs the reply's link
/// handler, so it opens what `safe_href` makes of the link (the scheme lowercased) and nothing
/// else. A refused link has no Open Link or Copy Link.
#[test]
fn a_reply_link_s_menu_obeys_safe_href() {
    let mut rt = replied(&[SAFE[0], "[run](javascript:alert(1))\n"], false);
    let at = link(&rt, "HTTPS://Docs.example/a");
    right_click(&mut rt, at);
    let menu = rt.popup_menu().expect("the link's menu is open");
    assert!(menu.find("copy-link").is_some(), "no Copy Link in {menu:?}");
    assert!(menu.find("open-link").is_some(), "no Open Link in {menu:?}");
    rt.resolve_popup(Some("open-link")).expect("Open Link picked");
    settle(&mut rt);
    assert_eq!(opened(&mut rt), ["https://Docs.example/a"]);

    let at = words(&rt, "run");
    right_click(&mut rt, at);
    if let Some(menu) = rt.popup_menu() {
        assert!(
            menu.find("open-link").is_none() && menu.find("copy-link").is_none(),
            "a refused link's menu: {menu:?}"
        );
        rt.resolve_popup(None).expect("the menu dismissed");
        settle(&mut rt);
    }
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// A link still streaming in is no link (#270 review): Rune links a bare or half-written address
/// as it stands, so mid-stream `https://exa` would open a different host. While the reply
/// streams its links are text, and a click opens nothing; once it ends, the whole link opens.
#[test]
fn a_link_streaming_in_opens_only_once_the_reply_ends() {
    let (mut rt, script) = asked(&["https://exa", "mple.com/a and more\n"], false);
    script.release(1);
    testing::take_reply(&mut rt, &script);
    assert_eq!(links_in(&rt, "chat-reply"), Vec::<String>::new(), "a link mid-stream");
    let at = start_of(&rt, "https://exa");
    click(&mut rt, at);
    assert_eq!(opened(&mut rt), Vec::<String>::new(), "a click mid-stream");

    script.release_all();
    testing::take_reply(&mut rt, &script);
    settle(&mut rt);
    assert_eq!(links_in_reply(&rt), ["https://example.com/a"]);
    let at = link(&rt, "https://example.com/a");
    click(&mut rt, at);
    assert_eq!(opened(&mut rt), ["https://example.com/a"]);
}

/// A reply kept cut off by Stop draws no links at all, not even a whole one above the cut: its
/// last address may be half of one, and which is can't be told from the text (#270 review).
#[test]
fn a_stopped_partial_draws_no_links() {
    let (mut rt, script) = asked(&["<https://whole.example>\n\n", "https://exa", "mple.com\n"], false);
    script.release(2);
    testing::take_reply(&mut rt, &script);
    let stop = centre_of(&rt, "chat-stop");
    click(&mut rt, stop);
    testing::wait_no_reply(&rt);
    settle(&mut rt);
    assert_eq!(links_in_reply(&rt), Vec::<String>::new(), "links in a stopped partial");
    for start in ["https://whole", "https://exa"] {
        let at = start_of(&rt, start);
        click(&mut rt, at);
        assert_eq!(opened(&mut rt), Vec::<String>::new(), "{start}");
    }
}

/// On the iPhone one tap closes the edit menu and clears the selection in a reply too, and follows no
/// link, as on the page (#417).
#[test]
fn tap_with_edit_menu_up_clears_selection_in_a_reply() {
    let mut rt = replied(&["Baker Street.\n\n", "[the docs](https://docs.example/a)\n\n"], true);
    for on_link in [false, true] {
        let at = words(&rt, "Baker Street.");
        crate::selection::long_press(&mut rt, at);
        assert!(rt.selected_text().is_some(), "nothing selected");
        let to = if on_link {
            link(&rt, "https://docs.example/a")
        } else {
            (at.0, at.1 + 200.0)
        };
        crate::speak::tap_closing_menu(&mut rt, to);
        assert_eq!(rt.selected_text(), None, "on a link: {on_link}");
        assert_eq!(opened(&mut rt), Vec::<String>::new());
        assert!(testing::chat_open(&rt), "the chat closed");
        // Nothing is selected now, so a link is one again.
        let docs = link(&rt, "https://docs.example/a");
        tap(&mut rt, docs);
        assert_eq!(opened(&mut rt), ["https://docs.example/a"], "the next tap");
    }
}

/// A selection that went with what held it clears nothing later (#440): the message it was in (a failed
/// reply's error, gone as the next question is sent), or the whole panel, closed with Escape. The next
/// tap on a link follows it.
#[test]
fn a_tap_follows_a_link_after_the_selection_left() {
    for closed in [false, true] {
        let failed = reply_of(&["Baker Street.\n\n"]).fail_after(1);
        let answer = reply_of(&["[the docs](https://docs.example/a)\n\n"]);
        let mut rt = phone_with(keyed(), [failed.clone(), answer.clone()]);
        let ask_ai = centre_of(&rt, "chrome-ask-ai");
        tap(&mut rt, ask_ai);
        let composer = centre_of(&rt, "chat-composer");
        tap(&mut rt, composer);
        ask(&mut rt, "Where?");
        failed.release_all();
        testing::take_reply(&mut rt, &failed);
        settle(&mut rt);
        let ([x, y, _, h], _) = rt.presented("chat-error").expect("the error");
        crate::selection::long_press(&mut rt, (x + 12.0, y + h / 2.0));
        rt.touch(1, TouchPhase::Ended, x + 12.0, y + h / 2.0, 3.0);
        settle(&mut rt);
        assert!(rt.selected_text().is_some(), "nothing selected");
        rt.resolve_popup(None).expect("the menu dismissed");
        if closed {
            crate::settings::press(&mut rt, rune::Key::Escape);
            settle(&mut rt);
            assert!(!testing::chat_open(&rt), "Escape closed the chat");
            let ask_ai = centre_of(&rt, "chrome-ask-ai");
            tap(&mut rt, ask_ai);
            let composer = centre_of(&rt, "chat-composer");
            tap(&mut rt, composer);
        }
        ask(&mut rt, "And now?");
        answer.release_all();
        testing::take_reply(&mut rt, &answer);
        settle(&mut rt);
        assert_eq!(rt.selected_text(), None, "closed {closed}: the selection stayed");
        let docs = link(&rt, "https://docs.example/a");
        tap(&mut rt, docs);
        assert_eq!(opened(&mut rt), ["https://docs.example/a"], "closed {closed}");
    }
}

/// Open Link in the menu a long press on a reply's link brings up opens it, with other text still
/// selected too: only a tap clears instead (#440).
#[test]
fn open_link_in_the_edit_menu_opens_with_text_selected() {
    let mut rt = replied(&["Baker Street.\n\n", "[the docs](https://docs.example/a)\n\n"], true);
    let (words, link) = (words(&rt, "Baker Street."), link(&rt, "https://docs.example/a"));
    for (at, t) in [(words, 3.0), (link, 9.0)] {
        crate::selection::long_press(&mut rt, at);
        rt.touch(1, TouchPhase::Ended, at.0, at.1, t);
        settle(&mut rt);
    }
    assert!(rt.selected_text().is_some(), "nothing selected");
    rt.resolve_popup(Some("open-link")).expect("Open Link picked");
    settle(&mut rt);
    assert_eq!(opened(&mut rt), ["https://docs.example/a"]);
}
