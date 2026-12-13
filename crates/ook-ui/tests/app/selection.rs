//! Selection and the edge tap's wait (#217, slice 9's tracer bullet): `ook_ui::app` under Rune's
//! headless runtime, on its virtual clock. A double tap or double click selects a word (Rune
//! does), so an edge tap's turn waits for Rune's double-press window first, and a turn of any kind
//! clears the selection. A finger is `touch` on an iPhone-sized runtime at 3×, clicks, keys and the
//! wheel go to a Mac-sized one at 2×; time moves in 120 Hz frames, and the wait is read off the
//! clock, never slept. What's selected is read the way the reader gets it: its copy (⌘C, Rune's
//! `copy_request`).

use ook_ui::Services;
use ook_ui::testing::{self, settle, settle_workers};
use rune::{GesturePhase, Key, KeyEvent, Mods, Runtime, TouchPhase, WheelEvent};

type Rt = Runtime<ook_ui::State>;

const FRAME: f64 = 1.0 / 120.0;
/// An iPhone in portrait, at 3×, and its safe-area insets (top, right, bottom, left).
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

/// The Red-Headed League (spine 3) on an iPhone-sized runtime, settled.
fn phone() -> Rt {
    let mut rt = testing::headless(league(), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// The Red-Headed League on a Mac-sized runtime at 2×, settled.
fn mac() -> Rt {
    let mut rt = testing::headless(league(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

fn league() -> Services {
    Services {
        spine: Some(3),
        ..testing::services()
    }
}

/// The page on screen, by its index in the chapter.
fn current(rt: &Rt) -> usize {
    rt.state.book().unwrap().current()
}

/// The window's clock, in seconds.
fn clock(rt: &mut Rt) -> f64 {
    let mut now = 0.0;
    rt.update_if(|_, tx| {
        now = tx.clock();
        false
    });
    now
}

/// ⌘C, as the Mac sends it: what Rune is asked to copy, if anything. On the phone's runtime too:
/// it reads Rune's selection the way its edit menu's Copy does.
fn copy(rt: &mut Rt) -> Option<String> {
    rt.copy_request = None;
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    rt.copy_request.as_ref().map(|w| w.content().text().to_owned())
}

/// A word of the page on screen whose every char sits in the edge zone (`right`: the right one,
/// else the left), and the window point at the middle of its first char: what a finger or the
/// mouse goes down on. The zone is the outer fifth of the page's width.
fn edge_word(rt: &Rt, right: bool) -> (String, (f32, f32)) {
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let [ox, oy] = testing::page_origin(rt);
    let width = page.width;
    let inside = |x: f32| {
        if right {
            x > width * 0.8 + 2.0
        } else {
            x < width * 0.2 - 2.0
        }
    };
    for (k, (at, c)) in page.text.char_indices().enumerate() {
        if !c.is_alphabetic() || page.text[..at].ends_with(char::is_alphabetic) {
            continue;
        }
        let end = page.text[at..]
            .find(|c: char| !c.is_alphabetic())
            .map_or(page.text.len(), |n| at + n);
        let word = &page.text[at..end];
        let n = word.chars().count();
        let rects = &page.rects[k..k + n];
        if word.len() >= 3 && rects.iter().all(|r| inside(r[0]) && inside(r[0] + r[2])) {
            let [x, y, w, h] = rects[0];
            return (word.to_owned(), (ox + x + w * 0.5, oy + y + h * 0.5));
        }
    }
    panic!(
        "no word wholly in the {} edge zone",
        if right { "right" } else { "left" }
    );
}

/// A finger down and up at `at`, a frame apart, heard by the frame after.
fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, x, y, 0.0);
    rt.frame(FRAME);
}

/// A mouse click at `at`: down, a frame, up, heard by the frame after.
fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

/// `n` frames of 120 Hz.
fn frames(rt: &mut Rt, n: usize) {
    for _ in 0..n {
        rt.frame(FRAME);
    }
}

/// Two quick presses in the right edge zone (on a word) never turn the page, however long after:
/// Rune takes the pair as a double press, a selection, and the first press's turn was waiting for
/// it. A finger's pair and a mouse's; and nothing is left waiting to wake the view.
#[test]
fn double_tap_defers_single_tap() {
    for mouse in [false, true] {
        let mut rt = if mouse { mac() } else { phone() };
        let (_, at) = edge_word(&rt, true);
        let press = if mouse { click } else { tap };
        press(&mut rt, at);
        frames(&mut rt, 12);
        press(&mut rt, at);
        assert_eq!(
            rt.wake_deadline(),
            None,
            "mouse {mouse}: a wake left for the dropped turn"
        );
        frames(&mut rt, 120);
        settle(&mut rt);
        assert_eq!(current(&rt), 0, "mouse {mouse}: a double press turned");
    }
}

/// A double tap selects the word under the finger, as ook-reader's did (#19), in an edge zone as
/// in the centre: Rune's word, with no turn.
#[test]
fn double_tap_selects_word() {
    let mut rt = phone();
    let (word, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    frames(&mut rt, 12);
    tap(&mut rt, at);
    settle(&mut rt);
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some(word.as_str()));
    assert_eq!(current(&rt), 0);
}

/// A double click selects the word under the mouse, in an edge zone: Rune's word, with no turn.
#[test]
fn double_click_selects_word() {
    let mut rt = mac();
    let (word, at) = edge_word(&rt, false);
    click(&mut rt, at);
    click(&mut rt, at);
    settle(&mut rt);
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some(word.as_str()));
    assert_eq!(current(&rt), 0);
}

/// Three quick presses on a word in an edge zone: the second selects the word (a double press),
/// the third is a tap with text selected, which clears it and does nothing else (rule 4 (a)).
/// Never a turn, never a stray selection. A finger and a mouse.
#[test]
fn three_quick_edge_taps_select_then_clear() {
    for mouse in [false, true] {
        let mut rt = if mouse { mac() } else { phone() };
        let (_, at) = edge_word(&rt, true);
        let press = if mouse { click } else { tap };
        for _ in 0..3 {
            press(&mut rt, at);
            frames(&mut rt, 6);
        }
        settle(&mut rt);
        assert_eq!(copy(&mut rt), None, "mouse {mouse}: a selection left");
        assert_eq!(current(&rt), 0, "mouse {mouse}: turned");
    }
}

/// Two quick taps in the edge zone further apart than a double tap's slop (40 pt) are two taps:
/// the second fires the first's turn as it lifts, then waits its own window. Two pages on.
#[test]
fn distant_taps_turn_twice() {
    let mut rt = phone();
    let (_, (x, y)) = edge_word(&rt, true);
    tap(&mut rt, (x, y));
    frames(&mut rt, 6);
    tap(&mut rt, (x, y + 120.0));
    assert_eq!(current(&rt), 1, "the second tap fired the first's turn");
    settle(&mut rt);
    assert_eq!(current(&rt), 2);
    assert_eq!(copy(&mut rt), None);
}

/// A swipe that starts while an edge tap waits turns as a swipe does, the tap's turn first: two
/// pages on, so a fast reader loses no turn (#216 story 13). The tap's turn lands at once and the
/// swipe drags the page it brought from its rest: the page on screen never jumps away from the
/// finger.
#[test]
fn swipe_during_wait_turns_twice() {
    let mut rt = phone();
    let (_, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    frames(&mut rt, 6);
    let (mut x, y) = (300.0, 500.0);
    let now = clock(&mut rt);
    rt.touch(1, TouchPhase::Started, x, y, now);
    rt.frame(FRAME);
    let mut travel = 0.0;
    for k in 1..=8 {
        x -= 15.0;
        let now = clock(&mut rt);
        rt.touch(1, TouchPhase::Moved, x, y, now);
        rt.frame(FRAME);
        let page = rt.state.book().unwrap().spot().unwrap().page;
        let ([left, ..], _) = rt.presented(&format!("page-{page}")).expect("the page on screen");
        if k > 1 {
            travel -= 15.0;
        }
        assert!(
            (left - travel).abs() <= 15.0,
            "move {k}: page {page} drawn at {left}, the finger {travel} pt from its catch"
        );
    }
    assert_eq!(current(&rt), 1, "the swipe fired the tap's turn");
    frames(&mut rt, 6);
    let now = clock(&mut rt);
    rt.touch(1, TouchPhase::Ended, x, y, now);
    settle(&mut rt);
    assert_eq!(current(&rt), 2);
}

/// With text selected, a tap in an edge zone clears it and does nothing else: no turn, and no
/// wait for one (rule 4 (a), fed since #217). A finger after a double tap's word, and a click
/// after a mouse drag's selection.
#[test]
fn edge_tap_with_selection_clears_and_does_not_turn() {
    let mut rt = phone();
    let (word, at) = edge_word(&rt, false);
    tap(&mut rt, at);
    frames(&mut rt, 6);
    tap(&mut rt, at);
    settle(&mut rt);
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some(word.as_str()));
    let (_, other) = edge_word(&rt, true);
    tap(&mut rt, other);
    assert_eq!(rt.wake_deadline(), None, "the clearing tap waits for a turn");
    frames(&mut rt, 120);
    assert_eq!((current(&rt), copy(&mut rt)), (0, None));

    let mut rt = mac();
    let (_, (x, y)) = edge_word(&rt, false);
    rt.pointer_move(x - 4.0, y);
    rt.pointer_down(x - 4.0, y);
    rt.frame(FRAME);
    for k in 1..=10 {
        rt.pointer_move(x - 4.0 + 20.0 * k as f32, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x + 196.0, y);
    settle(&mut rt);
    assert!(copy(&mut rt).is_some_and(|t| t.len() > 5), "the drag selected nothing");
    let (_, other) = edge_word(&rt, true);
    click(&mut rt, other);
    assert_eq!(rt.wake_deadline(), None, "the clearing click waits for a turn");
    frames(&mut rt, 120);
    assert_eq!((current(&rt), copy(&mut rt)), (0, None));
}

/// A mouse drag across the start of the page's text, from the left margin: a selection.
fn drag_select(rt: &mut Rt) {
    let (_, (x, y)) = edge_word(rt, false);
    rt.pointer_move(x - 4.0, y);
    rt.pointer_down(x - 4.0, y);
    rt.frame(FRAME);
    for k in 1..=10 {
        rt.pointer_move(x - 4.0 + 20.0 * k as f32, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x + 196.0, y);
    settle(rt);
    assert!(copy(rt).is_some(), "the drag selected nothing");
}

/// A turn clears the selection, whatever asked for it (#216 decision 3): a turn key and the
/// wheel, here. A selection never stays on a page that slid away.
#[test]
fn turn_clears_selection() {
    let mut rt = mac();
    drag_select(&mut rt);
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!((current(&rt), copy(&mut rt)), (1, None), "a key");

    drag_select(&mut rt);
    rt.wheel_event(WheelEvent::new(-50.0, 0.0).at(400.0, 300.0).phase(GesturePhase::Moved));
    settle(&mut rt);
    assert_eq!((current(&rt), copy(&mut rt)), (2, None), "the wheel");
}

/// Opening the ToC while an edge tap waits drops the tap's turn: the reader went on to the ToC.
/// It never fires, with the ToC open or after it closes.
#[test]
fn opening_toc_drops_held_tap() {
    let mut rt = phone();
    let (_, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    let ([x, y, w, h], _) = rt.presented("chrome-toc").expect("the ToC button");
    tap(&mut rt, (x + w * 0.5, y + h * 0.5));
    assert!(rt.presented("toc-list").is_some(), "the ToC didn't open");
    assert_eq!(rt.wake_deadline(), None, "a wake left for the dropped turn");
    frames(&mut rt, 120);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("toc-list").is_none(), "the ToC didn't close");
    frames(&mut rt, 120);
    assert_eq!(current(&rt), 0);
}

/// Closing the book while an edge tap waits drops the tap's turn, with its wake: by a finger,
/// and by a click, whose press on Close (off the page) doesn't fire the turn first, so the book
/// isn't closed a page on (#226's review).
#[test]
fn closing_book_drops_held_tap() {
    let mut rt = phone();
    let (_, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    assert!(rt.wake_deadline().is_some());
    let ([x, y, w, h], _) = rt.presented("chrome-close").expect("Close");
    tap(&mut rt, (x + w * 0.5, y + h * 0.5));
    assert!(rt.state.book().is_none(), "Close left the book open");
    assert_eq!(rt.wake_deadline(), None, "a wake left for the closed book's turn");

    let mut rt = mac();
    let (_, at) = edge_word(&rt, true);
    click(&mut rt, at);
    let ([x, y, w, h], _) = rt.presented("chrome-close").expect("Close");
    let close = (x + w * 0.5, y + h * 0.5);
    rt.pointer_move(close.0, close.1);
    rt.pointer_down(close.0, close.1);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 0, "the press on Close fired the click's turn");
    rt.pointer_up(close.0, close.1);
    rt.frame(FRAME);
    assert!(rt.state.book().is_none(), "Close left the book open");
    assert_eq!(rt.wake_deadline(), None, "a wake left for the closed book's turn");
}

/// With text selected, a double tap or double click on an edge word selects that word and never
/// turns (#226's review): the first press clears the selection, and Rune counts it all the same,
/// so the second is its double press. A finger after a selection made in code (as caret browsing
/// makes one), a mouse after a drag's.
#[test]
fn double_click_with_selection_selects_word() {
    for mouse in [false, true] {
        let mut rt = if mouse { mac() } else { phone() };
        if mouse {
            drag_select(&mut rt);
        } else {
            rt.update(|_, tx| tx.select_text("text-0-0", 0..30));
            settle(&mut rt);
            assert!(copy(&mut rt).is_some(), "nothing selected");
        }
        let (word, at) = edge_word(&rt, true);
        let press = if mouse { click } else { tap };
        press(&mut rt, at);
        frames(&mut rt, 12);
        press(&mut rt, at);
        frames(&mut rt, 120);
        settle(&mut rt);
        assert_eq!(current(&rt), 0, "mouse {mouse}: turned");
        assert_eq!(
            copy(&mut rt).as_deref().map(str::trim_end),
            Some(word.as_str()),
            "mouse {mouse}"
        );
    }
}

/// Nothing draws while an edge tap waits: no frame is animating and the only thing asked of the
/// host is the wake at the window's end. The turn comes in the frame that wake brings, slides,
/// and then nothing is asked for again.
#[test]
fn not_animating_while_a_tap_waits() {
    let mut rt = phone();
    let (_, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    let deadline = rt.wake_deadline().expect("the wait's wake");
    while clock(&mut rt) + FRAME < deadline {
        assert!(!rt.animating, "a frame drawn during the wait");
        assert_eq!(rt.wake_deadline(), Some(deadline));
        assert_eq!(current(&rt), 0, "turned before the window ended");
        rt.frame(FRAME);
    }
    rt.frame(FRAME);
    assert_eq!(current(&rt), 1, "no turn at the wake");
    settle(&mut rt);
    for frame in 0..60 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "frame {frame} after the slide"
        );
    }
}

/// The wait is Rune's double-press window, from where Rune counts it: a finger's lift plus
/// `Runtime::double_click_interval` (0.5 s headless, as on the iPhone). A second tap lifting a
/// frame inside it is Rune's double tap (it selects the word) and turns nothing; the wake is at
/// the window's end, and the turn comes in its frame.
#[test]
fn wait_matches_runes_double_click_interval() {
    let mut rt = phone();
    let interval = rt.double_click_interval;
    let (word, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    // `tap`'s last frame heard the lift.
    let lifted = clock(&mut rt);
    assert!((rt.wake_deadline().expect("a wake") - (lifted + interval)).abs() < 1e-9);
    // The second lift is heard a frame before the window's end: its press two frames before.
    let window = (interval / FRAME).round() as usize;
    frames(&mut rt, window - 3);
    rt.touch(1, TouchPhase::Started, at.0, at.1, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, at.0, at.1, 0.0);
    rt.frame(FRAME);
    settle(&mut rt);
    assert_eq!(current(&rt), 0, "turned and selected");
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some(word.as_str()));

    // The outside edge: the first tap's turn comes in the frame the window ends, before a second
    // tap at the same spot lifts, which is then a first tap of its own on the next page, and waits.
    let mut rt = phone();
    let (_, at) = edge_word(&rt, true);
    tap(&mut rt, at);
    frames(&mut rt, window - 1);
    assert_eq!(current(&rt), 0, "turned inside the window");
    rt.touch(1, TouchPhase::Started, at.0, at.1, 0.0);
    // The frame at the window's end (a second one if the clock's sum falls a hair short of it).
    rt.frame(FRAME);
    if current(&rt) == 0 {
        rt.frame(FRAME);
    }
    assert_eq!(current(&rt), 1, "no turn at the window's end");
    rt.touch(1, TouchPhase::Ended, at.0, at.1, 0.0);
    rt.frame(FRAME);
    assert!(testing::tap_waiting(&rt), "the second tap is no first tap of its own");
    settle(&mut rt);
    assert_eq!(current(&rt), 2);
}

/// **Rune gap (#217):** the arbiter's window is Rune's default (0.5 s), not the interval Rune
/// counts by: Rune gives the app no reader of `Runtime::double_click_interval` (the issue drafted
/// on #217, `Cx::double_click_interval`). On a Mac whose double-click speed is slower than the
/// default, a second click 0.6 s after the first is Rune's double click, but the first click's
/// turn has fired by then. Passes once `lib.rs`'s `DOUBLE_PRESS` reads Rune's value.
#[test]
#[ignore = "rune gap: no Cx/Tx reader of the double-click interval (drafted on #217)"]
fn rune_gap_wait_follows_a_changed_double_click_interval() {
    let mut rt = mac();
    rt.double_click_interval = 0.8;
    let (word, at) = edge_word(&rt, true);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(FRAME);
    rt.pointer_up(at.0, at.1);
    // The frame that heard the press.
    let down = clock(&mut rt);
    rt.frame(FRAME);
    assert!((rt.wake_deadline().expect("a wake") - (down + 0.8)).abs() < 1e-9);
    while clock(&mut rt) < down + 0.6 {
        rt.frame(FRAME);
    }
    click(&mut rt, at);
    settle_workers(&mut rt);
    settle(&mut rt);
    assert_eq!(current(&rt), 0, "turned");
    assert_eq!(copy(&mut rt).as_deref().map(str::trim_end), Some(word.as_str()));
}
