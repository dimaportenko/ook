//! Where the focus ring shows (#351): on the Mac only once the keys move the focus, as CSS
//! `:focus-visible` (not for focus the app hands a control as something opens or closes, and not
//! after a press); on iOS (iPhone, iPad) never, a hardware keyboard's Tab included. Read from
//! the pixels round the focused control: the ring's 2 pt of accent, 3 pt out.

use ook_core::Theme;
use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::Key;

use crate::paper_and_glass::{
    MAC, PHONE, Rt, Shot, assert_cancel_ring, centre, click, key, library, open_dialog, rect, ring_along,
    tab_round_to_cancel, tap,
};
use crate::theme::capture;

/// The accent's coverage, in device pixels, on the ray straight out from the middle of `key`'s
/// top edge (`up`) or its bottom edge: about 2 pt's worth where its ring is drawn, none where not.
fn ring_width(rt: &Rt, shot: &Shot, scale: f32, key: &str, up: bool) -> f32 {
    let [x, y, w, h] = rect(rt, key);
    let (edge, dir) = if up {
        ((x + w * 0.5, y), (0.0, -1.0))
    } else {
        ((x + w * 0.5, y + h), (0.0, 1.0))
    };
    ring_along(shot, scale, edge, dir, Theme::Day.accent()).0
}

fn assert_no_ring(rt: &Rt, shot: &Shot, scale: f32, key: &str, up: bool, case: &str) {
    let width = ring_width(rt, shot, scale, key, up);
    // A ring is 2 pt of accent (6 px at 3×); a quarter of that is the backdrop's own drift.
    assert!(
        width < scale * 0.5,
        "{case}: a ring round {key} ({width:.2} px of accent)"
    );
}

/// The Mac: the delete dialog opens from a click with Cancel focused and no ring; Tab round its
/// two pills shows Cancel's ring, 2 pt with a 3 pt gap; a click on its message, which
/// moves no focus, hides the ring again.
#[test]
fn delete_dialog_rings_only_after_tab_on_the_mac() {
    let (library, ids) = library(2, None);
    let mut rt = crate::paper_and_glass::runtime(&library, (MAC, 2.0));
    open_dialog(&mut rt, click, ids[0]);
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"));
    let shot = capture(&mut rt, "library");
    assert_no_ring(&rt, &shot, 2.0, "delete-cancel", true, "opened by a click");

    tab_round_to_cancel(&mut rt);
    let shot = capture(&mut rt, "library");
    assert_cancel_ring(&rt, &shot, 2.0, Theme::Day, "after Tab");

    let message = centre(&rt, "delete-message");
    click(&mut rt, message);
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"), "a click on the words");
    let shot = capture(&mut rt, "library");
    assert_no_ring(&rt, &shot, 2.0, "delete-cancel", true, "after a click");

    // Cancel by a click hands the focus back to the trash, with no ring round its disc (30 pt,
    // centred in the 44 pt target): read leftward, as `the_trash_button_s_ring_is_2pt_…` does.
    let cancel = centre(&rt, "delete-cancel");
    click(&mut rt, cancel);
    let trash = format!("delete-{}", ids[0]);
    assert_eq!(
        rt.presented_focus_key(),
        Some(trash.as_str()),
        "focus back on the trash"
    );
    let shot = capture(&mut rt, "library");
    let (cx, cy) = centre(&rt, &trash);
    let (width, _) = ring_along(&shot, 2.0, (cx - 15.0, cy), (-1.0, 0.0), Theme::Day.accent());
    assert!(width < 1.0, "a ring round the trash's disc ({width:.2} px of accent)");
}

/// Tab until `target` has the focus (at most 8 stops).
fn tab_to(rt: &mut Rt, target: &str) {
    for _ in 0..8 {
        if rt.presented_focus_key() == Some(target) {
            return;
        }
        key(rt, Key::Tab);
    }
    assert_eq!(rt.presented_focus_key(), Some(target), "Tab never reached {target}");
}

/// The Mac: the ToC, Aa and the chat, opened by a click and closed with Escape, hand the focus
/// back to their buttons with no ring (the chat opens on its composer with none:
/// `chat_look::the_composer_takes_the_study_s_shape`). Tab onto the chat's message list, which
/// has no ring of its own, draws Rune's default ring in the accent, 2 pt, not AppKit's blue; and
/// Escape from there hands Ask AI the focus with its ring, as the keys were moving it.
#[test]
fn toc_aa_and_the_chat_take_focus_with_no_ring_on_the_mac() {
    let mut rt = crate::chat::mac_with(crate::chat::keyed(), []);
    for opener in ["chrome-toc", "chrome-settings"] {
        let at = centre(&rt, opener);
        click(&mut rt, at);
        key(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some(opener), "focus back on {opener}");
        let shot = capture(&mut rt, "book");
        assert_no_ring(&rt, &shot, 2.0, opener, false, "closed");
    }
    crate::chat::open_chat(&mut rt);
    key(&mut rt, Key::Escape);
    assert_eq!(rt.presented_focus_key(), Some("chrome-ask-ai"), "focus back on Ask AI");
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 2.0, "chrome-ask-ai", false, "the chat closed");

    crate::chat::open_chat(&mut rt);
    tab_to(&mut rt, "chat-list");
    let shot = capture(&mut rt, "book");
    let width = ring_width(&rt, &shot, 2.0, "chat-list", true);
    assert!(
        (width - 4.0).abs() <= 1.0,
        "the list's ring in the accent is {width:.2} px"
    );
    key(&mut rt, Key::Escape);
    assert_eq!(rt.presented_focus_key(), Some("chrome-ask-ai"), "focus back on Ask AI");
    let shot = capture(&mut rt, "book");
    let width = ring_width(&rt, &shot, 2.0, "chrome-ask-ai", false);
    assert!(
        (width - 4.0).abs() <= 1.0,
        "Ask AI's ring after the keys is {width:.2} px"
    );
}

