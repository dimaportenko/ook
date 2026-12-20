//! How the ToC's page numbers look and arrive (#377, slice 15's look; spec #374 §3 and §4): the
//! fade, Reduce Motion, frames at rest, contrast on every kind of row, and long titles.
//!
//! On the ToC test book built in code (`ook_testkit::toc_book`, a few KB), never pg1661, with the
//! counter let go (`testing::counting`) and its one message waited for (`testing::land_count`).

use ook_core::Theme;
use ook_testkit::toc_book_entry as entry;
use ook_ui::testing::{self, settle};
use ook_ui::{Services, Status};
use rune::{Runtime, TouchPhase};

use crate::paper_and_glass::{contrast, strongest};
use crate::theme::{capture, pixel};

type Rt = Runtime<ook_ui::State>;

const PHONE: (f32, f32) = (390.0, 844.0);
const FRAME: f64 = 1.0 / 60.0;

/// `book` counted as in the apps, in a window of `size` at `scale`, on its first page.
fn open(book: &'static [u8], size: (f32, f32), scale: f32) -> Rt {
    let services = testing::counting(Services::compiled_in(book));
    let mut rt = testing::headless(services, size, scale);
    settle(&mut rt);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Ready));
    rt
}

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn centre(rt: &Rt, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w / 2.0, y + h / 2.0)
}

/// A finger's tap at `key`'s centre, run to rest.
fn tap(rt: &mut Rt, key: &str) {
    let (x, y) = centre(rt, key);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

fn open_toc(rt: &mut Rt) {
    tap(rt, "chrome-toc");
    assert!(rt.presented("toc-list").is_some(), "the ToC didn't open");
}

fn entries(rt: &Rt) -> usize {
    rt.state.book().unwrap().toc().len()
}

/// Each number's text and opacity, in entry order, as the last frame drew them.
fn cells(rt: &Rt) -> Vec<(String, f32)> {
    let elements = rt.elements();
    (0..entries(rt))
        .map(|i| {
            let key = format!("toc-{i}-page");
            let e = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key.as_str()))
                .unwrap_or_else(|| panic!("{key} isn't on screen"));
            (e.text.clone().unwrap_or_default(), e.opacity)
        })
        .collect()
}

/// Whether a frame (and its wake) is owed: the definition of "not at rest" (slice 2). With the
/// book not yet counted, the count's own start is a wake the frames don't owe the ToC.
fn drawing(rt: &Rt, counted: bool) -> bool {
    rt.animating || (counted && rt.wake_deadline().is_some())
}

/// Runs `frames` frames and asserts none of them draws anything or asks for a wake.
fn assert_rests(rt: &mut Rt, frames: usize, counted: bool, what: &str) {
    for frame in 0..frames {
        rt.frame(FRAME);
        assert!(!drawing(rt, counted), "{what}: a frame drawn at {frame} after rest");
    }
}

