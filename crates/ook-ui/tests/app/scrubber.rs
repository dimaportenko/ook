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
                "{what}: a frame asked for at frame {frame}"
            );
        }
    };
    still(&mut rt, "shown");
    let (x0, y) = (thumb_x(&rt), track_y(&rt));
    press_and_move(&mut rt, (x0, y), &[x0 + 80.0]);
    key(&mut rt, Key::Escape);
    rt.pointer_up(x0 + 80.0, y);
    assert!(shown(&rt));
    still(&mut rt, "after a cancelled drag");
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

/// The scrubber is no Tab stop before #363 (review round 1 on #370): Tab round the window with it
/// shown never lands on it, and it's still shown.
#[test]
fn the_scrubber_is_no_tab_stop() {
    let mut rt = mac(CHAPTER_1);
    show(&mut rt);
    let mut seen = Vec::new();
    for _ in 0..12 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        rt.frame(FRAME);
        seen.push(rt.presented_focus_key().map(str::to_owned));
    }
    assert!(
        seen.iter()
            .all(|k| !k.as_deref().is_some_and(|k| k.starts_with("scrubber"))),
        "Tab reached it: {seen:?}"
    );
    assert!(seen.iter().any(Option::is_some), "Tab moved the focus somewhere");
}