/// A store that answers before the chat's modal moves the focus (#353): the answer lands in the
/// `poll` of Ask AI's own frame, while the focus is still on Aa's button, where Escape left it.
/// The Mac's composer takes the focus all the same, with no ring (the app put it there, #351), and
/// typing goes into it; and again when the chat opens a second time. iOS's doesn't take it (the
/// keyboard doesn't rise): the picker has it.
#[test]
fn the_composer_takes_the_focus_when_the_store_answers_first() {
    let mut rt = crate::chat::mac_with(crate::chat::keyed(), []);
    let aa = centre(&rt, "chrome-settings");
    click(&mut rt, aa);
    key(&mut rt, Key::Escape);
    assert_eq!(rt.presented_focus_key(), Some("chrome-settings"), "Escape from Aa");
    testing::store_answers_at_once(&mut rt);
    let ask = centre(&rt, "chrome-ask-ai");
    click(&mut rt, ask);
    assert!(
        crate::chat::composer_focused(&rt),
        "the Mac's focus is on {:?}",
        rt.presented_focus_key()
    );
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 2.0, "chat-composer", true, "the composer, answered first");
    rt.key(rune::KeyEvent {
        key: Key::Text("Which city?".to_owned()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(testing::chat_draft(&rt), "Which city?", "typed into the composer");
    // Closed and opened again: the composer had the focus last time, and takes it again.
    key(&mut rt, Key::Escape);
    click(&mut rt, ask);
    assert!(
        crate::chat::composer_focused(&rt),
        "opened again, the focus is on {:?}",
        rt.presented_focus_key()
    );

    let services = testing::with_secrets(testing::services(), crate::chat::keyed());
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ios: true,
            ..services
        },
        PHONE,
        3.0,
    );
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    testing::store_answers_at_once(&mut rt);
    let ask = centre(&rt, "chrome-ask-ai");
    tap(&mut rt, ask);
    settle(&mut rt);
    assert_eq!(
        rt.presented_focus_key(),
        Some("chat-model-trigger"),
        "iOS's focus, answered first"
    );
}

/// iOS (#351, the user's call): no ring on any control, a hardware keyboard's Tab included, on
/// an iPhone at 3×: the chrome's Close (rune-kit's ring) and the chat's message list (Rune's
/// default ring) after Tab, then the delete dialog's pills (the app's own) from a tap and after
/// Tab. The book is the first iOS runtime on the thread, so its kit is built before anything
/// else could have set iOS's rings off; a Mac runtime made before it and first drawn at the end
/// still rings Add after Tab.
#[test]
fn ios_draws_no_ring_even_after_a_tab() {
    // A Mac runtime on the same thread keeps its rings: each view draws for its own host. Made
    // first (its `State` before the iOS ones'), drawn first at the end, after them.
    let (mac_library, _) = library(1, None);
    let mut mac = testing::headless(mac_library.services(), MAC, 2.0);
    let services = testing::with_secrets(testing::services(), crate::chat::keyed());
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ios: true,
            ..services
        },
        PHONE,
        3.0,
    );
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    key(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("chrome-close"));
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 3.0, "chrome-close", false, "Close after Tab");
    // The chat's message list has no ring of its own: Rune's default one, cleared.
    let ask = centre(&rt, "chrome-ask-ai");
    tap(&mut rt, ask);
    settle(&mut rt);
    // The composer doesn't take the focus on iOS, so the keyboard doesn't rise (`Services::ios`).
    assert_eq!(
        rt.presented_focus_key(),
        Some("chat-model-trigger"),
        "the chat's focus on iOS"
    );
    tab_to(&mut rt, "chat-list");
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 3.0, "chat-list", true, "the chat's list after Tab");

    let (library, ids) = library(2, None);
    let mut rt = testing::headless(
        Services {
            ios: true,
            ..library.services()
        },
        PHONE,
        3.0,
    );
    rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    open_dialog(&mut rt, tap, ids[0]);
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"));
    let shot = capture(&mut rt, "library");
    assert_no_ring(&rt, &shot, 3.0, "delete-cancel", true, "opened by a tap");
    key(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("delete-confirm"), "Tab moves the focus");
    let shot = capture(&mut rt, "library");
    assert_no_ring(&rt, &shot, 3.0, "delete-confirm", true, "after Tab");

    settle(&mut mac);
    key(&mut mac, Key::Tab);
    assert_eq!(mac.presented_focus_key(), Some("library-add"));
    let shot = capture(&mut mac, "library");
    let width = ring_width(&mac, &shot, 2.0, "library-add", false);
    assert!(
        (width - 4.0).abs() <= 1.0,
        "the Mac's Add after Tab: {width:.2} px of ring"
    );
}
