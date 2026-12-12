//! Tapping a link follows it (#181): Rune's link spans hit-test the link, the page's `on_link`
//! hands the arbiter the tap (its link row), and the book jumps or the platform opens the link.
//! Over `links.epub` in an 800 × 600 window: input as the platform sends it (a click as
//! `pointer_down`/`up`, a finger as `touch`), outcomes where the platform gets them (the page
//! shown, `take_url_requests`, the selection, pixels).

use ook_core::{Spot, TextAnchor};
use ook_ui::testing::{self, settle};
use ook_ui::{Services, Source, Status};
use rune::{Key, KeyEvent, Mods, PointerButton, Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

/// A frame at 60 Hz.
const FRAME: f64 = 1.0 / 60.0;

/// `links.epub`'s spine: the contents page, two chapters and the endnotes.
const CONTENTS: usize = 0;
const CHAPTER_1: usize = 1;
const CHAPTER_2: usize = 2;
const ENDNOTES: usize = 3;

fn services(spine: usize) -> Services {
    Services {
        spine: Some(spine),
        ..testing::fixture_services("links.epub")
    }
}

/// `links.epub` open at `spine` in the 800 × 600 window, settled: its neighbours laid out.
fn book_at(spine: usize) -> Rt {
    let mut rt = testing::headless(services(spine), (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

/// As [`book_at`], with the worker held back from every chapter but `spine`.
fn gated_at(spine: usize) -> Rt {
    let mut rt = testing::headless(testing::gate_neighbours(services(spine)), (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

/// The page on screen: its spot, checked against what's drawn over the view.
fn shown(rt: &Rt) -> Spot {
    let book = rt.state.book().expect("a book");
    let spot = book.spot().expect("a page is up");
    let ([x, ..], _) = rt
        .presented(&format!("page-{}", spot.page))
        .unwrap_or_else(|| panic!("{spot:?} isn't drawn"));
    assert_eq!(x, 0.0, "{spot:?} isn't over the view");
    spot
}

fn spot(spine_index: usize, page: usize) -> Spot {
    Spot { spine_index, page }
}

/// Piece `k` of the link to `href` on the page on screen, `[x, y, w, h]` in window points.
fn piece(rt: &Rt, href: &str, k: usize) -> [f32; 4] {
    let book = rt.state.book().expect("a book");
    let page = &book.pages()[book.current()];
    let region = page
        .links
        .iter()
        .find(|r| r.href == href)
        .unwrap_or_else(|| panic!("no link to {href:?} on the page"));
    let [x, y, w, h] = region.fragments[k].rect;
    let [ox, oy] = testing::page_origin(rt);
    [ox + x, oy + y, w, h]
}

fn centre([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w * 0.5, y + h * 0.5)
}

/// The centre of the link to `href`'s first piece on the page on screen.
fn link(rt: &Rt, href: &str) -> (f32, f32) {
    centre(piece(rt, href, 0))
}

/// A mouse click, as the Mac sends it.
fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    rt.pointer_up(x, y);
    settle(rt);
}

/// A finger tap, as the phone sends it.
fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

/// A mouse drag from `from` to `to`, in ten steps.
fn drag(rt: &mut Rt, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(0.05);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        rt.frame(FRAME);
    }
    rt.pointer_up(x1, y1);
    settle(rt);
}

/// A finger held still for Rune's long press (0.5 s), not lifted.
fn long_press(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..72 {
        rt.frame(FRAME);
    }
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Shift+Tab: from nothing focused, it reaches the page on screen first, the last Tab stop after
/// the chrome's buttons (#198).
fn back_tab(rt: &mut Rt) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(rt);
}

/// Whether the chrome went: it's always shown (#198), and nothing on the page hides it.
fn chrome_gone(rt: &Rt) -> bool {
    rt.presented("chrome").is_none()
}

/// What the app asked the platform to open since the last call.
fn opened(rt: &mut Rt) -> Vec<String> {
    rt.take_url_requests()
}

/// The page of the endnotes, as laid out in the window, that holds note `n`'s text.
fn note_page(rt: &Rt, n: usize) -> usize {
    let start = [
        "“Well, it is just as",
        "“His name is Vincent",
        "“Yes, sir. He and a girl",
    ][n - 1];
    rt.state
        .book()
        .unwrap()
        .pages_of(ENDNOTES)
        .iter()
        .position(|p| p.text.contains(start))
        .unwrap_or_else(|| panic!("note {n} is on no page"))
}

/// Runs `seconds` of virtual time at 60 Hz, asserting the app asks for no frame on any of them.
fn assert_still_for(rt: &mut Rt, seconds: f64) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(FRAME);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "a still page asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// ADR-0005 rule 4 (b) over (c): a link in an edge zone follows the link, by mouse and by finger;
/// a turn there would go back to the contents page, or on to the chapter's next page.
#[test]
fn link_tap_beats_edge_zone() {
    // The noteref "1" sits in the left edge zone (x < 160), the first piece of the link to
    // Chapter II reaches into the right one (x > 640).
    let mut rt = book_at(CHAPTER_1);
    let [x, y, w, h] = piece(&rt, "endnotes.xhtml#note-1", 0);
    assert!(x + w < 160.0, "the noteref is in the left edge zone: {x} + {w}");
    click(&mut rt, (x + w * 0.5, y + h * 0.5));
    assert_eq!(shown(&rt), spot(ENDNOTES, note_page(&rt, 1)), "the click");

    let mut rt = book_at(CHAPTER_1);
    let at = link(&rt, "endnotes.xhtml#note-1");
    tap(&mut rt, at);
    assert_eq!(shown(&rt), spot(ENDNOTES, note_page(&rt, 1)), "the tap");

    for follow in [click, tap] {
        let mut rt = book_at(CHAPTER_1);
        let [x, y, w, h] = piece(&rt, "chapter-2.xhtml", 0);
        assert!(x + w > 680.0, "the link reaches into the right edge zone: {x} + {w}");
        follow(&mut rt, (x + w - 20.0, y + h * 0.5));
        assert_eq!(shown(&rt), spot(CHAPTER_2, 0));
    }
}

/// Rule 5: a finger swipe that starts on a link turns the page, and follows nothing (Rune's
/// `claims_drag_axis` gives the strip the finger from the link's glyphs).
#[test]
fn drag_from_link_still_turns() {
    let mut rt = book_at(CHAPTER_1);
    let (x, y) = link(&rt, "chapter-2.xhtml");
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(FRAME);
    for k in 1..=10 {
        rt.touch(1, TouchPhase::Moved, x - 15.0 * k as f32, y, k as f64 * FRAME);
        rt.frame(FRAME);
    }
    rt.touch(1, TouchPhase::Ended, x - 150.0, y, 11.0 * FRAME);
    settle(&mut rt);
    assert_eq!(shown(&rt), spot(CHAPTER_1, 1));
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// Rule 4 (a) for the link row: a tap on a link with text selected clears the selection and
/// doesn't follow, by mouse (a drag's selection), by finger (a long press's) and by finger with no
/// menu up.
#[test]
fn tap_on_link_with_selection_clears_selection() {
    let mut rt = book_at(CHAPTER_1);
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let rects = rt.state.book().unwrap().pages()[0].rects.clone();
    let [ox, oy] = testing::page_origin(&rt);
    // The centre of `word`'s first char, or its last.
    let at = |word: &str, last: bool| {
        let i = text.find(word).unwrap() + if last { word.len() - 1 } else { 0 };
        let [x, y, w, h] = rects[text[..i].chars().count()];
        (ox + x + w * 0.5, oy + y + h * 0.5)
    };
    let ((x0, y0), (x1, _), word) = (at("afraid", false), at("engaged", true), at("afraid", false));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y0));
    assert_eq!(rt.selected_text().as_deref(), Some("afraid that you were engaged"));
    let at = link(&rt, "chapter-2.xhtml");
    click(&mut rt, at);
    assert_eq!(rt.selected_text(), None, "the click left the selection");
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0), "the click followed the link");

    let mut rt = book_at(CHAPTER_1);
    long_press(&mut rt, word);
    rt.touch(1, TouchPhase::Ended, word.0, word.1, 72.0 * FRAME);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "the long press selected nothing");
    let at = link(&rt, "chapter-2.xhtml");
    tap(&mut rt, at);
    assert_eq!(rt.selected_text(), None, "the tap left the selection");
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0), "the tap followed the link");

    // With no menu up (a selection as caret browsing makes one, #23), Rune hands the finger's tap
    // to the link, and the arbiter's clear is what clears it.
    let mut rt = book_at(CHAPTER_1);
    rt.update(|_, tx| tx.select_text("text-0-1", 0..10));
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "nothing selected");
    let at = link(&rt, "chapter-2.xhtml");
    tap(&mut rt, at);
    assert_eq!(rt.selected_text(), None, "the tap with no menu left the selection");
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0), "the tap with no menu followed the link");
}

