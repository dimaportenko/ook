//! Selection and the edge tap's wait (#217, slice 9's tracer bullet): `ook_ui::app` under Rune's
//! headless runtime, on its virtual clock. A double tap or double click selects a word (Rune
//! does), so an edge tap's turn waits for Rune's double-press window first, and a turn of any kind
//! clears the selection. A finger is `touch` on an iPhone-sized runtime at 3×, clicks, keys and the
//! wheel go to a Mac-sized one at 2×; time moves in 120 Hz frames, and the wait is read off the
//! clock, never slept. What's selected is read the way the reader gets it: its copy (⌘C, Rune's
//! `copy_request`).

use ook_core::{Position, TextAnchor};
use ook_ui::Services;
use ook_ui::testing::{self, settle, settle_workers};
use rune::{GesturePhase, Key, KeyEvent, Mods, PopupEntry, Runtime, TouchPhase, WheelEvent};

use crate::settings::{centre_of, open_panel, tap as panel_tap};

type Rt = Runtime<ook_ui::State>;

const FRAME: f64 = 1.0 / 120.0;
/// An iPhone in portrait, at 3×, and its safe-area insets (top, right, bottom, left).
pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
pub(crate) const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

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

pub(crate) fn league() -> Services {
    Services {
        spine: Some(3),
        ..testing::services()
    }
}

