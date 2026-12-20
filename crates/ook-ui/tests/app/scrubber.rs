//! The folio's button and the floating scrubber (#362, spec #359 §4): a tap or click on the folio
//! shows a scrubber floating over the bottom of the page on glass, with no relayout; a drag or a
//! tap on its track picks a page, and the release jumps there and hides it; a press on the page
//! beside it only hides it. Over `links.epub` (4 spine items, a dozen pages), counted only where
//! a test needs the book-wide track (`testing::counting`).

use ook_core::{Spot, Theme};
use ook_ui::testing::{self, settle};
use ook_ui::{Services, State};
use rune::{GesturePhase, Key, KeyEvent, Mods, Runtime, TouchPhase, WheelEvent};

use crate::theme::{capture, pixel};

type Rt = Runtime<State>;

const FRAME: f64 = 1.0 / 60.0;
const MAC: (f32, f32) = (800.0, 600.0);
/// `links.epub`'s spine: the contents page, two chapters and the endnotes.
const CHAPTER_1: usize = 1;
const CHAPTER_2: usize = 2;
const ENDNOTES: usize = 3;

fn services(spine: usize) -> Services {
    Services {
        spine: Some(spine),
        ..testing::fixture_services("links.epub")
    }
}

fn open(services: Services, size: (f32, f32), scale: f32) -> Rt {
    let mut rt = testing::headless(services, size, scale);
    settle(&mut rt);
    rt
}

/// `links.epub` at `spine` in the Mac's 800 × 600 window, not counted: the track is by chapter.
fn mac(spine: usize) -> Rt {
    open(services(spine), MAC, 2.0)
}

/// As [`mac`], counted: the track is the book's pages.
fn counted(spine: usize) -> Rt {
    let mut rt = open(testing::counting(services(spine)), MAC, 2.0);
    testing::count_book(&mut rt);
    settle(&mut rt);
    rt
}

fn spot(spine_index: usize, page: usize) -> Spot {
    Spot { spine_index, page }
}

fn here(rt: &Rt) -> Spot {
    rt.state.book().and_then(|b| b.spot()).expect("a page on screen")
}

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn centre(rt: &Rt, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w / 2.0, y + h / 2.0)
}

fn shown(rt: &Rt) -> bool {
    rt.presented("scrubber").is_some()
}

/// Frames enough for the glass's fade, the strip's slide and the worker to come to rest.
fn rest(rt: &mut Rt) {
    settle(rt);
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    settle(rt);
}

fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    rt.pointer_up(x, y);
    rest(rt);
}

fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    rest(rt);
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rest(rt);
}

/// Shows the scrubber with a click on the folio.
fn show(rt: &mut Rt) {
    let at = centre(rt, "folio");
    click(rt, at);
    assert!(shown(rt), "a click on the folio shows the scrubber");
}

/// Where the thumb's centre is along x.
fn thumb_x(rt: &Rt) -> f32 {
    centre(rt, "scrubber-thumb").0
}

/// The x on the track for `fraction` of it.
fn track_x(rt: &Rt, fraction: f32) -> f32 {
    let [x, _, w, _] = rect(rt, "scrubber-track");
    x + w * fraction
}

/// The track's centre line, in window points.
fn track_y(rt: &Rt) -> f32 {
    centre(rt, "scrubber-track").1
}

/// The page's rect in window points, and the y of its text's bottom edge: its bottom gutter's top.
fn page_and_text_bottom(rt: &Rt) -> ([f32; 4], f32) {
    let page = rect(rt, &format!("page-{}", here(rt).page));
    (page, page[1] + page[3] - ook_layout::PAGE_GUTTER)
}

/// A window: its size, its scale, its safe-area insets and its titlebar band (0: none).
type Display = ((f32, f32), f32, [f32; 4], f32);

/// The window sizes of #362's geometry: the iPhone either way up and an SE (scale 3, with their
/// insets), and a Mac window (scale 2, its titlebar band).
fn displays() -> [Display; 4] {
    [
        ((390.0, 844.0), 3.0, [59.0, 0.0, 34.0, 0.0], 0.0),
        ((844.0, 390.0), 3.0, [0.0, 59.0, 21.0, 59.0], 0.0),
        ((320.0, 568.0), 2.0, [20.0, 0.0, 0.0, 0.0], 0.0),
        ((1280.0, 900.0), 2.0, [0.0; 4], 28.0),
    ]
}

fn displayed(size: (f32, f32), scale: f32, insets: [f32; 4], band: f32) -> Rt {
    let mut rt = testing::headless(services(CHAPTER_1), size, scale);
    if band == 0.0 {
        rt.set_titlebar_inset(0.0);
    }
    rt.set_safe_area(insets);
    rest(&mut rt);
    rt
}

/// §4: the folio's button is the bottom gutter under the text, the text's width and 12 pt either
/// side, reaching up to 20 pt into the safe area below the page: 44 pt tall on the iPhone either
/// way up, 24 on the Mac. It starts at the text's bottom edge, so it never covers a line, and it's
/// in the page's centre, clear of the edge zones.
#[test]
fn the_folio_button_never_covers_the_text() {
    for (size, scale, insets, band) in displays() {
        let rt = displayed(size, scale, insets, band);
        let ([px, _, pw, _], text_bottom) = page_and_text_bottom(&rt);
        let [x, y, w, h] = rect(&rt, "folio");
        let words = rect(&rt, "page-label");
        let bottom_inset = insets[2];
        assert_eq!(y, text_bottom, "{size:?}: the button's top is the text's bottom");
        assert_eq!(h, 24.0 + bottom_inset.min(20.0), "{size:?}: its height");
        assert!(y + h <= size.1, "{size:?}: inside the window");
        assert!(
            (w - (words[2] + 24.0)).abs() < 0.5,
            "{size:?}: {w} for text {}",
            words[2]
        );
        assert!(
            words[1] >= y && words[1] + words[3] <= y + h,
            "{size:?}: the words inside"
        );
        let edge = pw * 0.2;
        assert!(
            x >= px + edge && x + w <= px + pw - edge,
            "{size:?}: {x}+{w} in the centre"
        );
        // Every line of the page's text is above it.
        let book = rt.state.book().unwrap();
        let page = &book.pages()[book.current()];
        let top = rect(&rt, &format!("page-{}", here(&rt).page))[1];
        let lowest = page
            .rects
            .iter()
            .map(|[_, ry, _, rh]| top + ry + rh)
            .fold(0.0, f32::max);
        assert!(lowest <= y, "{size:?}: a line reaches {lowest}, below {y}");
    }
}

/// §4 and decision 3: the group is 44 pt tall, 94 % of the page's width (capped at 1050), centred,
/// its bottom edge 4 pt above the text's bottom edge, so the folio shows below it.
#[test]
fn the_scrubber_sits_4pt_above_the_text_bottom() {
    for (size, scale, insets, band) in displays() {
        let mut rt = displayed(size, scale, insets, band);
        show(&mut rt);
        let ([px, _, pw, _], text_bottom) = page_and_text_bottom(&rt);
        let [x, y, w, h] = rect(&rt, "scrubber");
        assert_eq!(h, 44.0, "{size:?}");
        assert_eq!(y + h, text_bottom - 4.0, "{size:?}: its bottom edge");
        assert!((w - (pw * 0.94).min(1050.0)).abs() < 0.01, "{size:?}: {w} of {pw}");
        assert!(((x - px) - (px + pw - x - w)).abs() < 0.01, "{size:?}: centred");
        assert!(y + h < rect(&rt, "folio")[1], "{size:?}: clear of the folio");
    }
}

/// Showing the scrubber lays nothing out (§4): no layout job, the same page in the same place, the
/// same count; and hiding it neither.
#[test]
fn showing_the_scrubber_lays_nothing_out() {
    let mut rt = counted(CHAPTER_1);
    let book = rt.state.book().unwrap();
    let before = (
        book.layouts(),
        here(&rt),
        rect(&rt, "page-0"),
        testing::page_counts(&rt),
    );
    show(&mut rt);
    let after = |rt: &Rt| {
        (
            rt.state.book().unwrap().layouts(),
            here(rt),
            rect(rt, "page-0"),
            testing::page_counts(rt),
        )
    };
    assert_eq!(after(&rt), before, "shown");
    let at = centre(&rt, "folio");
    click(&mut rt, at);
    assert!(!shown(&rt));
    assert_eq!(after(&rt), before, "hidden");
}

/// The folio is the scrubber's button: a tap or a click shows it, and another hides it, by finger
/// and by mouse. It's in semibold accent ink while the scrubber's shown.
#[test]
fn a_tap_on_the_folio_shows_and_hides_the_scrubber() {
    type Press = fn(&mut Rt, (f32, f32));
    for (what, press) in [("tap", tap as Press), ("click", click as Press)] {
        let mut rt = mac(CHAPTER_1);
        assert!(!shown(&rt), "{what}: hidden as the book opens");
        let at = centre(&rt, "folio");
        press(&mut rt, at);
        assert!(shown(&rt), "{what}: shown");
        assert_eq!(here(&rt), spot(CHAPTER_1, 0), "{what}: nothing turned");
        press(&mut rt, at);
        assert!(!shown(&rt), "{what}: hidden again");
        assert_eq!(here(&rt), spot(CHAPTER_1, 0), "{what}: nothing turned");
    }
}

/// A mouse press on the slider at `from`, moved to each of `to` a frame apart, not let go.
fn press_and_move(rt: &mut Rt, from: (f32, f32), to: &[f32]) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(FRAME);
    for &x in to {
        rt.pointer_move(x, from.1);
        rt.frame(FRAME);
    }
}

/// A drag on the scrubber previews the place under the thumb, and nothing else: the thumb follows
/// the pointer 1:1 from where it was grabbed, the fill with it, and the page doesn't move and nothing is laid out (§4).
#[test]
fn scrubbing_previews_without_moving_the_page() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    let (layouts, page) = (rt.state.book().unwrap().layouts(), rect(&rt, "page-0"));
    // Grabbed 8 pt right of the thumb's centre: it keeps that offset under the pointer.
    let (x0, y) = (thumb_x(&rt) + 8.0, track_y(&rt));
    let to = [x0 + 30.0, x0 + 90.0, x0 + 200.0];
    press_and_move(&mut rt, (x0, y), &to);
    let want = to[2] - 8.0;
    assert!(
        (thumb_x(&rt) - want).abs() < 0.5,
        "1:1: the thumb at {} for {want}",
        thumb_x(&rt),
    );
    let fill = rect(&rt, "scrubber-fill");
    assert!((fill[0] + fill[2] - want).abs() < 0.5, "the fill reaches the thumb");
    assert_eq!(here(&rt), spot(CHAPTER_1, 0), "the page didn't move");
    assert_eq!(rect(&rt, "page-0"), page);
    assert_eq!(rt.state.book().unwrap().layouts(), layouts, "nothing laid out");
    assert!(shown(&rt));
}