/// A selection that went with its chapter (turned out of, so its page unmounted) is gone for the
/// link row too: the next click on a link follows it (#189's review: the page that held the
/// selection unmounted unheard, and every mouse click on a link after it only "cleared").
#[test]
fn click_on_link_follows_after_a_selection_left_with_its_chapter() {
    let mut rt = book_at(CHAPTER_1);
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let rects = rt.state.book().unwrap().pages()[0].rects.clone();
    let [ox, oy] = testing::page_origin(&rt);
    let at = |word: &str, last: bool| {
        let i = text.find(word).unwrap() + if last { word.len() - 1 } else { 0 };
        let [x, y, w, h] = rects[text[..i].chars().count()];
        (ox + x + w * 0.5, oy + y + h * 0.5)
    };
    let ((x0, y0), (x1, _)) = (at("afraid", false), at("engaged", true));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y0));
    assert!(rt.selected_text().is_some(), "nothing selected");
    let pages = rt.state.book().unwrap().pages().len();
    for _ in 0..pages {
        key(&mut rt, Key::Right);
    }
    assert_eq!(shown(&rt).spine_index, CHAPTER_2);
    for _ in 0..pages {
        key(&mut rt, Key::Left);
    }
    for _ in 0..120 {
        rt.frame(FRAME);
    }
    assert_eq!(rt.selected_text(), None);
    let at = link(&rt, "chapter-2.xhtml");
    click(&mut rt, at);
    assert_eq!(shown(&rt), spot(CHAPTER_2, 0));
}