/// The numbers arrive together (#374 §3): with the ToC open, the frame the count lands in and the
/// ones after it fade every cell in with one opacity, from nothing to full in about 0.2 s, and
/// then nothing animates. Blank, the open ToC draws nothing either. A turn of the phone blanks
/// the numbers at once, never faded out, and the ToC opened with the count in has them in its
/// first frame. Frames from the landing to the last animating one are recorded (≤ ~800 ms).
#[test]
fn the_toc_numbers_fade_in_together() {
    let mut rt = open(ook_testkit::toc_book(), PHONE, 2.0);
    open_toc(&mut rt);
    assert!(
        cells(&rt).iter().all(|(text, o)| text.is_empty() && *o == 0.0),
        "blank before the count"
    );
    // The open's own focus and press frames run out first.
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    assert_rests(&mut rt, 60, false, "the open ToC, blank");

    testing::start_count(&mut rt);
    testing::land_count(&mut rt);
    let mut seen = vec![cells(&rt)];
    let mut last_animating = 0;
    for frame in 1..=60 {
        rt.frame(FRAME);
        seen.push(cells(&rt));
        if rt.animating {
            last_animating = frame;
        }
    }
    let mut previous = 0.0;
    for (frame, now) in seen.iter().enumerate() {
        let opacity = now[0].1;
        assert!(
            now.iter().all(|(text, o)| !text.is_empty() && *o == opacity),
            "frame {frame}: the cells differ: {now:?}"
        );
        assert!(opacity >= previous, "frame {frame}: {opacity} after {previous}");
        previous = opacity;
    }
    let opacities: Vec<f32> = seen.iter().map(|now| now[0].1).collect();
    assert!(opacities[0] < 0.5, "a fade in: {opacities:?}");
    assert!(
        opacities.iter().any(|o| *o > 0.0 && *o < 1.0),
        "the numbers jumped: {opacities:?}"
    );
    assert_eq!(opacities[60], 1.0, "{opacities:?}");
    eprintln!("the ToC numbers' fade: {last_animating} frames to the last animating one, {opacities:?}");
    assert!(
        (6..=48).contains(&last_animating),
        "the fade took {last_animating} frames (about 0.2 s, at most ~800 ms)"
    );
    assert_rests(&mut rt, 60, true, "the open ToC, numbered");

    // Closed and opened again with the count in: the numbers are in its first frame.
    tap(&mut rt, "chrome-toc");
    assert!(rt.presented("toc-list").is_none());
    let (x, y) = centre(&rt, "chrome-toc");
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    rt.frame(0.0);
    let first = cells(&rt);
    assert!(
        first.iter().all(|(text, o)| !text.is_empty() && *o == 1.0),
        "the first frame: {first:?}"
    );

    // A key change blanks them in the frame the folio loses its total: no fade out.
    rt.set_viewport((PHONE.1, PHONE.0), 2.0);
    for frame in 0..120 {
        rt.frame(FRAME);
        let now = cells(&rt);
        assert!(
            now.iter()
                .all(|(text, o)| if text.is_empty() { *o == 0.0 } else { *o == 1.0 }),
            "frame {frame} of the turn: a number half faded: {now:?}"
        );
    }
}

/// Reduce Motion (#374 §3): the numbers are at full opacity in the frame the count lands in, and
/// nothing animates after it.
#[test]
fn reduce_motion_shows_the_toc_numbers_at_once() {
    let mut rt = open(ook_testkit::toc_book(), PHONE, 2.0);
    rt.set_system_reduced_motion(true);
    open_toc(&mut rt);
    testing::start_count(&mut rt);
    testing::land_count(&mut rt);
    let landed = cells(&rt);
    assert!(
        landed.iter().all(|(text, o)| !text.is_empty() && *o == 1.0),
        "the landing's frame: {landed:?}"
    );
    assert!(!drawing(&rt, true), "Reduce Motion still animates the landing");
    assert_rests(&mut rt, 60, true, "Reduce Motion, numbered");
}

/// The quiet number's pixels against the row it's on, in each theme, normally, under Reduce
/// Transparency and under Increase Contrast (#374 §4): on a plain row, a row under the pointer
/// (its wash) and the current row (its tint over the glass), the figures hold 4.5:1. The readings
/// are printed: they decide whether the current row's number stays quiet.
#[test]
fn toc_numbers_hold_their_contrast() {
    // At 1×: a thin stroke's strongest pixel is lighter than at 2×, so 1× is the stricter read.
    let mut rt = open(ook_testkit::toc_book(), (800.0, 600.0), 2.0);
    open_toc(&mut rt);
    testing::count_book(&mut rt);
    let (current, plain, hovered) = (
        rt.state.book().unwrap().toc_entry().expect("a current entry"),
        entry::SECOND,
        entry::DUPLICATE,
    );
    assert!(![plain, hovered].contains(&current));
    let (px, py) = centre(&rt, &format!("toc-{hovered}"));
    rt.pointer_move(px, py);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        for setting in ["normally", "Reduce Transparency", "Increase Contrast"] {
            rt.set_system_reduced_transparency(setting == "Reduce Transparency");
            rt.set_system_increased_contrast(setting == "Increase Contrast");
            settle(&mut rt);
            for _ in 0..40 {
                rt.frame(FRAME);
            }
            let shot = capture(&mut rt, "book");
            let mut readings = Vec::new();
            for (what, row) in [("plain", plain), ("hovered", hovered), ("current", current)] {
                let [x, y, _, h] = rect(&rt, &format!("toc-{row}"));
                let back = pixel(&shot, 2.0, (x + 4.0, y + h * 0.5));
                let ink = strongest(&shot, 2.0, rect(&rt, &format!("toc-{row}-page")), back);
                let ratio = contrast(ink, back);
                readings.push(format!("{what} {ratio:.2}"));
                assert!(
                    ratio >= 4.5,
                    "{theme:?} {setting}: a {what} row's number is {ratio:.2}:1 on {back:?}"
                );
            }
            eprintln!("ToC number contrast, {theme:?} {setting}: {}", readings.join(", "));
        }
    }
}