/// The release jumps to the page under the thumb, landing as a ToC jump does (the landed page's
/// anchor committed), and the scrubber hides in the same frame (§4).
#[test]
fn release_jumps_to_the_page_and_hides() {
    let mut rt = counted(CHAPTER_1);
    let counts = testing::page_counts(&rt).unwrap();
    let total: u32 = counts.iter().sum();
    show(&mut rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    // To the book's last page but one: the endnotes'.
    let to = track_x(&rt, (total - 2) as f32 / (total - 1) as f32);
    press_and_move(&mut rt, (x0, y), &[(x0 + to) / 2.0, to]);
    rt.pointer_up(to, y);
    rt.frame(0.0);
    assert!(!shown(&rt), "hidden in the release's frame");
    rest(&mut rt);
    let last = counts[ENDNOTES] as usize - 1;
    let landed = if last == 0 {
        spot(CHAPTER_2, counts[CHAPTER_2] as usize - 1)
    } else {
        spot(ENDNOTES, last - 1)
    };
    assert_eq!(here(&rt), landed);
    let book = rt.state.book().unwrap();
    let position = book.position().expect("a reading position");
    assert_eq!(position.spine_index, landed.spine_index);
    // The landed page's first char (`Chapter::anchor_of`, as a turn onto it commits).
    let first = &book.pages()[landed.page].segments[0];
    let anchor = ook_core::TextAnchor {
        path: first.path.to_vec(),
        offset: first.source.start,
    };
    assert_eq!(position.anchor, anchor, "the landed page's anchor is committed");
    assert!(!shown(&rt));
}

/// Escape mid-drag puts the thumb back and jumps nowhere; the scrubber stays shown (§4). A second
/// Escape hides it.
#[test]
fn escape_mid_drag_cancels_the_jump() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    press_and_move(&mut rt, (x0, y), &[x0 + 100.0, x0 + 300.0]);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(FRAME);
    rt.pointer_up(x0 + 300.0, y);
    rest(&mut rt);
    assert_eq!(here(&rt), spot(CHAPTER_1, 0), "no jump");
    assert!(shown(&rt), "still shown");
    assert!((thumb_x(&rt) - x0).abs() < 0.5, "the thumb is back");
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt), "the second Escape hides it");
}

/// A tap on the track jumps there and hides the scrubber (the user's answer 2): a finger's, as
/// the iPhone and iPad send it.
#[test]
fn a_touch_tap_on_the_track_jumps() {
    let mut rt = counted(CHAPTER_1);
    let counts = testing::page_counts(&rt).unwrap();
    let total: u32 = counts.iter().sum();
    show(&mut rt);
    let at = (track_x(&rt, 1.0), track_y(&rt));
    tap(&mut rt, at);
    assert!(!shown(&rt));
    assert_eq!(here(&rt), spot(ENDNOTES, counts[ENDNOTES] as usize - 1), "of {total}");
}

/// A click on the track jumps there and hides the scrubber, as a tap does (the user's answer 2).
#[test]
fn a_mouse_click_on_the_track_jumps() {
    let mut rt = counted(ENDNOTES);
    show(&mut rt);
    let at = (track_x(&rt, 0.0), track_y(&rt));
    click(&mut rt, at);
    assert!(!shown(&rt));
    assert_eq!(here(&rt), spot(0, 0), "the book's first page");
}

/// Before the count lands the track is the chapters by their sizes, and a release goes to the
/// start of the chapter it's in (§4): from chapter 1, a tap on the far end goes to the endnotes'
/// start.
#[test]
fn before_the_count_a_release_lands_on_the_chapter_start() {
    let mut rt = mac(CHAPTER_1);
    assert!(testing::page_counts(&rt).is_none(), "not counted");
    show(&mut rt);
    let at = (track_x(&rt, 1.0), track_y(&rt));
    tap(&mut rt, at);
    assert_eq!(here(&rt), spot(ENDNOTES, 0), "the endnotes' start");
}

/// When the count lands the thumb moves to its page's place on the counted track, in the frame
/// that takes it in; during a drag it waits for the release, and the drag keeps its track.
#[test]
fn the_thumb_moves_to_the_counted_place_when_the_count_lands() {
    let mut rt = open(testing::counting(services(CHAPTER_2)), MAC, 2.0);
    show(&mut rt);
    let by_chapter = thumb_x(&rt);
    testing::count_book(&mut rt);
    let counts = testing::page_counts(&rt).unwrap();
    let total: u32 = counts.iter().sum();
    let before: u32 = counts[..CHAPTER_2].iter().sum();
    let counted = track_x(&rt, before as f32 / (total - 1) as f32);
    assert!((by_chapter - counted).abs() > 1.0, "the two tracks differ here");
    assert!(
        (thumb_x(&rt) - counted).abs() < 0.5,
        "moved in the frame that took the count in"
    );
}

/// A turn key with the scrubber shown turns, and the scrubber is gone in the turn's first frame
/// (§4: it isn't focused).
#[test]
fn a_turn_key_turns_and_hides_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(!shown(&rt), "gone in the turn's first frame");
    assert_eq!(here(&rt), spot(CHAPTER_1, 1));
}

/// Opening the ToC hides the scrubber: surfaces are exclusive (#318 §7).
#[test]
fn opening_the_toc_hides_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let toc = centre(&rt, "chrome-toc");
    click(&mut rt, toc);
    assert!(rt.presented("toc-glass").is_some(), "the ToC opened");
    assert!(!shown(&rt));
}

/// An edge tap waiting for Rune's double-press window is dropped when the scrubber shows (ADR-0005
/// rule 4's wait, as when the ToC opens): by finger and by mouse, the page never turns.
#[test]
fn a_held_edge_tap_is_dropped_when_the_scrubber_shows() {
    let mut rt = mac(CHAPTER_1);
    // An edge tap, then the folio inside the window, by finger.
    rt.touch(1, TouchPhase::Started, 790.0, 300.0, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, 790.0, 300.0, 0.05);
    rt.frame(0.05);
    assert!(testing::tap_waiting(&rt), "the edge tap waits");
    let (x, y) = centre(&rt, "folio");
    rt.touch(2, TouchPhase::Started, x, y, 0.1);
    rt.frame(0.05);
    rt.touch(2, TouchPhase::Ended, x, y, 0.15);
    rest(&mut rt);
    assert!(shown(&rt));
    assert!(!testing::tap_waiting(&rt));
    assert_eq!(here(&rt), spot(CHAPTER_1, 0), "finger: never turned");
    // By mouse: a click on the folio's button isn't a press on the page, so it fires nothing.
    let mut rt = mac(CHAPTER_1);
    rt.pointer_move(790.0, 300.0);
    rt.pointer_down(790.0, 300.0);
    rt.pointer_up(790.0, 300.0);
    rt.frame(0.05);
    assert!(testing::tap_waiting(&rt));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rest(&mut rt);
    assert!(shown(&rt));
    assert_eq!(here(&rt), spot(CHAPTER_1, 0), "mouse: never turned");
}

/// A rotation with a drag under way cancels the drag, with no jump, and hides the scrubber (§4).
#[test]
fn a_rotation_mid_drag_cancels_it_with_no_jump() {
    let mut rt = testing::headless(testing::counting(services(CHAPTER_1)), (390.0, 844.0), 3.0);
    rt.set_titlebar_inset(0.0);
    rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    rest(&mut rt);
    testing::count_book(&mut rt);
    rest(&mut rt);
    show(&mut rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    rt.touch(1, TouchPhase::Started, x0, y, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Moved, x0 + 150.0, y, FRAME);
    rt.frame(FRAME);
    assert!(rt.state.book().is_some());
    rt.set_viewport((844.0, 390.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    rt.frame(FRAME);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, x0 + 150.0, y, 3.0 * FRAME);
    rest(&mut rt);
    assert!(!shown(&rt), "hidden by the rotation");
    assert_eq!(here(&rt).spine_index, CHAPTER_1, "no jump");
    assert_eq!(here(&rt).page, 0, "no jump");
}

/// Opening Aa hides the scrubber too (the ToC's is `opening_the_toc_hides_the_scrubber`; Ask AI's
/// chat is the same rule, `surface_open`, in `poll`).
#[test]
fn opening_aa_hides_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let aa = centre(&rt, "chrome-settings");
    click(&mut rt, aa);
    assert!(!shown(&rt));
}

/// A typography change re-paginates the page under it: the scrubber goes (§4), and so does closing
/// the book: a book opened after it starts with it hidden.
#[test]
fn a_typography_change_or_closing_the_book_hides_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let bigger = ook_core::Typography {
        font_size: ook_core::Typography::default().font_size + 25,
        ..ook_core::Typography::default()
    };
    testing::choose_typography(&mut rt, bigger);
    rest(&mut rt);
    assert!(!shown(&rt), "a typography change");
    show(&mut rt);
    testing::close_book(&mut rt);
    rest(&mut rt);
    assert!(!testing::scrubber_shown(&rt), "closing the book");
    assert_eq!(testing::folio_rect(&rt), [0.0; 4], "no folio left for the arbiter");
}

/// What a press on the page did besides hiding the scrubber: the page on screen, the links opened,
/// and the selection.
fn aftermath(rt: &mut Rt) -> (Spot, Vec<String>, Option<String>) {
    (here(rt), rt.take_url_requests(), rt.selected_text())
}