/// A noteref lands on the page of the endnotes that holds its note, not the endnotes' start.
#[test]
fn noteref_jumps_to_target_page() {
    let mut rt = book_at(CHAPTER_2);
    let at = link(&rt, "endnotes.xhtml#note-3");
    tap(&mut rt, at);
    let page = note_page(&rt, 3);
    assert!(page > 0, "note 3 is past the endnotes' first page");
    assert_eq!(shown(&rt), spot(ENDNOTES, page));
}

/// A web link goes to the platform (Safari, the default browser), as written, and the page
/// stays: by mouse and by finger.
#[test]
fn external_link_opens_via_platform() {
    let mut rt = book_at(CHAPTER_1);
    let href = "https://www.gutenberg.org/ebooks/1661";
    let at = link(&rt, href);
    click(&mut rt, at);
    assert_eq!(opened(&mut rt), [href]);
    let at = link(&rt, href);
    tap(&mut rt, at);
    assert_eq!(opened(&mut rt), [href]);
    assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false));
}

/// An email link goes to the platform (Mail).
#[test]
fn mailto_opens_via_platform() {
    let mut rt = book_at(CHAPTER_1);
    let at = link(&rt, "mailto:reader@example.com");
    tap(&mut rt, at);
    assert_eq!(opened(&mut rt), ["mailto:reader@example.com"]);
    assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false));
}