/// A long title and its number (#374 §4), at the phone's two turns, its narrowest screen and a Mac
/// window, with the long title at depth 0 and at the depth cap: the title wraps, the number is
/// whole on one line on the title's first line, inside the row at its 12 pt padding and clear of
/// the title, and the row is as tall as the title makes it (12 pt above and below, #339).
#[test]
fn a_long_title_wraps_and_its_number_stays_whole() {
    for size in [(390.0, 844.0), (844.0, 390.0), (320.0, 568.0), (1280.0, 900.0)] {
        let mut rt = open(ook_testkit::toc_book_deep(), size, 2.0);
        testing::count_book(&mut rt);
        open_toc(&mut rt);
        let line = rect(&rt, &format!("toc-{}-label", entry::START))[3];
        let long = entry::LONG_TITLE;
        for (depth, i) in [
            (0, long),
            (ook_testkit::TOC_BOOK_DEEP, long + ook_testkit::TOC_BOOK_DEEP),
        ] {
            let at = format!("{size:?}, depth {depth}");
            let [rx, ry, rw, rh] = rect(&rt, &format!("toc-{i}"));
            let [lx, ly, lw, lh] = rect(&rt, &format!("toc-{i}-label"));
            let [cx, _, cw, _] = rect(&rt, &format!("toc-{i}-number"));
            let [dx, dy, dw, _] = rect(&rt, &format!("toc-{i}-page"));
            // The digits' own height: the element stretches to the title's.
            let dh = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(format!("toc-{i}-page").as_str()))
                .and_then(|e| e.text_size)
                .map(|s| s[1])
                .expect("the number is text");
            assert!(lh >= 1.9 * line, "{at}: the title is {lh} high, a line is {line}");
            let number = cells(&rt)[i].0.clone();
            assert!(number.parse::<usize>().is_ok(), "{at}: the number is {number:?}");
            assert!(
                (dh - line).abs() < 0.01,
                "{at}: the number is {dh} high, a line is {line}"
            );
            assert_eq!(dy, ly, "{at}: the number isn't on the title's first line");
            assert!(
                dw <= cw + 0.01 && dx >= cx - 0.01,
                "{at}: the figures {dw} spill the column {cw}"
            );
            assert!(
                (rx + rw - 12.0 - (dx + dw)).abs() < 0.01,
                "{at}: the number ends at {}, not 12 pt in from {}",
                dx + dw,
                rx + rw
            );
            assert!(lx + lw + 12.0 <= dx + 0.01, "{at}: the title runs into the number");
            assert!(
                dx >= rx && dy >= ry && dy + dh <= ry + rh + 0.01,
                "{at}: the number leaves its row"
            );
            assert!(
                (rh - (lh + 24.0)).abs() < 0.01,
                "{at}: the row is {rh} high for a {lh} title"
            );
            assert_eq!(lx - rx, 12.0 + 16.0 * depth as f32, "{at}: the indent");
        }
    }
}