/// Decision 1: with the scrubber shown, a press on the page outside it only hides it. An edge tap
/// or click turns nothing, a tap or click on a link follows nothing (the chapter-2 link, and the
/// web link), a finger's swipe turns nothing, a long press selects nothing, and a wheel or a
/// trackpad swipe turns nothing (ADR-0005's outside dismissal, as the ToC's and Aa's).
#[test]
fn a_press_on_the_page_only_hides_the_scrubber() {
    type Press = Box<dyn Fn(&mut Rt)>;
    let link = |href: &'static str| {
        move |rt: &Rt| {
            let book = rt.state.book().unwrap();
            let page = &book.pages()[book.current()];
            let region = page.links.iter().find(|r| r.href.starts_with(href)).expect("the link");
            let [x, y, w, h] = region.fragments[0].rect;
            let [ox, oy] = testing::page_origin(rt);
            (ox + x + w / 2.0, oy + y + h / 2.0)
        }
    };
    let chapter_2 = link("chapter-2.xhtml");
    let web = link("http");
    let presses: Vec<(&str, Press)> = vec![
        ("an edge tap", Box::new(|rt| tap(rt, (790.0, 300.0)))),
        ("an edge click", Box::new(|rt| click(rt, (10.0, 300.0)))),
        (
            "a tap on a link",
            Box::new(move |rt| {
                let at = chapter_2(rt);
                tap(rt, at)
            }),
        ),
        (
            "a click on a web link",
            Box::new(move |rt| {
                let at = web(rt);
                click(rt, at)
            }),
        ),
        (
            "a finger swipe",
            Box::new(|rt| {
                rt.touch(1, TouchPhase::Started, 600.0, 300.0, 0.0);
                rt.frame(FRAME);
                for k in 1..=10 {
                    rt.touch(1, TouchPhase::Moved, 600.0 - 30.0 * k as f32, 300.0, k as f64 * FRAME);
                    rt.frame(FRAME);
                }
                rt.touch(1, TouchPhase::Ended, 300.0, 300.0, 11.0 * FRAME);
                rest(rt);
            }),
        ),
        (
            "a long press",
            Box::new(|rt| {
                let book = rt.state.book().unwrap();
                let page = &book.pages()[book.current()];
                let at = page.text.find("afraid").expect("a word") + 1;
                let [x, y, w, h] = page.rects[page.text[..at].chars().count()];
                let [ox, oy] = testing::page_origin(rt);
                let (x, y) = (ox + x + w / 2.0, oy + y + h / 2.0);
                rt.touch(1, TouchPhase::Started, x, y, 0.0);
                for _ in 0..72 {
                    rt.frame(FRAME);
                }
                rt.touch(1, TouchPhase::Ended, x, y, 72.0 * FRAME);
                rest(rt);
            }),
        ),
        (
            "a mouse wheel",
            Box::new(|rt| {
                // One roll: four sideways deltas 50 ms apart, 120 pt, a turn's three times over.
                rt.pointer_move(400.0, 300.0);
                let t = rt.clock() + 1.0;
                for k in 0..4 {
                    rt.wheel_event(
                        WheelEvent::new(30.0, 0.0)
                            .at(400.0, 300.0)
                            .time(Some(t + k as f64 * 0.05)),
                    );
                    rt.frame(0.05);
                }
                rest(rt);
            }),
        ),
        (
            "a trackpad swipe",
            Box::new(|rt| {
                rt.pointer_move(400.0, 300.0);
                for (phase, dx) in [
                    (GesturePhase::Began, 30.0),
                    (GesturePhase::Moved, 60.0),
                    (GesturePhase::Moved, 60.0),
                    (GesturePhase::Ended, 0.0),
                ] {
                    rt.wheel_event(WheelEvent::new(dx, 0.0).at(400.0, 300.0).phase(phase));
                    rt.frame(FRAME);
                }
                // Its coast, after the scrubber has gone.
                for _ in 0..4 {
                    rt.wheel_event(WheelEvent::new(40.0, 0.0).at(400.0, 300.0).momentum(true));
                    rt.frame(FRAME);
                }
                rest(rt);
            }),
        ),
    ];
    for (what, press) in presses {
        let mut rt = mac(CHAPTER_1);
        let before = aftermath(&mut rt);
        assert_eq!(before.0, spot(CHAPTER_1, 0));
        show(&mut rt);
        press(&mut rt);
        assert!(!shown(&rt), "{what} hid it");
        assert_eq!(aftermath(&mut rt), before, "{what} did something else too");
        // The same press with it hidden does what it does: the press above was a real one.
        if what != "a long press" && what != "a click on a web link" {
            press(&mut rt);
            assert_ne!(here(&rt), before.0, "{what}, hidden, turns or follows");
        }
    }
}

/// A wheel or a trackpad swipe over the group does nothing (§4): no turn, and it stays shown.
#[test]
fn a_wheel_over_the_scrubber_does_nothing() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let (x, y) = centre(&rt, "scrubber");
    rt.pointer_move(x, y);
    for k in 0..3 {
        rt.wheel_event(WheelEvent::new(60.0, 0.0).at(x, y).time(Some(k as f64 * 0.5)));
        rt.frame(0.2);
    }
    for (phase, dx) in [
        (GesturePhase::Began, 30.0),
        (GesturePhase::Moved, 60.0),
        (GesturePhase::Ended, 0.0),
    ] {
        rt.wheel_event(WheelEvent::new(dx, 0.0).at(x, y).phase(phase));
        rt.frame(FRAME);
    }
    rest(&mut rt);
    assert!(shown(&rt));
    assert_eq!(here(&rt), spot(CHAPTER_1, 0));
}

/// Shown, after its fade, the scrubber draws nothing: no frame and no wake for 10 s (#359's frames
/// at rest), on a counted book, and after a drag that was cancelled.
#[test]
fn the_scrubber_rests_at_0_frames() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    let still = |rt: &mut Rt, what: &str| {
        for _ in 0..30 {
            rt.frame(FRAME);
        }
        for frame in 0..600 {
            rt.frame(FRAME);
            assert!(
                !rt.animating && rt.wake_deadline().is_none(),
                "{what}: a frame asked for at frame {frame}: animating {}, wake {:?}",
                rt.animating,
                rt.wake_deadline()
            );
        }
    };
    still(&mut rt, "shown");
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    press_and_move(&mut rt, (x0, y), &[x0 + 80.0]);
    assert!(bubble(&rt).is_some(), "the bubble is up");
    still(&mut rt, "held mid-drag");
    key(&mut rt, Key::Escape);
    rt.pointer_up(x0 + 80.0, y);
    assert!(shown(&rt));
    still(&mut rt, "after a cancelled drag");
    // Opened by the keys and stepped (#363): its ring and each jump come to rest too.
    go_to_page(&mut rt);
    still(&mut rt, "focused by ⌥⌘G");
    for (k, what) in [
        (Key::Right, "after →"),
        (Key::PageDown, "after Page Down"),
        (Key::Home, "after Home"),
    ] {
        key(&mut rt, k);
        assert!(shown(&rt));
        still(&mut rt, what);
    }
    key(&mut rt, Key::Escape);
    still(&mut rt, "hidden by Escape, the folio focused");
}

/// A count that lands mid-drag waits for the release (§4): the drag keeps the track it started on,
/// so a release that began before the count still lands on a chapter's start.
#[test]
fn a_count_landing_mid_drag_keeps_the_drag_on_its_track() {
    let mut rt = open(testing::counting(services(CHAPTER_1)), MAC, 2.0);
    show(&mut rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    let to = track_x(&rt, 0.97);
    press_and_move(&mut rt, (x0, y), &[(x0 + to) / 2.0]);
    testing::count_book(&mut rt);
    assert!(testing::page_counts(&rt).is_some(), "counted mid-drag");
    rt.pointer_move(to, y);
    rt.frame(FRAME);
    rt.pointer_up(to, y);
    rest(&mut rt);
    assert!(!shown(&rt));
    assert_eq!(here(&rt).page, 0, "a chapter's start: {:?}", here(&rt));
    assert_ne!(here(&rt).spine_index, CHAPTER_1, "it moved");
}

/// The `book-scrubber` snap scene shows the scrubber before the book's first layout, and that
/// layout isn't a resize, so it stays shown (#362: `--snap --scene book-scrubber`).
#[test]
fn the_snap_scene_shows_the_scrubber() {
    let mut rt = testing::headless(services(CHAPTER_1), MAC, 2.0);
    testing::show_scrubber(&mut rt);
    rest(&mut rt);
    assert!(shown(&rt));
}

/// Text selected by a mouse drag: a click on the folio still shows the scrubber (the folio is off
/// the page, so rule 4 (a) doesn't take it), and Rune clears the selection, as a press off its
/// selection group does. (After a long press, Rune's selection menu takes the first press
/// anywhere, the chrome's buttons included: that's Rune's, and unchanged.)
#[test]
fn a_click_on_the_folio_with_text_selected_shows_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    let [ox, oy] = testing::page_origin(&rt);
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let k = page.text[..page.text.find("afraid").expect("a word")].chars().count();
    let [x, y, _, h] = page.rects[k];
    let [x2, ..] = page.rects[k + 5];
    let (from, to, line) = (ox + x + 1.0, ox + x2 + 3.0, oy + y + h / 2.0);
    rt.pointer_move(from, line);
    rt.pointer_down(from, line);
    rt.frame(FRAME);
    for i in 1..=10 {
        rt.pointer_move(from + (to - from) * i as f32 / 10.0, line);
        rt.frame(FRAME);
    }
    rt.pointer_up(to, line);
    rest(&mut rt);
    assert!(rt.selected_text().is_some(), "selected");
    let at = centre(&rt, "folio");
    click(&mut rt, at);
    assert!(shown(&rt));
    assert_eq!(rt.selected_text(), None);
    assert_eq!(here(&rt), spot(CHAPTER_1, 0));
}

/// The scrubber's glass, as drawn: its opacity and its rect.
fn glass_pose(rt: &Rt) -> Option<(f32, [f32; 4])> {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("scrubber"))?;
    Some((e.opacity * e.layer_opacity, e.rect))
}

/// It shows and goes with a fade and a 6 pt rise, within 200 ms (§4): partway on
/// the first frame after the folio's click, at rest by 200 ms; and the same back out on the next
/// click, gone by 200 ms. (Under Reduce Motion, at once: `preferences.rs`.)
#[test]
fn the_scrubber_fades_and_rises_in_and_out() {
    let mut rt = mac(CHAPTER_1);
    let (x, y) = centre(&rt, "folio");
    let press = |rt: &mut Rt| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(FRAME);
    };
    press(&mut rt);
    let (opacity, [_, first_y, ..]) = glass_pose(&rt).expect("drawn on the first frame");
    for _ in 0..12 {
        rt.frame(FRAME);
    }
    let (rest_opacity, [_, rest_y, ..]) = glass_pose(&rt).unwrap();
    assert!(opacity < 0.9, "fading in: {opacity}");
    assert!(
        first_y > rest_y && first_y <= rest_y + 6.0,
        "rising: {first_y} to {rest_y}"
    );
    assert_eq!(rest_opacity, 1.0, "at rest by 200 ms");
    press(&mut rt);
    let (opacity, _) = glass_pose(&rt).expect("still drawn, fading out");
    assert!(opacity < 1.0, "fading out: {opacity}");
    for _ in 0..12 {
        rt.frame(FRAME);
    }
    assert!(glass_pose(&rt).is_none(), "gone by 200 ms");
}