/// Any other scheme opens nothing (Rune refuses all but `http`, `https` and `mailto`), and the
/// tap is still the link's: no turn.
#[test]
fn unsupported_scheme_opens_nothing() {
    let mut rt = book_at(CHAPTER_1);
    for href in ["javascript:void(0)", "tel:+15555550100"] {
        let at = link(&rt, href);
        tap(&mut rt, at);
        assert_eq!(opened(&mut rt), Vec::<String>::new(), "{href}");
        assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false), "{href}");
    }
}

/// A bare `#` (a script's popup handle in many EPUBs) is no place: it does nothing, where
/// resolving it would land on the chapter's start.
#[test]
fn empty_fragment_link_does_nothing() {
    let mut rt = book_at(ENDNOTES);
    key(&mut rt, Key::Right);
    let here = shown(&rt);
    assert!(here.page > 0, "the link is past the endnotes' first page");
    let position = rt.state.book().unwrap().position().cloned();
    let at = link(&rt, "#");
    tap(&mut rt, at);
    assert_eq!(opened(&mut rt), Vec::<String>::new());
    assert_eq!((shown(&rt), chrome_gone(&rt)), (here, false));
    assert_eq!(rt.state.book().unwrap().position().cloned(), position);
}

/// A link to a file outside the spine does nothing: it isn't a jump, and the platform refuses it
/// (a path with no scheme). Both of its pieces, on two lines.
#[test]
fn link_outside_spine_does_nothing() {
    let mut rt = book_at(CHAPTER_1);
    for k in 0..2 {
        let at = centre(piece(&rt, "outside.xhtml", k));
        tap(&mut rt, at);
        assert_eq!(opened(&mut rt), Vec::<String>::new(), "piece {k}");
        assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false), "piece {k}");
    }
}

/// A link to a place in the chapter on screen lands in the frame of the tap, with the worker
/// held back: it waits on nothing.
#[test]
fn link_jump_within_chapter_lands_at_once() {
    let mut rt = gated_at(CHAPTER_1);
    let (x, y) = link(&rt, "#second-part");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    let book = rt.state.book().unwrap();
    let page = book
        .pages()
        .iter()
        .position(|p| p.lines().any(|l| l == "The second part"))
        .expect("the heading's page");
    assert!(page > 0);
    assert_eq!(book.spot(), Some(spot(CHAPTER_1, page)));
    settle(&mut rt);
    assert_eq!(shown(&rt), spot(CHAPTER_1, page));
}

/// A link to a chapter that isn't laid out is awaited (a **landing**): the page stays until the
/// chapter is, then it lands.
#[test]
fn link_jump_to_unlaid_chapter_is_awaited() {
    let mut rt = gated_at(CHAPTER_1);
    let at = link(&rt, "endnotes.xhtml#note-1");
    tap(&mut rt, at);
    assert_eq!(
        shown(&rt),
        spot(CHAPTER_1, 0),
        "the page left before the endnotes were laid out"
    );
    assert!(matches!(rt.state.book().unwrap().status(), Status::Ready));
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(shown(&rt), spot(ENDNOTES, note_page(&rt, 1)));
}

/// A link jump sets the reading position, as a ToC jump does: the target's own anchor, which the
/// page it landed on holds.
#[test]
fn link_jump_sets_reading_position() {
    let mut rt = book_at(CHAPTER_2);
    let at = link(&rt, "endnotes.xhtml#note-3");
    tap(&mut rt, at);
    let book = rt.state.book().unwrap();
    let position = book.position().expect("the jump set a position");
    assert_eq!(position.spine_index, ENDNOTES);
    // `li#note-3`: the third item of the endnotes' list, the section's sixth element.
    assert_eq!(*position.anchor.path, [0, 5, 2]);
    assert_eq!(position.anchor.offset, 0);
    let page = &book.pages()[shown(&rt).page];
    assert!(
        page.segments.iter().any(|s| s.path.starts_with(&position.anchor.path)),
        "the page landed on doesn't hold {}",
        position.anchor
    );
}