/// The page on screen, by its index in the chapter.
pub(crate) fn current(rt: &Rt) -> usize {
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
pub(crate) fn copy(rt: &mut Rt) -> Option<String> {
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
pub(crate) fn edge_word(rt: &Rt, right: bool) -> (String, (f32, f32)) {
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
pub(crate) fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, x, y, 0.0);
    rt.frame(FRAME);
}

/// A mouse click at `at`: down, a frame, up, heard by the frame after.
pub(crate) fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

/// `n` frames of 120 Hz.
pub(crate) fn frames(rt: &mut Rt, n: usize) {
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

/// The arbiter waits as long as Rune counts a double press by (#217): on a Mac whose double-click
/// speed is slower than the default, a second click 0.6 s after the first is Rune's double click,
/// so the first click's turn is still held and the word is selected, not turned past. Rune's
/// interval reaches the arbiter through `Tx::double_click_interval` (anomalyco/rune#6859).
#[test]
fn wait_follows_a_changed_double_click_interval() {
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

// The selection as an anchor range (#219, ADR-0003's addendum).

/// The selection's anchor range, read the way a caller (slice 11's Ask AI) does: Rune's
/// `Tx::text_selection` through `Book::selection_range`.
fn range(rt: &mut Rt) -> Option<(Position, Position)> {
    let mut range = None;
    rt.update_if(|s, tx| {
        range = s
            .book()
            .zip(tx.text_selection())
            .and_then(|(book, selection)| book.selection_range(selection));
        false
    });
    range
}

fn at(spine_index: usize, path: &[u32], offset: usize) -> Position {
    Position {
        spine_index,
        anchor: TextAnchor {
            path: path.to_vec(),
            offset,
        },
    }
}

/// The window point at the middle of char `at` (a byte of the page on screen's text).
pub(crate) fn char_centre(rt: &Rt, at: usize) -> (f32, f32) {
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let [x, y, w, h] = page.rects[page.text[..at].chars().count()];
    let [ox, oy] = testing::page_origin(rt);
    (ox + x + w * 0.5, oy + y + h * 0.5)
}

/// A mouse drag from `from` to `to` (a hair left of `from`'s first char to a hair right of the
/// last char of `to`'s word on the page on screen), as the reader drags: a selection.
pub(crate) fn drag_words(rt: &mut Rt, from: &str, to: &str) {
    let book = rt.state.book().unwrap();
    let text = book.pages()[book.current()].text.clone();
    let start = text.find(from).unwrap_or_else(|| panic!("{from:?} on the page"));
    let end = start + text[start..].find(to).unwrap_or_else(|| panic!("{to:?} after it")) + to.len() - 1;
    let ((x0, y0), (x1, y1)) = (char_centre(rt, start), char_centre(rt, end));
    rt.pointer_move(x0 - 3.0, y0);
    rt.pointer_down(x0 - 3.0, y0);
    rt.frame(FRAME);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(x0 - 3.0 + (x1 + 3.0 - x0 + 3.0) * t, y0 + (y1 - y0) * t);
        rt.frame(FRAME);
    }
    rt.pointer_up(x1 + 3.0, y1);
    settle(rt);
}

/// A drag from "Holmes pulled" in The Red-Headed League's first paragraph to the "Very much" of
/// a later one is the range from the `H` to one past the `h`: source offsets in their elements,
/// end exclusive. The numbers are the page snapshot's (`pages__red_headed_league`, a layout with
/// other breaks), which gives each line's source range: `0/1:201..270 apology for my intrusion, I
/// was about to withdraw when Holmes pulled` puts the `H` at 201 + 55, and `0/4:1..26 “So I am.
/// Very much so.”` puts the `h` at 1 + 18 (chars, not bytes), one past it at 20.
#[test]
fn selection_maps_to_anchor_range() {
    let mut rt = mac();
    assert_eq!(range(&mut rt), None, "nothing is selected");
    drag_words(&mut rt, "Holmes pulled", "Very much");
    assert_eq!(range(&mut rt), Some((at(3, &[0, 1], 256), at(3, &[0, 4], 20))));
}

/// The same words are the same range under another layout (ADR-0003: an anchor is the source's,
/// not the layout's): selected at 100 %, then at 125 % with the line breaks falling elsewhere.
#[test]
fn selection_range_survives_relayout() {
    let mut rt = crate::settings::league(testing::services());
    drag_words(&mut rt, "Sherlock", "autumn");
    let (before, copied) = (range(&mut rt), copy(&mut rt));
    assert_eq!(copied.as_deref(), Some("Sherlock Holmes, one day in the autumn"));
    let lines = rt.state.book().unwrap().pages()[0].lines().count();

    open_panel(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    panel_tap(&mut rt, up);
    assert_eq!(rt.state.settings().typography.font_size, 125);
    let book = rt.state.book().unwrap();
    assert!(book.pages()[book.current()].lines().count() != lines, "the lines moved");
    // The change cleared the selection (its text moved): select the same words again.
    assert_eq!(range(&mut rt), None);
    // Close the panel's scrim out of the way, then drag.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    drag_words(&mut rt, "Sherlock", "autumn");
    assert_eq!(copy(&mut rt), copied, "the same words");
    assert_eq!(range(&mut rt), before, "the same range");
    assert!(before.is_some());
}

/// A selection stays on one page, and a turn clears it. A drag that runs off the page to the
/// right (where the next page waits, mounted) still ends on its own page; a selection that Rune
/// puts on a neighbouring page (`select_text`, which a drag can't do) isn't a range of the page
/// on screen; and after a turn there is no range.
#[test]
fn selection_does_not_cross_page() {
    let mut rt = mac();
    let book = rt.state.book().unwrap();
    assert!(
        book.mounted().iter().any(|s| s.page == 1),
        "the next page is mounted beside this one"
    );
    let page = book.pages()[0].clone();
    let from = page.text.find("Holmes pulled").unwrap();
    let (x0, y0) = char_centre(&rt, from);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(FRAME);
    // Down and out past the right edge, the window's and the page's.
    for k in 1..=10 {
        rt.pointer_move(x0 + (1_200.0 - x0) * k as f32 / 10.0, y0 + 400.0 * k as f32 / 10.0);
        rt.frame(FRAME);
    }
    rt.pointer_up(1_200.0, y0 + 400.0);
    settle(&mut rt);
    let (start, end) = range(&mut rt).expect("a selection");
    let book = rt.state.book().unwrap();
    let chapter = book.pages_of(3);
    assert!(chapter.len() > 1);
    // Every char it covers is on page 0: its last char's source is on the first page's last line.
    let last = &page.segments.iter().rev().find(|s| !s.text.is_empty()).unwrap();
    assert_eq!((start.spine_index, end.spine_index), (3, 3));
    assert!(
        *last.path == *end.anchor.path && end.anchor.offset <= last.source.end,
        "{start:?} to {end:?} runs past page 0's last line {:?}",
        last.source
    );

    // Rune's selection of a neighbour's text isn't this page's range.
    rt.update(|_, tx| tx.select_text("text-1-0", 0..6));
    rt.frame(FRAME);
    let mut selected = None;
    rt.update_if(|_, tx| {
        selected = tx.text_selection().map(|s| s.text().to_owned());
        false
    });
    assert!(selected.is_some(), "the neighbour's text is selected");
    assert_eq!(range(&mut rt), None, "not a range of the page on screen");

    // A turn clears the selection, and with it the range.
    drag_select(&mut rt);
    assert!(range(&mut rt).is_some());
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!((current(&rt), range(&mut rt)), (1, None));
}

// The selection menu (#222, #179).

/// A right-click at `at`, as the Mac sends it: the secondary button down and up, heard by the
/// frame after. Rune opens the selectable text's menu on it.
pub(crate) fn right_click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.frame(FRAME);
    rt.secondary_up(x, y);
    rt.frame(FRAME);
}

/// A finger held on `at` for Rune's long press (0.5 s), then lifted: the word under it selected
/// and, on the iPhone, the edit menu up.
pub(crate) fn long_press(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    frames(rt, 72);
    rt.touch(1, TouchPhase::Ended, x, y, 0.0);
    rt.frame(FRAME);
}

/// The open menu's Copy, picked: what Rune is asked to copy. Panics with the menu's items if it
/// has no enabled Copy.
fn pick_copy(rt: &mut Rt) -> Option<String> {
    let menu = rt.popup_menu().expect("a menu is open");
    let copy = menu.find("copy").unwrap_or_else(|| panic!("no Copy in {menu:?}"));
    assert!(copy.is_enabled(), "Copy is disabled");
    rt.copy_request = None;
    rt.resolve_popup(Some("copy")).expect("Copy picked");
    rt.frame(FRAME);
    rt.copy_request.as_ref().map(|w| w.content().text().to_owned())
}

/// The page on screen's text.
pub(crate) fn page_text(rt: &Rt) -> &str {
    let book = rt.state.book().unwrap();
    &book.pages()[book.current()].text
}

/// The selection menu offers Copy, and its Copy is ⌘C's: the book's text, no line wraps (#216's
/// `copy_omits_soft_breaks`; `drag_selection_across_blocks_reads_source_text` pins it against the
/// source). Rune builds the menu and its Copy; the page adds its items through
/// `El::selection_menu`, not `on_secondary_press`, which would replace the menu, and on the iPhone
/// the long press's word pick and edit menu too. The Mac's right-click inside a selection across
/// wraps and paragraphs; the iPhone's long press on a word, then its edit menu.
#[test]
fn selection_menu_offers_copy() {
    let mut rt = mac();
    drag_words(&mut rt, "Holmes pulled", "Very much");
    let keyed = copy(&mut rt).expect("⌘C copies the selection");
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let (from, to) = (
        page.text.find("Holmes pulled").unwrap(),
        page.text.find("Very much").unwrap(),
    );
    assert!(
        page.soft_breaks.iter().any(|&b| (from..to).contains(&b)),
        "the selection crosses a line wrap"
    );
    let inside = char_centre(&rt, page_text(&rt).find("pulled").unwrap() + 2);
    right_click(&mut rt, inside);
    assert_eq!(pick_copy(&mut rt), Some(keyed.clone()), "Mac: the menu's Copy");
    // Four paragraphs: a newline between each, none where a line wrapped.
    assert_eq!(keyed.matches('\n').count(), 3, "{keyed:?}");

    let mut rt = phone();
    let (word, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    assert_eq!(
        pick_copy(&mut rt).as_deref().map(str::trim_end),
        Some(word.as_str()),
        "iPhone: the edit menu's Copy"
    );
    assert_eq!(current(&rt), 0);
}

/// A mouse drag across `word`'s first occurrence on the page on screen and one char past its end:
/// the selection takes the word and the space after it.
fn drag_past(rt: &mut Rt, word: &str) {
    let start = page_text(rt)
        .find(word)
        .unwrap_or_else(|| panic!("{word:?} on the page"));
    let space = start + word.len();
    let ((x0, y0), (x1, y1)) = (char_centre(rt, start), char_centre(rt, space));
    let (x0, x1) = (x0 - 3.0, x1 + 3.0);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(FRAME);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        rt.frame(FRAME);
    }
    rt.pointer_up(x1, y1);
    settle(rt);
}

/// The engine Search Web opens (#216 decision 4, provisional): Google. DuckDuckGo would be
/// `https://duckduckgo.com/?q=`.
const SEARCH: &str = "https://www.google.com/search?q=";

/// The open menu's items, in order, with whether each is enabled.
fn menu_items(rt: &Rt) -> Vec<(String, bool)> {
    let menu = rt.popup_menu().expect("a menu is open");
    menu.entries()
        .iter()
        .filter_map(|e| match e {
            PopupEntry::Item(i) => Some((i.id().to_owned(), i.is_enabled())),
            _ => None,
        })
        .collect()
}

/// The open menu's enabled items, in order.
pub(crate) fn menu_ids(rt: &Rt) -> Vec<String> {
    let menu = rt.popup_menu().expect("a menu is open");
    menu.entries()
        .iter()
        .filter_map(|e| match e {
            PopupEntry::Item(i) if i.is_enabled() => Some(i.id().to_owned()),
            _ => None,
        })
        .collect()
}

/// The menu offers Copy, Look Up, Search Web, Ask AI (#268) and Speak (#386), in that order, on the
/// Mac's right-click (here outside any selection: Rune selects the word under it first) and the
/// iPhone's edit menu, which Rune builds from the same menu (`El::selection_menu`,
/// anomalyco/rune#6830).
#[test]
fn selection_menu_offers_look_up_and_search_web() {
    let mut rt = mac();
    let (_, at) = edge_word(&rt, false);
    right_click(&mut rt, at);
    let mut phone = phone();
    let (_, touched) = edge_word(&phone, false);
    long_press(&mut phone, touched);
    for (rt, platform) in [(&rt, "Mac"), (&phone, "iPhone")] {
        assert_eq!(
            menu_ids(rt),
            ["copy", "look-up", "search-web", "ask-ai", "speak"],
            "{platform}"
        );
    }
}

/// With nothing selected, the menu's items are disabled (Ask AI's too, #268, and Speak's, #386):
/// Shift+F10 on the focused page opens it with no selection (Rune's caret browsing, since
/// anomalyco/rune#6830), and Search Web would search for nothing. With a selection, the same keys
/// offer them all; with a space alone selected, Copy only.
#[test]
fn selection_menu_waits_for_a_selection() {
    let mut rt = mac();
    rt.update(|_, tx| tx.focus("page-0", false));
    settle(&mut rt);
    let shift_f10 = KeyEvent {
        key: Key::Function(10),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    rt.key(shift_f10.clone());
    rt.frame(FRAME);
    let off = |id: &str| (id.to_owned(), false);
    assert_eq!(
        menu_items(&rt),
        [
            off("copy"),
            off("look-up"),
            off("search-web"),
            off("ask-ai"),
            off("speak")
        ],
        "nothing to act on"
    );
    rt.resolve_popup(None).expect("dismissed");
    rt.frame(FRAME);

    drag_words(&mut rt, "Sherlock", "autumn");
    // Keyboard focus has left the page by now (a press never focuses it): give it again, as Tab
    // would.
    rt.update(|_, tx| tx.focus("page-0", false));
    settle(&mut rt);
    rt.key(shift_f10.clone());
    rt.frame(FRAME);
    assert_eq!(menu_ids(&rt), ["copy", "look-up", "search-web", "ask-ai", "speak"]);
    rt.resolve_popup(None).expect("dismissed");
    rt.frame(FRAME);

    // A selection of a space alone: Copy, and nothing to look up or search for.
    let space = page_text(&rt).find(' ').unwrap();
    rt.update(|_, tx| tx.select_text("text-0-0", space..space + 1));
    rt.frame(FRAME);
    assert_eq!(copy(&mut rt).as_deref(), Some(" "));
    rt.update(|_, tx| tx.focus("page-0", false));
    settle(&mut rt);
    rt.key(shift_f10);
    rt.frame(FRAME);
    let on = |id: &str| (id.to_owned(), true);
    assert_eq!(
        menu_items(&rt),
        [
            on("copy"),
            off("look-up"),
            off("search-web"),
            off("ask-ai"),
            off("speak")
        ]
    );
}

/// A right-click just after an edge click drops the click's held turn (#238's review): the menu
/// opens on the page on screen and stays on it, and its items act on the word right-clicked there.
/// Before, the right-click's press fired the turn, and the menu acted on the outgoing page.
#[test]
fn right_click_drops_held_tap() {
    let mut rt = mac();
    let (_, edge) = edge_word(&rt, true);
    click(&mut rt, edge);
    frames(&mut rt, 3);
    assert!(testing::tap_waiting(&rt), "the edge click waits");
    let holmes = char_centre(&rt, page_text(&rt).find("Holmes").unwrap());
    right_click(&mut rt, holmes);
    frames(&mut rt, 60);
    assert_eq!(current(&rt), 0, "the right-click fired the edge click's turn");
    assert_eq!(menu_ids(&rt), ["copy", "look-up", "search-web", "ask-ai", "speak"]);
    rt.resolve_popup(Some("look-up")).expect("Look Up picked");
    rt.frame(FRAME);
    let asked = rt.take_look_up_requests();
    assert_eq!(asked.iter().map(|r| r.term()).collect::<Vec<_>>(), ["Holmes"]);
}

/// Look Up asks the system's dictionary for the selection (`Tx::look_up`; Rune records it
/// headless), over the selection: the Mac's right-click inside a selection on one line (at
/// 800×600), and the word the iPhone's long press selected. A selection over several lines is
/// anchored on its bounding box, which Rune's macOS placement misreads as one line: by hand
/// (#224), and the Rune issue drafted on #237.
#[test]
fn look_up_asks_for_the_selection() {
    let mut rt = mac();
    drag_words(&mut rt, "Sherlock", "autumn");
    let inside = char_centre(&rt, page_text(&rt).find("Holmes").unwrap());
    right_click(&mut rt, inside);
    rt.resolve_popup(Some("look-up")).expect("Look Up picked");
    rt.frame(FRAME);
    let asked = rt.take_look_up_requests();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].term(), "Sherlock Holmes, one day in the autumn");
    let [x, y, w, h] = asked[0].rect().expect("anchored on the page");
    assert!(
        (x..x + w).contains(&inside.0) && (y..y + h).contains(&inside.1),
        "{:?} isn't over the selection at {inside:?}",
        asked[0].rect()
    );

    let mut rt = phone();
    let (word, at) = edge_word(&rt, false);
    long_press(&mut rt, at);
    rt.resolve_popup(Some("look-up")).expect("Look Up picked");
    rt.frame(FRAME);
    let asked = rt.take_look_up_requests();
    assert_eq!(asked.iter().map(|r| r.term()).collect::<Vec<_>>(), [word.as_str()]);
    assert_eq!(current(&rt), 0, "no turn");
}

/// Search Web opens the engine's query for the selection, through `Tx::open_url` (#216, ticket
/// 5). The query is the selection trimmed, capped at 200 chars and trimmed again (the cap can
/// land after a space), a paragraph break read as a space (never `%0A`), then percent-encoded.
/// Three selections: a short one with punctuation; a long one past the cap with paragraph breaks
/// inside; and a drag that takes the space after its word, so the first trim matters.
#[test]
fn search_web_opens_engine_query() {
    /// The query a URL carries, `%XX`s decoded: the short case's literal pins the encoding.
    fn decoded(url: &str) -> String {
        let query = url
            .strip_prefix(SEARCH)
            .unwrap_or_else(|| panic!("not the engine's: {url}"));
        let (mut bytes, mut rest) = (Vec::new(), query.as_bytes());
        while let [b, tail @ ..] = rest {
            if *b == b'%' {
                bytes.push(u8::from_str_radix(std::str::from_utf8(&tail[..2]).unwrap(), 16).unwrap());
                rest = &tail[2..];
            } else {
                bytes.push(*b);
                rest = tail;
            }
        }
        String::from_utf8(bytes).unwrap()
    }
    let mut rt = mac();
    drag_words(&mut rt, "Sherlock", "autumn");
    let inside = char_centre(&rt, page_text(&rt).find("Holmes").unwrap());
    right_click(&mut rt, inside);
    rt.resolve_popup(Some("search-web")).expect("Search Web picked");
    settle(&mut rt);
    assert_eq!(
        rt.take_url_requests(),
        [format!("{SEARCH}Sherlock%20Holmes%2C%20one%20day%20in%20the%20autumn")]
    );

    drag_words(&mut rt, "Holmes pulled", "Very much");
    let selected = copy(&mut rt).expect("a selection");
    assert!(selected.chars().count() > 200 && selected.contains('\n'));
    let inside = char_centre(&rt, page_text(&rt).find("pulled").unwrap());
    right_click(&mut rt, inside);
    rt.resolve_popup(Some("search-web")).expect("Search Web picked");
    settle(&mut rt);
    let url = rt.take_url_requests();
    assert_eq!(url.len(), 1);
    assert!(!url[0].contains("%0A"), "a paragraph break is a space");
    // The selection starts and ends on a letter, so the trims do nothing here, and the cap lands
    // inside a word.
    let first: String = selected.chars().take(200).collect();
    assert_eq!(decoded(&url[0]), first.replace('\n', " "), "the first 200 chars");

    // A drag that takes the space after its word: the space isn't in the query.
    drag_past(&mut rt, "Sherlock");
    let selected = copy(&mut rt).expect("a word");
    assert_eq!(selected, "Sherlock ", "the selection ends in a space");
    let inside = char_centre(&rt, page_text(&rt).find("Sherlock").unwrap() + 2);
    right_click(&mut rt, inside);
    rt.resolve_popup(Some("search-web")).expect("Search Web picked");
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), [format!("{SEARCH}Sherlock")]);
}