/// Before the count, a release in the stretch of the chapter on screen keeps the place (review
/// round 1): a small drag on the thumb from chapter 1's last page, or a tap on its own stretch,
/// doesn't go back to the chapter's start; the scrubber hides.
#[test]
fn before_the_count_a_release_in_the_chapter_on_screen_keeps_the_page() {
    let mut rt = mac(CHAPTER_1);
    let pages = rt.state.book().unwrap().pages().len();
    for _ in 1..pages {
        key(&mut rt, Key::Right);
    }
    let last = spot(CHAPTER_1, pages - 1);
    assert_eq!(here(&rt), last);
    assert!(testing::page_counts(&rt).is_none(), "not counted");
    show(&mut rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    press_and_move(&mut rt, (x0, y), &[x0 - 4.0, x0 - 10.0]);
    rt.pointer_up(x0 - 10.0, y);
    rest(&mut rt);
    assert!(!shown(&rt), "the release hides it");
    assert_eq!(here(&rt), last, "a 10 pt drag kept the page");
    show(&mut rt);
    let at = (thumb_x(&rt) - 30.0, track_y(&rt));
    tap(&mut rt, at);
    assert!(!shown(&rt));
    assert_eq!(here(&rt), last, "a tap on its own chapter's stretch kept the page");
}

/// A tap 20 pt beside the thumb, inside the 44 pt that a drag grabs it by, jumps to the point
/// tapped (review round 1: "a tap on the track jumps"), by finger and by mouse: before the count,
/// from chapter 2's start, 20 pt back is chapter 1's stretch, and it lands on chapter 1's start.
#[test]
fn a_tap_beside_the_thumb_jumps_there() {
    type Press = fn(&mut Rt, (f32, f32));
    for (what, press) in [("tap", tap as Press), ("click", click as Press)] {
        let mut rt = mac(CHAPTER_2);
        show(&mut rt);
        let at = (thumb_x(&rt) - 20.0, track_y(&rt));
        press(&mut rt, at);
        assert!(!shown(&rt), "{what}: hidden");
        assert_eq!(here(&rt), spot(CHAPTER_1, 0), "{what}: chapter 1's start");
    }
}

/// A press on the thumb's disc that never moves keeps the scrubber shown and jumps nowhere: a tap
/// or click on the thumb, and one that wobbles 2 pt (under the 4 pt slop).
#[test]
fn a_tap_on_the_thumb_keeps_it_shown() {
    for wobble in [0.0, 2.0] {
        for finger in [true, false] {
            let mut rt = counted(CHAPTER_2);
            let before = here(&rt);
            show(&mut rt);
            let (x, y) = (thumb_x(&rt) + 5.0, track_y(&rt));
            if finger {
                rt.touch(1, TouchPhase::Started, x, y, 0.0);
                rt.frame(FRAME);
                rt.touch(1, TouchPhase::Moved, x + wobble, y, FRAME);
                rt.frame(FRAME);
                rt.touch(1, TouchPhase::Ended, x + wobble, y, 2.0 * FRAME);
            } else {
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.frame(FRAME);
                rt.pointer_move(x + wobble, y);
                rt.frame(FRAME);
                rt.pointer_up(x + wobble, y);
            }
            rest(&mut rt);
            assert!(shown(&rt), "finger {finger}, wobble {wobble}: still shown");
            assert_eq!(here(&rt), before, "finger {finger}, wobble {wobble}: no jump");
        }
    }
}

/// The darkest pixel of the folio's words, or the lightest in Night: the pixel farthest from the
/// paper, a stroke.
fn folio_ink(rt: &Rt, shot: &(usize, Vec<u8>), paper: [u8; 3]) -> [u8; 3] {
    let [x, y, w, h] = rect(rt, "page-label");
    let d = |c: [u8; 3]| (0..3).map(|i| c[i].abs_diff(paper[i]) as u32).sum::<u32>();
    let mut best = paper;
    for py in 0..(h * 2.0) as usize {
        for px in 0..(w * 2.0) as usize {
            let p = pixel(shot, 2.0, (x + px as f32 / 2.0, y + py as f32 / 2.0));
            if d(p) > d(best) {
                best = p;
            }
        }
    }
    best
}

/// The look, from pixels (§4), one capture with it hidden and one shown per theme:
/// - the folio's words are in the accent's ink while it's shown, the quiet grey while hidden;
/// - the thumb's accent holds 3:1 against the glass round it, with its paper rim;
/// - the track before the thumb is filled in the accent, and after it is a hairline you can see
///   on the glass (picked against the glass: Night's is lighter than its paper).
#[test]
fn the_folio_thumb_and_track_are_drawn_as_specified() {
    let warmth = |c: [u8; 3]| c[0] as i32 - c[2] as i32;
    let close = |a: [u8; 3], b: [u8; 3], by: u8| (0..3).all(|i| a[i].abs_diff(b[i]) <= by);
    for theme in Theme::ALL {
        // Chapter 1's last page: a folio with words, and the thumb well along the track.
        let mut rt = mac(CHAPTER_1);
        testing::choose_theme(&mut rt, theme);
        let pages = rt.state.book().unwrap().pages().len();
        for _ in 1..pages {
            key(&mut rt, Key::Right);
        }
        let (paper, accent) = (theme.colors().0, theme.accent());
        let hidden = capture(&mut rt, "book");
        let closed = folio_ink(&rt, &hidden, paper);
        show(&mut rt);
        let shot = capture(&mut rt, "book");
        let open = folio_ink(&rt, &shot, paper);
        assert!(warmth(accent) > 30, "{theme:?}");
        assert!(
            warmth(open) > warmth(closed) + 30,
            "{theme:?}: folio open {open:?}, closed {closed:?}"
        );

        let (tx, ty) = centre(&rt, "scrubber-thumb");
        let thumb = pixel(&shot, 2.0, (tx, ty));
        assert!(
            close(thumb, accent, 3),
            "{theme:?}: the thumb is {thumb:?}, the accent {accent:?}"
        );
        let rim = pixel(&shot, 2.0, (tx, ty - 11.0));
        assert!(
            close(rim, paper, 6),
            "{theme:?}: the rim is {rim:?}, the paper {paper:?}"
        );
        // The glass beside the track, clear of the thumb and its shadow: above the track line.
        let [gx, gy, gw, _] = rect(&rt, "scrubber");
        let glass = pixel(&shot, 2.0, (gx + gw - 30.0, gy + 8.0));
        let ratio = crate::paper_and_glass::contrast(thumb, glass);
        assert!(
            ratio >= 3.0,
            "{theme:?}: the thumb is {ratio:.2}:1 on the glass {glass:?}"
        );

        let [x, y, w, h] = rect(&rt, "scrubber-track");
        let line = y + h / 2.0;
        assert!(tx - x > 40.0, "{theme:?}: room before the thumb");
        let before = pixel(&shot, 2.0, ((x + tx) / 2.0 - 12.0, line));
        assert!(close(before, accent, 8), "{theme:?}: before the thumb {before:?}");
        let after = pixel(&shot, 2.0, (x + w - 4.0, line));
        let beside = pixel(&shot, 2.0, (x + w - 4.0, line - 8.0));
        let seen = crate::paper_and_glass::contrast(after, beside);
        eprintln!("TRACK {theme:?}: after {after:?} on glass {beside:?}: {seen:.2}:1");
        assert!(
            warmth(after) < warmth(before) - 30,
            "{theme:?}: after the thumb {after:?}"
        );
        assert!(
            seen >= MIN_TRACK,
            "{theme:?}: the track after the thumb is {seen:.2}:1 on the glass"
        );
    }
}

/// The least the track after the thumb holds against the glass beside it: a hairline you see.
const MIN_TRACK: f32 = 1.2;

/// Under Increase Contrast the glass is opaque and the track after the thumb holds 3:1 on it, in
/// each theme (#327's rule for a control's part).
#[test]
fn under_increase_contrast_the_track_holds_3_to_1() {
    for theme in Theme::ALL {
        let mut rt = open(services(CHAPTER_2), MAC, 2.0);
        testing::choose_theme(&mut rt, theme);
        rt.set_system_increased_contrast(true);
        rest(&mut rt);
        show(&mut rt);
        let shot = capture(&mut rt, "book");
        let [x, y, w, h] = rect(&rt, "scrubber-track");
        let line = y + h / 2.0;
        let after = pixel(&shot, 2.0, (x + w - 4.0, line));
        let beside = pixel(&shot, 2.0, (x + w - 4.0, line - 8.0));
        let ratio = crate::paper_and_glass::contrast(after, beside);
        eprintln!("TRACK IC {theme:?}: {after:?} on {beside:?}: {ratio:.2}:1");
        assert!(ratio >= 3.0, "{theme:?}: {ratio:.2}:1 on the opaque glass {beside:?}");
    }
}

// ---- Keys, focus and VoiceOver (#363, spec #359 §4 and §6) ----

use rune::a11y::{Action, ActionData, Node, TreeUpdate};

use crate::paper_and_glass::{Shot, ring_along};

/// ⌥⌘G as the Mac sends it: Command with Option held, `g`.
const OPTION_COMMAND: Mods = Mods {
    shift: false,
    cmd: true,
    alt: true,
    ctrl: false,
    logo: true,
};

fn key_with(rt: &mut Rt, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rest(rt);
}

fn go_to_page(rt: &mut Rt) {
    key_with(rt, Key::Command('g'), OPTION_COMMAND);
}

fn focused(rt: &Rt) -> Option<&str> {
    rt.presented_focus_key()
}

/// `links.epub` on a narrow window, counted: more than ten pages, for a step of ten.
fn counted_narrow(spine: usize) -> Rt {
    let mut rt = open(testing::counting(services(spine)), (320.0, 480.0), 2.0);
    testing::count_book(&mut rt);
    settle(&mut rt);
    rt
}

/// The book-wide page number on screen, from 1 (counted).
fn number(rt: &Rt) -> usize {
    rt.state
        .book()
        .and_then(|b| b.book_page())
        .expect("a counted page")
        .number
}

/// The folio's words, as drawn.
fn folio_words(rt: &Rt) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("page-label"))
        .and_then(|e| e.text)
        .expect("the folio is on screen")
}