/// A fragment the document doesn't have lands on the document's start, and that's the position.
#[test]
fn missing_fragment_lands_on_document_start() {
    let mut rt = book_at(CHAPTER_1);
    let at = link(&rt, "chapter-2.xhtml#no-such-note");
    tap(&mut rt, at);
    assert_eq!(shown(&rt), spot(CHAPTER_2, 0));
    let position = rt.state.book().unwrap().position().unwrap();
    assert_eq!(
        (position.spine_index, &position.anchor),
        (CHAPTER_2, &TextAnchor::default())
    );
}

/// Rule 3: a mouse drag that starts on a link selects, as anywhere on the page (Rune cancels the
/// link's click past its slop), and follows nothing.
#[test]
fn mouse_drag_from_link_selects() {
    let mut rt = book_at(CHAPTER_1);
    let [x, y, w, h] = piece(&rt, "#second-part", 0);
    drag(&mut rt, (x + 2.0, y + h * 0.5), (x + w - 2.0, y + h * 0.5));
    assert_eq!(rt.selected_text().as_deref(), Some("the second part"));
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0));
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// A long press on a link selects, with no link menu, and lifting the finger follows nothing.
#[test]
fn long_press_on_link_selects() {
    let mut rt = book_at(CHAPTER_1);
    let (x, y) = link(&rt, "https://www.gutenberg.org/ebooks/1661");
    long_press(&mut rt, (x, y));
    let selected = rt.selected_text().expect("the long press selected nothing");
    assert!("Project Gutenberg".contains(selected.as_str()), "{selected:?}");
    rt.touch(1, TouchPhase::Ended, x, y, 72.0 * FRAME);
    settle(&mut rt);
    assert_eq!(opened(&mut rt), Vec::<String>::new());
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0));
    assert!(rt.selected_text().is_some(), "the selection went");
}

/// Links aren't Tab stops (until slice 9): Tab reaches the page, and Space still turns.
#[test]
fn space_turns_on_a_page_with_links() {
    let mut rt = book_at(CHAPTER_1);
    back_tab(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("page-0"));
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(shown(&rt), spot(CHAPTER_1, 1));
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// A link jump that asks a dead worker for a chapter fails the book with the way back (#129's
/// rule for turns), never a page the view waits on forever.
#[test]
fn link_jump_after_worker_died_shows_failed() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join(testing::fault::LAYOUT_PANICS_ON_A_NEIGHBOUR);
    std::fs::copy(ook_testkit::fixture("links.epub"), &copy).unwrap();
    let mut rt = testing::headless(
        testing::gate_neighbours(Services {
            publication: Some(Source::Path(copy)),
            ..services(CHAPTER_1)
        }),
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    let at = link(&rt, "endnotes.xhtml#note-1");
    tap(&mut rt, at);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let status = rt.state.book().unwrap().status();
    assert!(matches!(status, Status::Failed(_)), "{status:?}");
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Back to library"), "no way back: {tree}");
}

/// #131's guard for links: a jump to every spine item from the contents page lands, near and far,
/// with the worker held back until each is asked for.
#[test]
fn link_jump_to_every_chapter_lands() {
    let mut rt = gated_at(CONTENTS);
    let links: Vec<String> = rt.state.book().unwrap().pages()[0]
        .links
        .iter()
        .map(|r| r.href.clone())
        .collect();
    assert_eq!(links.len(), 4, "{links:?}");
    for (target, href) in links.iter().enumerate() {
        testing::close_gate(&mut rt);
        testing::jump_to(&mut rt, CONTENTS);
        settle(&mut rt);
        assert_eq!(shown(&rt), spot(CONTENTS, 0));
        let at = link(&rt, href);
        tap(&mut rt, at);
        testing::open_gate(&mut rt);
        settle(&mut rt);
        assert_eq!(shown(&rt), spot(target, 0), "{href}");
        assert_eq!(
            rt.state.book().unwrap().position().unwrap().spine_index,
            target,
            "{href}"
        );
    }
}

/// A link jump that lands at once, and one that waited for its chapter, both leave nothing
/// asking for frames.
#[test]
fn not_animating_after_link_jump() {
    let mut rt = gated_at(CHAPTER_1);
    let at = link(&rt, "#second-part");
    click(&mut rt, at);
    assert!(!rt.animating, "the jump within the chapter is still animating");
    assert_still_for(&mut rt, 1.0);

    let mut rt = gated_at(CHAPTER_1);
    let at = link(&rt, "endnotes.xhtml#note-1");
    click(&mut rt, at);
    assert_eq!(shown(&rt), spot(CHAPTER_1, 0), "the jump didn't wait");
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(shown(&rt).spine_index, ENDNOTES);
    assert!(!rt.animating, "the awaited jump is still animating");
    assert_still_for(&mut rt, 1.0);
}

/// Only the primary button follows a link, as only it turns a page: Rune calls `on_link` for a
/// middle click too.
#[test]
fn middle_click_on_link_does_nothing() {
    let mut rt = book_at(CHAPTER_1);
    for href in ["https://www.gutenberg.org/ebooks/1661", "endnotes.xhtml#note-1"] {
        let (x, y) = link(&rt, href);
        rt.pointer_move(x, y);
        rt.button_down(x, y, PointerButton::Middle);
        rt.frame(0.05);
        rt.button_up(x, y, PointerButton::Middle);
        settle(&mut rt);
        assert_eq!(opened(&mut rt), Vec::<String>::new(), "{href}");
        assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false), "{href}");
    }
}

/// The mean of `rect` (window points) of the page on screen as drawn, at the window's scale 2.
fn mean(rt: &mut Rt, [x, y, w, h]: [f32; 4]) -> f32 {
    // The capture is the page's own, from its top-left.
    let [ox, oy] = testing::page_origin(rt);
    let (x, y) = (x - ox, y - oy);
    let key = format!("page-{}", shown(rt).page);
    let pixels = rt.capture_subtree_pixels(&key).expect("the page draws");
    let (width, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    let (mut sum, mut n) = (0.0, 0.0);
    for py in (y * 2.0) as usize..((y + h) * 2.0) as usize {
        for px in (x * 2.0) as usize..((x + w) * 2.0) as usize {
            let i = (py * width as usize + px) * 4;
            sum += rgba[i..i + 3].iter().map(|&c| c as f32).sum::<f32>() / 3.0;
            n += 1.0;
        }
    }
    sum / n
}

/// How much a held press on the link to `#second-part` darkens its piece: `hold` presses at the
/// link's centre and leaves it held.
fn press_darkens(hold: impl Fn(&mut Rt, (f32, f32))) -> f32 {
    let mut rt = book_at(CHAPTER_1);
    let rect = piece(&rt, "#second-part", 0);
    let rest = mean(&mut rt, rect);
    hold(&mut rt, centre(rect));
    rest - mean(&mut rt, rect)
}

/// A link shows it's pressed (#17): the theme's ink at a low alpha behind it while it's held, on
/// paper that's otherwise white.
///
/// **Ignored: a Rune gap.** At `f178aae` Rune paints no `LinkPaint` on a `positioned_text` (its
/// `paint_positioned_text` draws highlights, the selection and the caret, never `link_fx`), so
/// the page's links show no pressed look under the mouse either: the Rune issue drafted on #181
/// (not posted until the user's OK). Run it after the bump that fixes it, then drop the ignore.
#[test]
#[ignore = "Rune gap: no LinkPaint on positioned_text at f178aae (the issue drafted on #181)"]
fn rune_gap_pressed_link_shows_tint() {
    let darker = press_darkens(|rt, (x, y)| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.05);
    });
    assert!(darker > 8.0, "a held click darkens the link by {darker:.1}");
}