/// The ring's width and gap, in device pixels, along the ray out of `key`'s element: from the
/// top of its middle (`Up`) or the left of its middle.
#[derive(Clone, Copy)]
enum Side {
    Up,
    Left,
}

fn ring_of(rt: &Rt, shot: &Shot, scale: f32, key: &str, side: Side, theme: Theme) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    let (edge, dir) = match side {
        Side::Up => ((x + w / 2.0, y), (0.0, -1.0)),
        Side::Left => ((x, y + h / 2.0), (-1.0, 0.0)),
    };
    ring_along(shot, scale, edge, dir, theme.accent())
}

/// 2 pt of accent with a 3 pt gap, within a device pixel (#324, #327).
fn assert_ring(rt: &Rt, shot: &Shot, scale: f32, key: &str, side: Side, case: &str) {
    let (width, gap) = ring_of(rt, shot, scale, key, side, Theme::Day);
    assert!(
        (width - 2.0 * scale).abs() <= 1.0 && (gap - 3.0 * scale).abs() <= 1.0,
        "{case}: the ring round {key} is {width:.2} px wide with a {gap:.2} px gap at {scale}×"
    );
}

fn assert_no_ring(rt: &Rt, shot: &Shot, scale: f32, key: &str, side: Side, case: &str) {
    let (width, _) = ring_of(rt, shot, scale, key, side, Theme::Day);
    assert!(
        width < scale * 0.5,
        "{case}: a ring round {key} ({width:.2} px of accent)"
    );
}

/// Tab until `target` has the focus (at most 12 stops).
fn tab_to(rt: &mut Rt, target: &str) {
    for _ in 0..12 {
        if focused(rt) == Some(target) {
            return;
        }
        key(rt, Key::Tab);
    }
    assert_eq!(focused(rt), Some(target), "Tab never reached {target}");
}

/// ⌥⌘G (decision 2) opens the scrubber from anywhere on the book screen with the focus on it and
/// its ring round the thumb, 2 pt with a 3 pt gap, since the keys moved the focus (#351); with the
/// scrubber already shown it moves the focus there. A click on the folio shows it with the focus
/// where it was and no ring.
#[test]
fn option_command_g_opens_the_scrubber_focused() {
    let mut rt = counted(CHAPTER_1);
    // A click opens it with no focus on it and no ring.
    show(&mut rt);
    assert_ne!(focused(&rt), Some("scrubber-slider"), "a click leaves the focus");
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 2.0, "scrubber-thumb", Side::Up, "opened by a click");
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt), "Escape hides the scrubber a click opened");

    go_to_page(&mut rt);
    assert!(shown(&rt), "⌥⌘G shows it");
    assert_eq!(focused(&rt), Some("scrubber-slider"));
    let shot = capture(&mut rt, "book");
    assert_ring(&rt, &shot, 2.0, "scrubber-thumb", Side::Up, "after ⌥⌘G");
    // The ring is the thumb's: the slider's own box, 44 pt tall, draws none.
    assert_no_ring(&rt, &shot, 2.0, "scrubber-slider", Side::Up, "round the slider");

    // Shown already: the focus comes back to it after Tab took it away.
    key(&mut rt, Key::Tab);
    assert_ne!(focused(&rt), Some("scrubber-slider"));
    go_to_page(&mut rt);
    assert!(shown(&rt) && focused(&rt) == Some("scrubber-slider"));
}

/// ⌘G stays Find Next (decision 2), and ⇧⌥⌘G isn't it either.
#[test]
fn command_g_alone_does_not_open_the_scrubber() {
    let mut rt = mac(CHAPTER_1);
    key_with(
        &mut rt,
        Key::Command('g'),
        Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    );
    assert!(!shown(&rt), "⌘G");
    key_with(
        &mut rt,
        Key::Command('g'),
        Mods {
            shift: true,
            ..OPTION_COMMAND
        },
    );
    assert!(!shown(&rt), "⇧⌥⌘G");
}

/// ⌥⌘G does nothing with the chat open (it holds the keys), nor with the ToC or Aa open (surfaces
/// are exclusive).
#[test]
fn option_command_g_does_nothing_over_a_surface() {
    let mut rt = crate::chat::mac_with(crate::chat::keyed(), []);
    crate::chat::open_chat(&mut rt);
    go_to_page(&mut rt);
    assert!(!shown(&rt), "with the chat open");
    key(&mut rt, Key::Escape);
    for opener in ["chrome-toc", "chrome-settings"] {
        let at = centre(&rt, opener);
        click(&mut rt, at);
        go_to_page(&mut rt);
        assert!(!shown(&rt), "with {opener} open");
        key(&mut rt, Key::Escape);
    }
    go_to_page(&mut rt);
    assert!(shown(&rt), "with nothing open");
}

/// The folio is a Tab stop after the page, then the scrubber while it's shown (§4's tab order):
/// Tab from the page lands on the folio, with its ring (a 12 pt radius, 2 pt, 3 pt out), then on
/// the scrubber, then the chrome again. Return and Space on the folio open it with the focus on
/// the thumb and its ring; the same again hides it, keeping the focus on the folio.
#[test]
fn return_on_the_focused_folio_opens_the_scrubber_focused() {
    for press in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = counted(CHAPTER_1);
        tab_to(&mut rt, "page-0");
        key(&mut rt, Key::Tab);
        assert_eq!(focused(&rt), Some("folio"), "Tab after the page");
        let shot = capture(&mut rt, "book");
        assert_ring(&rt, &shot, 2.0, "folio", Side::Left, "Tab onto the folio");

        key(&mut rt, press.clone());
        assert!(shown(&rt), "{press:?} on the folio shows it");
        assert_eq!(focused(&rt), Some("scrubber-slider"), "{press:?}: focus on the slider");
        assert_eq!(here(&rt), spot(CHAPTER_1, 0), "{press:?} turned nothing");
        let shot = capture(&mut rt, "book");
        assert_ring(&rt, &shot, 2.0, "scrubber-thumb", Side::Up, "opened by the keys");

        // Tab goes on to the chrome, the scrubber stays.
        key(&mut rt, Key::Tab);
        assert!(shown(&rt) && focused(&rt) != Some("scrubber-slider"));
        // Back to the folio: the same key hides it, and the folio keeps the focus.
        tab_to(&mut rt, "folio");
        key(&mut rt, press.clone());
        if shown(&rt) {
            // Tab from the chrome reached the folio before the scrubber's own stop, never after.
            panic!("{press:?} on the folio left it shown");
        }
        assert_eq!(focused(&rt), Some("folio"));
    }
}

/// Tab order (§4): the page's Next page, the folio, the scrubber, then round to the chrome.
#[test]
fn the_scrubber_is_a_tab_stop_after_the_folio() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    tab_to(&mut rt, "page-0");
    let mut seen = Vec::new();
    for _ in 0..3 {
        key(&mut rt, Key::Tab);
        seen.push(focused(&rt).map(str::to_owned));
    }
    assert_eq!(
        seen,
        [Some("folio"), Some("scrubber-slider"), Some("chrome-close")].map(|k| k.map(str::to_owned)),
        "Tab from the page"
    );
}

/// ←/→ step one page, as a jump with no slide that keeps the scrubber shown: the page, the folio and
/// the thumb follow, and the focus stays on the slider.
#[test]
fn arrow_on_the_focused_scrubber_steps_one_page_and_stays() {
    let mut rt = counted(CHAPTER_1);
    go_to_page(&mut rt);
    let (n, thumb, words) = (number(&rt), thumb_x(&rt), folio_words(&rt));
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    // Its first frame: no slide (the page is where it lands), and still shown.
    rt.frame(0.0);
    assert!(shown(&rt), "stays shown");
    let [x, ..] = rect(&rt, &format!("page-{}", here(&rt).page));
    assert_eq!(
        x,
        rect(&rt, "book")[0],
        "a jump, not a slide: the page is at the window's left"
    );
    rest(&mut rt);
    assert_eq!(number(&rt), n + 1, "one page on");
    assert!(thumb_x(&rt) > thumb, "the thumb follows");
    assert_ne!(folio_words(&rt), words, "the folio follows");
    assert_eq!(focused(&rt), Some("scrubber-slider"));
    key(&mut rt, Key::Right);
    assert_eq!(number(&rt), n + 2, "and on, with the scrubber still shown");
    key(&mut rt, Key::Left);
    key(&mut rt, Key::Left);
    assert_eq!(number(&rt), n, "←← back");
    assert!(shown(&rt));
}

/// Page Down and Page Up jump ten pages, Home and End to the book's ends; Down and Up step one.
#[test]
fn page_down_on_the_focused_scrubber_jumps_ten() {
    let mut rt = counted_narrow(0);
    let total = rt.state.book().and_then(|b| b.book_page()).expect("counted").total;
    assert!(total > 11, "the fixture has more than ten pages: {total}");
    go_to_page(&mut rt);
    assert_eq!(number(&rt), 1);
    key(&mut rt, Key::PageDown);
    assert_eq!(number(&rt), 11, "ten pages on");
    assert!(shown(&rt), "and still shown");
    key(&mut rt, Key::PageUp);
    assert_eq!(number(&rt), 1, "ten back");
    key(&mut rt, Key::End);
    assert_eq!(number(&rt), total, "End");
    key(&mut rt, Key::Right);
    assert_eq!(number(&rt), total, "→ past the end stays");
    key(&mut rt, Key::Home);
    assert_eq!(number(&rt), 1, "Home");
    key(&mut rt, Key::Down);
    assert_eq!(number(&rt), 1, "↓ is back a page, clamped");
    key(&mut rt, Key::Up);
    assert_eq!(number(&rt), 2, "↑");
}

/// Before the count lands each step is a chapter: →, Page Down, End.
#[test]
fn before_the_count_each_step_is_a_chapter() {
    let mut rt = mac(0);
    go_to_page(&mut rt);
    assert!(rt.state.book().and_then(|b| b.book_page()).is_none(), "not counted");
    key(&mut rt, Key::Right);
    assert_eq!(here(&rt), spot(CHAPTER_1, 0), "→ is a chapter");
    assert!(shown(&rt));
    key(&mut rt, Key::End);
    assert_eq!(here(&rt), spot(ENDNOTES, 0), "End is the last chapter");
    key(&mut rt, Key::Home);
    assert_eq!(here(&rt), spot(0, 0), "Home is the first");
}

/// Opened by ⌥⌘G, a still press on the thumb is a drag with its bubble (#364): Escape cancels the
/// drag (the bubble goes, nothing jumps, the scrubber stays); a second Escape hides it and puts the
/// focus on the folio, since the keys opened it, though the press took the focus off the slider.
/// No ring: the press was a pointer's, which hides rings until the next Tab (#351).
#[test]
fn escape_after_a_still_press_from_the_keys_cancels_then_hides() {
    let mut rt = counted(CHAPTER_1);
    go_to_page(&mut rt);
    let before = here(&rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_some(), "the still press shows the bubble");
    key(&mut rt, Key::Escape);
    assert!(bubble(&rt).is_none(), "Escape cancelled the drag: the bubble went");
    assert!(shown(&rt), "and the scrubber stays");
    rt.pointer_up(x0, y);
    rest(&mut rt);
    assert_eq!(here(&rt), before, "no jump");
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt), "the second Escape hides it");
    assert_eq!(focused(&rt), Some("folio"), "the folio has the focus");
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 2.0, "folio", Side::Left, "after a pointer press");
    // The next Tab rings again: Shift+Tab back onto the folio from the slider's absence.
    key(&mut rt, Key::Tab);
    key_with(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(focused(&rt), Some("folio"));
    let shot = capture(&mut rt, "book");
    assert_ring(&rt, &shot, 2.0, "folio", Side::Left, "after Tab");
}

/// Escape hides the scrubber and focuses the folio, ringed as the keys that brought it there had
/// it. Escape with it shown by a click only hides it, and Space then turns.
#[test]
fn escape_hides_and_focuses_the_folio() {
    let mut rt = counted(CHAPTER_1);
    go_to_page(&mut rt);
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt), "hidden");
    assert_eq!(focused(&rt), Some("folio"), "the folio has the focus");
    let shot = capture(&mut rt, "book");
    assert_ring(&rt, &shot, 2.0, "folio", Side::Left, "after Escape");

    // Opened by a click, Escape only hides it: the focus stays where it was (nowhere), so Space
    // then turns the page rather than pressing the folio again.
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt), "hidden");
    assert_eq!(focused(&rt), None, "no focus handed to the folio");
    key(&mut rt, Key::Text(" ".into()));
    assert!(!shown(&rt), "Space didn't press the folio");
    assert_eq!(here(&rt), spot(CHAPTER_1, 1), "Space turned");
}

/// Space with nothing focused still turns the page and hides a shown scrubber; with the slider
/// focused it turns nothing and leaves the scrubber shown (§4).
#[test]
fn space_turns_unless_the_scrubber_has_the_focus() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    key(&mut rt, Key::Text(" ".into()));
    assert!(!shown(&rt), "hidden");
    assert_eq!(here(&rt), spot(CHAPTER_1, 1), "turned");

    go_to_page(&mut rt);
    key(&mut rt, Key::Text(" ".into()));
    assert!(shown(&rt), "Space on the slider leaves it shown");
    assert_eq!(here(&rt), spot(CHAPTER_1, 1), "and turns nothing");
}

/// iOS draws no ring, hardware keyboard or not (#351): ⌥⌘G still moves the focus to the slider,
/// and nothing is drawn round the thumb nor, after Tab, round the folio.
#[test]
fn ios_draws_no_ring_round_the_folio_or_the_thumb() {
    let mut rt = open(
        Services {
            ios: true,
            ..counting_services(CHAPTER_1)
        },
        (390.0, 844.0),
        3.0,
    );
    rt.set_titlebar_inset(0.0);
    rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    testing::count_book(&mut rt);
    rest(&mut rt);
    go_to_page(&mut rt);
    assert_eq!(focused(&rt), Some("scrubber-slider"));
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 3.0, "scrubber-thumb", Side::Up, "iOS, after ⌥⌘G");
    key(&mut rt, Key::Escape);
    assert_eq!(focused(&rt), Some("folio"));
    let shot = capture(&mut rt, "book");
    assert_no_ring(&rt, &shot, 3.0, "folio", Side::Left, "iOS, the folio focused");
}

fn counting_services(spine: usize) -> Services {
    testing::counting(services(spine))
}

// ---- VoiceOver ----

fn tree_node<'a>(tree: &'a TreeUpdate, key: &str) -> &'a Node {
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .map(|(_, n)| n)
        .unwrap_or_else(|| panic!("no node {key}"))
}

fn native_focus(rt: &Rt) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .and_then(|(_, n)| n.author_id().map(str::to_string))
}

/// The folio is a button, whose label says where you are and what it does, with its expanded
/// state, in the tree both ways; VoiceOver's activation of it shows the scrubber and moves
/// VoiceOver's focus to the slider; hidden again, the label says Show.
#[test]
fn the_folio_button_is_labelled_and_activating_it_focuses_the_slider() {
    let mut rt = counted(CHAPTER_1);
    let n = number(&rt);
    let total = rt.state.book().and_then(|b| b.book_page()).unwrap().total;
    let tree = rt.accessibility_tree();
    let folio = tree_node(&tree, "folio");
    assert_eq!(folio.role(), rune::a11y::Role::Button);
    assert_eq!(
        folio.label(),
        Some(format!("Page {n} of {total}. Show page scrubber").as_str())
    );
    assert_eq!(folio.is_expanded(), Some(false));

    assert!(
        rt.accessibility_action("folio", Action::Click, None),
        "Rune took the activation"
    );
    rest(&mut rt);
    assert!(shown(&rt), "shown");
    assert_eq!(
        native_focus(&rt).as_deref(),
        Some("scrubber-slider"),
        "VoiceOver is on the slider"
    );
    let tree = rt.accessibility_tree();
    let folio = tree_node(&tree, "folio");
    assert_eq!(
        folio.label(),
        Some(format!("Page {n} of {total}. Hide page scrubber").as_str())
    );
    assert_eq!(folio.is_expanded(), Some(true));

    // VoiceOver's escape gesture is Escape: hidden, and the focus back on the folio.
    key(&mut rt, Key::Escape);
    assert!(!shown(&rt));
    assert_eq!(native_focus(&rt).as_deref(), Some("folio"));
}

/// While counting the folio button's label is the chapter's part (the pages after this one); on a
/// one-page chapter just the action.
#[test]
fn the_folio_button_names_the_chapter_while_counting() {
    let rt = mac(CHAPTER_1);
    let pages = rt.state.book().unwrap().pages().len();
    assert!(pages > 2, "a chapter of several pages: {pages}");
    let tree = rt.accessibility_tree();
    assert_eq!(
        tree_node(&tree, "folio").label(),
        Some(format!("{} pages left in chapter. Show page scrubber", pages - 1).as_str())
    );
    let rt = mac(0);
    let pages = rt.state.book().unwrap().pages().len();
    assert_eq!(pages, 1, "the contents page is one page");
    let tree = rt.accessibility_tree();
    assert_eq!(tree_node(&tree, "folio").label(), Some("Show page scrubber"));
}

fn slider_action(rt: &mut Rt, action: Action, data: Option<ActionData>) -> bool {
    let ok = rt.accessibility_action("scrubber-slider", action, data);
    rest(rt);
    ok
}

/// The slider: `role="slider"` labelled "Go to page", the value in words (`Page 124 of 380,
/// chapter`), its range in pages; VoiceOver's increment and decrement step a page and keep it
/// shown, announced as a turn is, and its set value goes to a page.
#[test]
fn the_slider_is_adjustable_by_voiceover() {
    let mut rt = counted(CHAPTER_1);
    go_to_page(&mut rt);
    let n = number(&rt);
    let total = rt.state.book().and_then(|b| b.book_page()).unwrap().total;
    let tree = rt.accessibility_tree();
    let slider = tree_node(&tree, "scrubber-slider");
    assert_eq!(slider.role(), rune::a11y::Role::Slider);
    assert_eq!(slider.label(), Some("Go to page"));
    let value = slider.value().expect("a value in words").to_owned();
    assert!(value.starts_with(&format!("Page {n} of {total}, ")), "{value}");
    assert_eq!(slider.numeric_value(), Some((n - 1) as f64));
    assert_eq!(slider.max_numeric_value(), Some((total - 1) as f64));

    assert!(slider_action(&mut rt, Action::Increment, None));
    assert_eq!(number(&rt), n + 1, "Increment");
    assert!(shown(&rt), "stays shown");
    let announced = {
        let tree = rt.accessibility_tree();
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == rune::a11y::Role::Status)
            .and_then(|(_, node)| node.label().map(|l| l.trim_end_matches('\u{200b}').to_owned()))
    };
    assert_eq!(
        announced,
        Some(format!("Page {} of {total}", n + 1)),
        "announced as a turn is"
    );
    assert_eq!(
        native_focus(&rt).as_deref(),
        Some("scrubber-slider"),
        "VoiceOver stays on the slider"
    );
    assert!(slider_action(&mut rt, Action::Decrement, None));
    assert_eq!(number(&rt), n, "Decrement");
    assert!(slider_action(
        &mut rt,
        Action::SetValue,
        Some(ActionData::NumericValue(5.0))
    ));
    assert_eq!(number(&rt), 6, "set value 5 is page 6");
    assert!(shown(&rt));
}

/// Before the count the value is the chapter's, and a step is a chapter.
#[test]
fn before_the_count_the_slider_says_the_chapter() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let tree = rt.accessibility_tree();
    assert_eq!(
        tree_node(&tree, "scrubber-slider").value(),
        Some("Chapter I, chapter 2 of 4"),
        "the ToC's label, then the chapter's ordinal"
    );
    assert!(slider_action(&mut rt, Action::Increment, None));
    assert_eq!(here(&rt), spot(CHAPTER_2, 0), "a chapter");
    assert!(shown(&rt));
}