/// The touch half of [`rune_gap_pressed_link_shows_tint`]: a finger held on a link shows it pressed too.
///
/// **Ignored: a Rune gap.** Besides the one above, Rune paints `pressed` only on a hovered link
/// (`runtime/selection/links.rs:489`) and touch never hovers (`runtime/input/hover.rs:164`):
/// even a plain `text` link shows no pressed look under a finger. The issue drafted on #181.
#[test]
#[ignore = "Rune gap: no pressed LinkPaint under touch at f178aae (the issue drafted on #181)"]
fn rune_gap_pressed_link_shows_tint_under_a_finger() {
    let darker = press_darkens(|rt, (x, y)| {
        rt.touch(1, TouchPhase::Started, x, y, 0.0);
        rt.frame(0.05);
        rt.frame(0.05);
    });
    assert!(darker > 8.0, "a held finger darkens the link by {darker:.1}");
}

/// The link around chapter 1's ornament (#184): an image link, in the page's centre zone.
const ORNAMENT: &str = "https://www.gutenberg.org/";

/// The ornament's box on the page on screen, and its centre.
fn ornament(rt: &Rt) -> ([f32; 4], (f32, f32)) {
    let rect = piece(rt, ORNAMENT, 0);
    (rect, centre(rect))
}

/// An image in a link is a link (#184): a click or a tap anywhere on it follows the link, its
/// lower half too (where the text band below would otherwise be over it), and doesn't turn (it's
/// in the centre zone).
#[test]
fn image_link_tap_follows() {
    for follow in [click, tap] {
        let mut rt = book_at(CHAPTER_1);
        let ([x, y, w, h], _) = ornament(&rt);
        assert!(
            x > 160.0 && x + w < 640.0,
            "the ornament is in the centre zone: {x} + {w}"
        );
        for at in [
            (x + w * 0.5, y + 2.0),
            (x + w * 0.5, y + h * 0.5),
            (x + w * 0.5, y + h - 2.0),
        ] {
            follow(&mut rt, at);
            assert_eq!(opened(&mut rt), [ORNAMENT], "{at:?}");
            assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false), "{at:?}");
        }
    }
}

/// Rule 5 for an image link: a finger swipe that starts on it turns the page and follows nothing.
#[test]
fn swipe_from_image_link_turns() {
    let mut rt = book_at(CHAPTER_1);
    let (_, (x, y)) = ornament(&rt);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(FRAME);
    for k in 1..=10 {
        rt.touch(1, TouchPhase::Moved, x - 15.0 * k as f32, y, k as f64 * FRAME);
        rt.frame(FRAME);
    }
    rt.touch(1, TouchPhase::Ended, x - 150.0, y, 11.0 * FRAME);
    settle(&mut rt);
    assert_eq!(shown(&rt), spot(CHAPTER_1, 1));
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// Rule 3 for an image link: Rune runs its press on any release over it, so a mouse drag that
/// starts on it, goes 40 pt away and comes back to let go on it is still no tap: it follows
/// nothing, and doesn't turn.
#[test]
fn mouse_drag_across_image_link_does_not_follow() {
    let mut rt = book_at(CHAPTER_1);
    let (_, (x, y)) = ornament(&rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    for dx in [10.0, 20.0, 30.0, 40.0, 30.0, 20.0, 10.0, 0.0] {
        rt.pointer_move(x + dx, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(opened(&mut rt), Vec::<String>::new());
    assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false));
}

/// An image link isn't a Tab stop (links aren't until slice 9), and a click on it doesn't focus
/// it: Tab goes past it, and Space still turns rather than pressing it.
#[test]
fn image_link_is_not_a_tab_stop() {
    let mut rt = book_at(CHAPTER_1);
    let (_, at) = ornament(&rt);
    click(&mut rt, at);
    assert_eq!(opened(&mut rt), [ORNAMENT]);
    assert_eq!(rt.presented_focus_key(), None, "the click focused something");
    // Round the Tab stops twice: the chrome's and the page, never the image link.
    let mut stops = Vec::new();
    for _ in 0..6 {
        key(&mut rt, Key::Tab);
        stops.push(rt.presented_focus_key().unwrap_or("nothing").to_owned());
    }
    assert!(
        stops.iter().any(|k| k == "page-0"),
        "Tab never reached the page: {stops:?}"
    );
    assert!(
        !stops.iter().any(|k| k.starts_with("image-")),
        "Tab reached the image link: {stops:?}"
    );
    while rt.presented_focus_key() != Some("page-0") {
        key(&mut rt, Key::Tab);
    }
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(shown(&rt), spot(CHAPTER_1, 1));
    assert_eq!(opened(&mut rt), Vec::<String>::new());
}

/// Rule 4 (a) for an image link, as for a text link: a click or a tap on it with text selected
/// clears the selection and doesn't follow, by mouse (a drag's selection) and by finger (a long
/// press's).
#[test]
fn tap_on_image_link_with_selection_clears_selection() {
    let mut rt = book_at(CHAPTER_1);
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let rects = rt.state.book().unwrap().pages()[0].rects.clone();
    let [ox, oy] = testing::page_origin(&rt);
    let at = |word: &str, last: bool| {
        let i = text.find(word).unwrap() + if last { word.len() - 1 } else { 0 };
        let [x, y, w, h] = rects[text[..i].chars().count()];
        (ox + x + w * 0.5, oy + y + h * 0.5)
    };
    let ((x0, y0), (x1, _), word) = (at("afraid", false), at("engaged", true), at("afraid", false));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y0));
    assert!(rt.selected_text().is_some(), "the drag selected nothing");
    let (_, image) = ornament(&rt);
    click(&mut rt, image);
    assert_eq!(rt.selected_text(), None, "the click left the selection");
    assert_eq!(opened(&mut rt), Vec::<String>::new(), "the click followed the link");

    let mut rt = book_at(CHAPTER_1);
    long_press(&mut rt, word);
    rt.touch(1, TouchPhase::Ended, word.0, word.1, 72.0 * FRAME);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "the long press selected nothing");
    tap(&mut rt, image);
    assert_eq!(rt.selected_text(), None, "the tap left the selection");
    assert_eq!(opened(&mut rt), Vec::<String>::new(), "the tap followed the link");
}