/// The scrubber's accessibility tree, shown over a counted book (`a11y/book_scrubber.json`).
#[test]
fn a11y_book_scrubber() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/book_scrubber.json",
        &rt.accessibility_json(),
    );
}

// ---- The preview bubble (#364, spec #359 §5) ----

fn bubble(rt: &Rt) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("scrubber-bubble"))
}

fn bubble_lines(rt: &Rt) -> [String; 2] {
    let line = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap_or_else(|| panic!("no {key}"))
    };
    [line("scrubber-bubble-page"), line("scrubber-bubble-chapter")]
}

/// Grabs the thumb (or, in a drag under way, carries it on) and drags it to `fraction` of the
/// track, not let go.
fn drag_to(rt: &mut Rt, fraction: f32) {
    let (x0, y) = (thumb_x(rt), track_y(rt));
    let to = track_x(rt, fraction);
    if bubble(rt).is_some() {
        for x in [(x0 + to) / 2.0, to] {
            rt.pointer_move(x, y);
            rt.frame(FRAME);
        }
    } else {
        press_and_move(rt, (x0, y), &[(x0 + to) / 2.0, to]);
    }
    rt.frame(0.3);
}

/// §5: the bubble shows from the first move of a drag until the release or a cancel, and not for a
/// track tap, which jumps without one. Its lines are the page and the chapter under the thumb
/// (`Page n of N`, the chapter's label), and it's hidden from accessibility.
#[test]
fn the_bubble_shows_only_during_a_drag_with_the_page_and_the_chapter() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    assert!(bubble(&rt).is_none(), "none before a drag");
    let total: u32 = testing::page_counts(&rt).unwrap().iter().sum();
    // Beside the thumb's disc (but within its grab), a press may be a tap: none until it moves.
    let (x0, y) = (thumb_x(&rt) + 18.0, track_y(&rt));
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_none(), "none on a press beside the thumb");
    let far = track_x(&rt, 1.0);
    for x in [(x0 + far) / 2.0, far] {
        rt.pointer_move(x, y);
        rt.frame(FRAME);
    }
    rt.frame(0.3);
    let b = bubble(&rt).expect("shown while dragging");
    assert!(b.rect[2] <= 280.0);
    assert_eq!(
        bubble_lines(&rt),
        [format!("Page {total} of {total}"), "Endnotes".to_owned()],
        "the book's last page and its chapter"
    );
    drag_to(&mut rt, 0.0);
    assert_eq!(bubble_lines(&rt)[0], format!("Page 1 of {total}"));
    // The bubble and its lines are out of the accessibility tree; the slider's value says it.
    let tree = rt.accessibility_tree();
    let named: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|(_, n)| n.author_id())
        .filter(|id| id.starts_with("scrubber-bubble"))
        .collect();
    assert!(named.is_empty(), "in the tree: {named:?}");
    // Release: it goes with the scrubber at once.
    rt.pointer_up(track_x(&rt, 0.0), y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_none(), "gone at the release");
    // A cancel (Escape) takes it away and leaves the scrubber.
    show(&mut rt);
    drag_to(&mut rt, 0.5);
    assert!(bubble(&rt).is_some());
    key(&mut rt, Key::Escape);
    assert!(bubble(&rt).is_none(), "gone at the cancel");
    assert!(shown(&rt));
    rt.pointer_up(0.0, 0.0);
    // A tap on the track jumps with no bubble at any frame.
    let at = (track_x(&rt, 0.9), track_y(&rt));
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    for _ in 0..3 {
        rt.frame(FRAME);
        assert!(bubble(&rt).is_none(), "a tap shows none");
    }
    rt.pointer_up(at.0, at.1);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_none());
}

/// Before the count the bubble is the chapter's label, then "Chapter n of M".
#[test]
fn before_the_count_the_bubble_names_the_chapter_twice() {
    let mut rt = open(testing::counting(services(CHAPTER_1)), MAC, 2.0);
    show(&mut rt);
    drag_to(&mut rt, 0.99);
    let [first, second] = bubble_lines(&rt);
    assert_eq!(second, "Chapter 4 of 4");
    assert!(!first.starts_with("Page"), "{first}");
}

/// §5: centred on the thumb, 8 pt above the group, at most 280 wide, and held within the group's
/// ends at both ends of the track, at the phone's and the Mac's sizes.
#[test]
fn the_bubble_stays_within_the_group_at_both_ends_of_the_track() {
    for (size, scale, insets, band) in displays() {
        let mut rt = displayed(size, scale, insets, band);
        show(&mut rt);
        let [gx, gy, gw, _] = rect(&rt, "scrubber");
        for fraction in [0.0, 0.5, 1.0] {
            drag_to(&mut rt, fraction);
            let b = bubble(&rt).unwrap_or_else(|| panic!("{size:?} {fraction}: no bubble"));
            let [bx, by, bw, bh] = b.rect;
            let thumb = thumb_x(&rt);
            let what = format!("{size:?} at {fraction}");
            assert!(bw <= 280.0 && bw <= gw, "{what}: {bw} wide");
            assert!(
                bx >= gx - 0.01 && bx + bw <= gx + gw + 0.01,
                "{what}: {bx}+{bw} in {gx}+{gw}"
            );
            assert!(
                (by + bh + 8.0 - gy).abs() < 0.01,
                "{what}: {} above the group",
                gy - by - bh
            );
            // Centred on the thumb wherever the group's ends allow.
            let room = thumb - bw / 2.0 >= gx && thumb + bw / 2.0 <= gx + gw;
            if room {
                assert!((bx + bw / 2.0 - thumb).abs() < 0.01, "{what}: not centred");
            }
            if fraction == 0.5 {
                assert!(room, "{what}: the middle has room");
            } else {
                let flush = if fraction == 0.0 { bx - gx } else { gx + gw - bx - bw };
                assert!(flush.abs() < 0.01, "{what}: flush with the group's end");
            }
            assert!(by >= 0.0, "{what}: on the page");
            // Cancelled, the thumb goes back: each end is reached from the same place.
            key(&mut rt, Key::Escape);
            rt.pointer_up(0.0, 0.0);
        }
        key(&mut rt, Key::Escape);
        rt.pointer_up(0.0, 0.0);
    }
}

/// The bubble as drawn: its opacity and its rect.
fn bubble_pose(rt: &Rt) -> Option<(f32, [f32; 4])> {
    bubble(rt).map(|e| (e.opacity * e.layer_opacity, e.rect))
}

/// Presses the thumb and moves it a little: the drag's first move, one frame after it.
fn start_drag(rt: &mut Rt) {
    let (x0, y) = (thumb_x(rt), track_y(rt));
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    rt.pointer_move(x0 + 40.0, y);
    rt.frame(FRAME);
}

/// §5 and Reduce Motion: the bubble fades in as a drag starts, within 200 ms, and then asks for no
/// frame; under Reduce Motion it's at rest on the drag's first frame. Either way the thumb is under
/// the pointer on every frame (it never springs), and the bubble goes on the first frame after the
/// release.
#[test]
fn reduce_motion_shows_the_bubble_at_once() {
    for reduced in [false, true] {
        let mut rt = counted(CHAPTER_1);
        rt.set_system_reduced_motion(reduced);
        rest(&mut rt);
        show(&mut rt);
        // Beside the disc, so the bubble comes with the first move, not the press.
        let (x0, y) = (thumb_x(&rt) + 18.0, track_y(&rt));
        let to = track_x(&rt, 0.5) + 18.0;
        let want = to - 18.0;
        rt.pointer_move(x0, y);
        rt.pointer_down(x0, y);
        rt.frame(FRAME);
        rt.pointer_move(to, y);
        rt.frame(FRAME);
        let (first, rect) = bubble_pose(&rt).expect("drawn on the drag's first frame");
        let mut opacities = vec![first];
        for frame in 0..14 {
            assert!(
                (thumb_x(&rt) - want).abs() < 0.01,
                "reduced {reduced}, frame {frame}: the thumb at {}",
                thumb_x(&rt)
            );
            rt.frame(FRAME);
            let (opacity, now) = bubble_pose(&rt).unwrap();
            assert_eq!(now, rect, "reduced {reduced}: the bubble moved on its own");
            opacities.push(opacity);
        }
        assert_eq!(
            *opacities.last().unwrap(),
            1.0,
            "reduced {reduced}: at rest by 250 ms: {opacities:?}"
        );
        if reduced {
            assert_eq!(first, 1.0, "Reduce Motion: no fade");
        } else {
            assert!(first < 0.5, "a fade in: {opacities:?}");
        }
        for frame in 0..60 {
            rt.frame(FRAME);
            assert!(
                !rt.animating && rt.wake_deadline().is_none(),
                "reduced {reduced}: a frame at {frame} after the fade"
            );
        }
        // A later move: the thumb and the bubble follow it in its own frame, on no spring.
        let [bx, ..] = rect;
        rt.pointer_move(to + 30.0, y);
        rt.frame(FRAME);
        let (_, [moved, ..]) = bubble_pose(&rt).unwrap();
        assert!(
            (thumb_x(&rt) - (want + 30.0)).abs() < 0.01,
            "reduced {reduced}: the thumb on a later move"
        );
        assert!(
            (moved - (bx + 30.0)).abs() < 0.01,
            "reduced {reduced}: the bubble at {moved}, not {}",
            bx + 30.0
        );
        rt.pointer_up(track_x(&rt, 0.3), track_y(&rt));
        rt.frame(FRAME);
        assert!(bubble(&rt).is_none(), "reduced {reduced}: gone on the first frame");
    }
}

/// §4 and §5: a press on the thumb's disc starts a drag at once, so its bubble shows from the press
/// on, before any move: the page and chapter on screen. Let go where it went down, it's a tap on
/// the thumb: the bubble goes and the scrubber stays. Escape after such a press cancels it the
/// same way. (A press beside the disc waits for the slop: the test above, and a track tap shows
/// none: `the_bubble_shows_only_during_a_drag_…`.)
#[test]
fn a_press_on_the_thumb_shows_the_bubble_at_once() {
    let mut rt = counted(CHAPTER_1);
    show(&mut rt);
    let total: u32 = testing::page_counts(&rt).unwrap().iter().sum();
    let before = here(&rt);
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_some(), "shown on the press");
    let book = rt.state.book().unwrap().book_page().unwrap();
    assert_eq!(bubble_lines(&rt)[0], format!("Page {} of {total}", book.number));
    assert!((thumb_x(&rt) - x0).abs() < 0.01, "the thumb didn't move");
    rt.pointer_up(x0, y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_none(), "gone at the release");
    assert!(shown(&rt), "a tap on the thumb keeps the scrubber");
    assert_eq!(here(&rt), before, "and jumps nowhere");
    rest(&mut rt);
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    assert!(bubble(&rt).is_some());
    key(&mut rt, Key::Escape);
    assert!(bubble(&rt).is_none(), "gone at Escape");
    assert!(shown(&rt), "Escape cancelled the drag, and the scrubber stays");
    rt.pointer_up(x0, y);
    rest(&mut rt);
    assert_eq!(here(&rt), before);
}