/// On the Mac the pointer is a hand over an image link, as over a text link (#184). The real
/// window's cursor is the walk's (#187); this is the shape Rune hands the shell.
#[test]
fn image_link_shows_the_hand() {
    let mut rt = book_at(CHAPTER_1);
    let (_, (x, y)) = ornament(&rt);
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    assert_eq!(rt.cursor(), rune::Cursor::Pointer);
}

/// Rule 3 for an image link: a finger held on it for the long press is no tap, so lifting it
/// follows nothing. There's no text under it to select, so Rune's long press runs the image's
/// own `on_long_press`, so Rune skips the press on the lift (#184).
#[test]
fn long_press_on_image_link_follows_nothing() {
    let mut rt = book_at(CHAPTER_1);
    let (_, (x, y)) = ornament(&rt);
    long_press(&mut rt, (x, y));
    rt.touch(1, TouchPhase::Ended, x, y, 72.0 * FRAME);
    settle(&mut rt);
    assert_eq!(opened(&mut rt), Vec::<String>::new());
    assert_eq!((shown(&rt), chrome_gone(&rt)), (spot(CHAPTER_1, 0), false));
}

/// **Ignored: a Rune gap.** A mouse click held for the long press (0.5 s) on a text link still
/// follows it, and should on an image link too. At `f178aae` Rune arms the long press for a held
/// mouse or pen press as well as a finger (`arm_mouse_long_press`), so the empty `on_long_press`
/// that keeps a finger's long press from following the image link also eats a held click (the
/// Rune issue drafted on PR #193, not posted until the user's OK). Run it after a touch-only long
/// press, then drop the ignore and the handler's workaround.
#[test]
#[ignore = "Rune gap: no touch-only long press at f178aae (the issue drafted on PR #193)"]
fn rune_gap_held_click_on_image_link_follows() {
    let mut rt = book_at(CHAPTER_1);
    let (_, (x, y)) = ornament(&rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for _ in 0..72 {
        rt.frame(FRAME);
    }
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(opened(&mut rt), [ORNAMENT]);
}