/// The hit bounds of the scrubber's parts and the bubble, and whether each blurs, as drawn.
fn comfort_state(rt: &Rt) -> Vec<(String, [f32; 4], f32, f32)> {
    ["scrubber", "scrubber-track", "scrubber-thumb", "scrubber-bubble"]
        .iter()
        .map(|k| {
            let e = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(k))
                .unwrap_or_else(|| panic!("{k} isn't drawn"));
            (k.to_string(), e.rect, e.backdrop_blur, e.fill.a)
        })
        .collect()
}

/// Reduce Transparency (and Increase Contrast), toggled mid-drag: the group and the bubble stop
/// blurring and fill opaque, in place (the same rects, the drag still on its thumb), and blur
/// again when it's off.
#[test]
fn the_scrubber_and_its_bubble_go_opaque_in_place_mid_drag() {
    for opaque in ["Reduce Transparency", "Increase Contrast"] {
        let set = |rt: &mut Rt, on: bool| {
            match opaque {
                "Reduce Transparency" => rt.set_system_reduced_transparency(on),
                _ => rt.set_system_increased_contrast(on),
            };
            rest(rt);
        };
        let mut rt = counted(CHAPTER_1);
        show(&mut rt);
        start_drag(&mut rt);
        rest_drag(&mut rt);
        let before = comfort_state(&rt);
        for (k, _, blur, alpha) in before
            .iter()
            .filter(|(k, ..)| k == "scrubber" || k == "scrubber-bubble")
        {
            assert_eq!((*blur, *alpha < 1.0), (20.0, true), "{k}: glass at first");
        }
        let preview = bubble_lines(&rt);
        set(&mut rt, true);
        let solid = comfort_state(&rt);
        for ((k, rect, blur, alpha), (_, was, ..)) in solid.iter().zip(&before) {
            let same = rect.iter().zip(was).all(|(a, b)| (a - b).abs() < 0.05);
            assert!(same, "{opaque}: {k} moved: {rect:?} from {was:?}");
            if k == "scrubber" || k == "scrubber-bubble" {
                assert_eq!(
                    (*blur, *alpha),
                    (0.0, 1.0),
                    "{opaque}: {k} is {blur} blur, fill {alpha}"
                );
            }
        }
        assert_eq!(bubble_lines(&rt), preview, "{opaque}: the drag went on");
        set(&mut rt, false);
        let back = comfort_state(&rt);
        for ((k, rect, blur, alpha), (_, was, wb, wa)) in back.iter().zip(&before) {
            let same = rect.iter().zip(was).all(|(a, b)| (a - b).abs() < 0.05);
            assert!(same && (blur, alpha) == (wb, wa), "{opaque}: {k} didn't come back");
        }
        // Toggled before a drag starts: the bubble comes up opaque.
        rt.pointer_up(track_x(&rt, 0.3), track_y(&rt));
        rest(&mut rt);
        set(&mut rt, true);
        show(&mut rt);
        start_drag(&mut rt);
        let b = bubble(&rt).expect("bubble");
        assert_eq!(
            (b.backdrop_blur, b.fill.a),
            (0.0, 1.0),
            "{opaque}: a bubble drawn opaque"
        );
    }
}

/// Frames enough for the fades to run out while the pointer is still down.
fn rest_drag(rt: &mut Rt) {
    for _ in 0..14 {
        rt.frame(FRAME);
    }
}

/// Under Increase Contrast the bubble's rim is ink on an opaque fill (#327), in each theme: its
/// edge holds 4.5:1 against the fill just inside, as the group's does.
#[test]
fn under_increase_contrast_the_bubble_has_an_ink_rim() {
    for theme in Theme::ALL {
        let mut rt = counted(CHAPTER_1);
        testing::choose_theme(&mut rt, theme);
        rt.set_system_increased_contrast(true);
        rest(&mut rt);
        show(&mut rt);
        start_drag(&mut rt);
        rest_drag(&mut rt);
        let shot = capture(&mut rt, "book");
        for key in ["scrubber", "scrubber-bubble"] {
            let [x, y, w, _] = rect(&rt, key);
            let (rim, inside) = (
                pixel(&shot, 2.0, (x + w * 0.25, y + 0.5)),
                pixel(&shot, 2.0, (x + w * 0.25, y + 3.0)),
            );
            let ratio = crate::paper_and_glass::contrast(rim, inside);
            assert!(
                ratio >= 4.5,
                "{theme:?}: {key}'s rim is {ratio:.2}:1 ({rim:?} on {inside:?})"
            );
        }
    }
}

/// The contrast readings (#364), from pixels, in each theme, with the scrubber over the page's
/// text and over its blank bottom margin: the bubble's two lines hold 4.5:1 on its glass; the
/// thumb, the filled part of the track and the group's edge hold 3:1 on the glass beside them.
#[test]
fn the_bubble_and_the_scrubber_hold_contrast_in_each_theme() {
    use crate::paper_and_glass::{contrast, strongest};
    for theme in Theme::ALL {
        for (over, spine, pages_in) in [
            ("text", CHAPTER_1, 0usize),
            ("the end of a chapter", CHAPTER_2, usize::MAX),
        ] {
            let mut rt = counted(spine);
            testing::choose_theme(&mut rt, theme);
            let pages = rt.state.book().unwrap().pages().len();
            for _ in 0..pages_in.min(pages - 1) {
                rt.key(KeyEvent {
                    key: Key::Right,
                    mods: Mods::default(),
                });
                rt.frame(0.3);
            }
            settle(&mut rt);
            show(&mut rt);
            drag_to(&mut rt, 0.62);
            rest_drag(&mut rt);
            let shot = capture(&mut rt, "book");
            let what = format!("{theme:?} over {over}");
            let [bx, by, _, bh] = rect(&rt, "scrubber-bubble");
            let glass = pixel(&shot, 2.0, (bx + 4.0, by + bh / 2.0));
            let mut seen = Vec::new();
            for line in ["scrubber-bubble-page", "scrubber-bubble-chapter"] {
                let ink = strongest(&shot, 2.0, rect(&rt, line), glass);
                let ratio = contrast(ink, glass);
                assert!(ratio >= 4.5, "{what}: {line} is {ratio:.2}:1 on {glass:?}");
                seen.push(ratio);
            }
            assert!(
                seen[0] > seen[1] + 1.0,
                "{what}: the chapter line is the quiet one: {seen:?}"
            );
            let [gx, gy, gw, _] = rect(&rt, "scrubber");
            let beside = pixel(&shot, 2.0, (gx + gw - 30.0, gy + 8.0));
            let (tx, ty) = centre(&rt, "scrubber-thumb");
            let thumb = ratio_of(&shot, (tx, ty), beside);
            let [x, y, _, h] = rect(&rt, "scrubber-track");
            let filled = pixel(&shot, 2.0, ((x + tx) / 2.0, y + h / 2.0));
            assert!(thumb >= 3.0, "{what}: the thumb is {thumb:.2}:1");
            assert!(contrast(filled, beside) >= 3.0, "{what}: the filled track");
            // The group's edge isn't measured: it's the slice 13 glass rim (13 % ink), 3:1 only under
            // Increase Contrast (`under_increase_contrast_the_bubble_has_an_ink_rim`); the thumb and
            // the filled track meet WCAG 1.4.11 (coordinator's decision on #371).
        }
    }
}

fn ratio_of(shot: &(usize, Vec<u8>), at: (f32, f32), against: [u8; 3]) -> f32 {
    crate::paper_and_glass::contrast(pixel(shot, 2.0, at), against)
}

/// §5: a chapter label too long for the bubble is one line, cut short at its end: no ink in the
/// padding at either side or below the second line, whether it's line 1 (before the count) or
/// line 2 (counted: a count fed in, as counting pg1661 takes seconds unoptimized).
#[test]
fn a_long_chapter_label_is_cut_short_inside_the_bubble() {
    use crate::paper_and_glass::strongest;
    let services = Services {
        spine: Some(8),
        ..testing::fixture_services("pg1661.epub")
    };
    for counted in [false, true] {
        let mut rt = open(services.clone(), MAC, 2.0);
        show(&mut rt);
        if counted {
            let spine = rt.state.book().unwrap().spine_len();
            // Each chapter the window holds is counted as laid out (a count is cross-checked
            // against them); the rest as 20 pages.
            let book = rt.state.book().unwrap();
            let counts: Vec<u32> = (0..spine)
                .map(|i| match book.pages_of(i).len() {
                    0 => 20,
                    held => held as u32,
                })
                .collect();
            testing::feed_count(&mut rt, counts);
            settle(&mut rt);
        }
        drag_to(&mut rt, 0.55);
        rest_drag(&mut rt);
        let lines = bubble_lines(&rt);
        let long = &lines[counted as usize];
        assert!(
            long.len() > 30 && !long.starts_with("Chapter"),
            "a long label: {lines:?}"
        );
        let shot = capture(&mut rt, "book");
        let [bx, by, bw, bh] = rect(&rt, "scrubber-bubble");
        let glass = pixel(&shot, 2.0, (bx + bw / 2.0, by + 2.0));
        let strips = [
            ("left", [bx + 2.0, by + 12.0, 10.0, bh - 24.0]),
            ("right", [bx + bw - 12.0, by + 12.0, 10.0, bh - 24.0]),
            ("below", [bx + 20.0, by + bh - 8.0, bw - 40.0, 6.0]),
        ];
        for (side, strip) in strips {
            let seen = strongest(&shot, 2.0, strip, glass);
            let ratio = crate::paper_and_glass::contrast(seen, glass);
            assert!(
                ratio < 1.15,
                "counted {counted}: ink {seen:?} in the {side} padding ({ratio:.2}:1)"
            );
        }
    }
}
