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
    start(testing::counting(Services::compiled_in(book)), size, scale)
}

/// [`open`], from `services`.
fn start(services: Services, size: (f32, f32), scale: f32) -> Rt {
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
            (e.text.clone().unwrap_or_default(), e.opacity * e.layer_opacity)
        })
        .collect()
}

/// Whether a frame (and its wake) is owed: the definition of "not at rest" (slice 2).
fn drawing(rt: &Rt) -> bool {
    rt.animating || rt.wake_deadline().is_some()
}

/// Runs 10 s on the virtual clock and asserts nothing is drawing or waiting for a wake after it.
/// Not with a count due or free to land: Rune runs such a frame in two steps, up to the wake that
/// starts the count and then the rest, and a count that finishes between them lands in the second,
/// its fade still owing a frame (#434).
fn assert_rests(rt: &mut Rt, what: &str) {
    rt.frame(10.0);
    assert!(
        !drawing(rt),
        "{what}: still drawing after 10 s (animating {}, deadline {:?})",
        rt.animating,
        rt.wake_deadline()
    );
}

/// The folio, which takes the book's total in the frame the count lands in, is where its layout
/// puts it in that frame: nothing in the landing's commit springs (#377's review).
fn assert_folio_lands(rt: &Rt, what: &str) {
    let folio = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("page-label"))
        .expect("the folio");
    assert!(
        folio.text.as_deref().is_some_and(crate::counting::has_total),
        "{what}: the folio has no total: {:?}",
        folio.text
    );
    // To a hundredth of a point: Rune puts presented edges on a 1/64 device-pixel grid
    // (`pixel_snap/edges.rs`), so at rest they can be 1/128 pt off the layout at 1×, 1/256 pt at
    // 2×, while a spring is whole points away.
    let at_target = folio.rect.iter().zip(folio.target).all(|(a, b)| (a - b).abs() < 0.01);
    assert!(
        at_target,
        "{what}: the folio springs on the landing: {:?}, to {:?}",
        folio.rect, folio.target
    );
}

/// The numbers arrive together (#374 §3): with the ToC open, the frame the count lands in and the
/// ones after it fade every cell in with one opacity, from nothing to full in about 0.2 s (a timed
/// tween on the cells alone), and then nothing animates (0 frames at rest, merged in here). Blank,
/// while the book is counted, the open ToC draws nothing either. The folio, which takes its total
/// in the same frame, lands there at once, whether the ToC is open or closed: the fade moves
/// nothing else. A turn of the phone blanks the numbers at once, never faded out, and the ToC
/// opened with the count in has them in its first frame. Turning back to the cached key brings them
/// back with the relaid-out page at once, and the page mounted in that frame doesn't fade in.
/// Frames from the landing to the last animating one are recorded.
#[test]
fn the_toc_numbers_fade_in_together() {
    // With the ToC closed the landing moves only the folio, and lands it at once.
    let mut rt = open(ook_testkit::toc_book(), PHONE, 2.0);
    testing::start_count(&mut rt);
    testing::land_count(&mut rt);
    assert_folio_lands(&rt, "the ToC closed");

    // Its counter is behind a gate, to be held again through the turn of the phone, and stops
    // between its chapters until it's let go, so the count can't land while the blank ToC rests.
    let services = testing::hold_count_between_chapters(Services::compiled_in(ook_testkit::toc_book()));
    let mut rt = start(services, PHONE, 2.0);
    testing::release_count(&mut rt);
    open_toc(&mut rt);
    assert!(
        cells(&rt).iter().all(|(text, _)| text.is_empty()),
        "blank before the count"
    );
    // The open's own focus and press frames run out first.
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    testing::start_count(&mut rt);
    assert_rests(&mut rt, "the open ToC, blank, the count under way");

    testing::release_count_between_chapters(&mut rt);
    testing::land_count(&mut rt);
    assert_folio_lands(&rt, "the ToC open");
    let mut seen = vec![cells(&rt)];
    let mut last_animating = 0;
    for frame in 1..=30 {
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
    assert_eq!(opacities[30], 1.0, "{opacities:?}");
    eprintln!("the ToC numbers' fade: {last_animating} frames to the last animating one, {opacities:?}");
    assert!(
        (10..=16).contains(&last_animating),
        "the fade took {last_animating} frames, not about 0.2 s"
    );
    assert_rests(&mut rt, "the open ToC, numbered");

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

    // A key change blanks them in the frame the folio loses its total: no fade out. The new key's
    // count would start within these 2 s and land whenever its thread finishes, so it's held.
    testing::hold_count(&mut rt);
    rt.set_viewport((PHONE.1, PHONE.0), 2.0);
    for frame in 0..120 {
        rt.frame(FRAME);
        let now = cells(&rt);
        assert!(
            // A blank cell is at 0 in the frame it blanks: no fade out runs, not even an
            // invisible one over the empty text.
            now.iter()
                .all(|(text, o)| if text.is_empty() { *o == 0.0 } else { *o == 1.0 }),
            "frame {frame} of the turn: a number half faded: {now:?}"
        );
    }

    // Turned back to a key the book has a count for (#361's cache): the numbers come back with the
    // page's relaid-out chapter, in one poll, and land at once there: the commit mustn't fade in
    // the page mounted in it (#377's review: asking for motion there faded `text-*` in).
    settle(&mut rt);
    testing::release_count(&mut rt);
    testing::count_book(&mut rt);
    assert_rests(&mut rt, "the open ToC, numbered in landscape");
    let generation = rt.state.book().unwrap().layouts().1;
    rt.set_viewport(PHONE, 2.0);
    let mut back = None;
    for frame in 0..240 {
        if testing::owed(&rt) {
            testing::await_update(&mut rt);
        }
        rt.frame(FRAME);
        // Until the pause after the resize lays the book out again, the page and its numbers are
        // still the landscape key's.
        let relaid = rt.state.book().unwrap().layouts().1 != generation;
        let shown = cells(&rt).iter().all(|(text, _)| !text.is_empty());
        if relaid && shown && back.is_none() {
            back = Some(frame);
        }
        if back.is_some() {
            let faded: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("text-")))
                .filter(|e| e.opacity * e.layer_opacity < 1.0)
                .map(|e| (e.key, e.opacity * e.layer_opacity))
                .collect();
            assert!(
                faded.is_empty(),
                "frame {frame} after turning back: the page fades: {faded:?}"
            );
            let cells = cells(&rt);
            assert!(cells.iter().all(|(_, o)| *o == 1.0), "frame {frame}: {cells:?}");
        }
        if back.is_some() && !testing::owed(&rt) && !rt.animating {
            break;
        }
    }
    assert!(back.is_some(), "the numbers didn't come back from the cache");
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
    // Rune asks for one frame more after the landing's; nothing in it moves.
    rt.frame(FRAME);
    assert_eq!(cells(&rt), landed, "the frame after the landing's");
    assert!(!drawing(&rt), "Reduce Motion still animates the landing");
    assert_rests(&mut rt, "Reduce Motion, numbered");
}

/// The quiet number's pixels against the row it's on, in each theme, normally, under Reduce
/// Transparency and under Increase Contrast (#374 §4): on a plain row, a row under the pointer
/// (its wash) and the current row (its tint over the glass), the figures hold 4.5:1 against the
/// worst of the row's pixels round them (beside, above and below the digits, in the number's own
/// column and the row's padding: the blurred page under the glass differs across the row). The
/// readings are printed: they decide whether the current row's number stays quiet.
#[test]
fn toc_numbers_hold_their_contrast() {
    // At 1×: a thin stroke's strongest pixel is lighter than at 2×, so 1× is the stricter read.
    let mut rt = open(ook_testkit::toc_book(), (800.0, 600.0), 1.0);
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
                let [_, ry, _, rh] = rect(&rt, &format!("toc-{row}"));
                let digits = rect(&rt, &format!("toc-{row}-page"));
                let [dx, dy, dw, dh] = digits;
                let (mid, across) = (dy + dh * 0.5, dx + dw * 0.5);
                let (ratio, back) = [
                    (dx - 3.0, mid),
                    (dx + dw + 4.0, mid),
                    (across, ry + 4.0),
                    (across, ry + rh - 4.0),
                ]
                .map(|at| {
                    let back = pixel(&shot, 1.0, at);
                    (contrast(strongest(&shot, 1.0, digits, back), back), back)
                })
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("four samples");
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

/// The width of the text `key` draws (its `text_size`), apart from its element's rect.
fn info_text_width(rt: &Rt, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text_size)
        .map(|s| s[0])
        .unwrap_or_else(|| panic!("{key} draws no text"))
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
            let inked = info_text_width(&rt, &format!("toc-{i}-page"));
            assert!(inked <= dw + 0.01, "{at}: the figures' text is {inked} wide in {dw}");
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

/// The fine light line along the top of the ToC's glass is under its rim, and is drawn over the
/// corners' height alone: Rune shades every pixel of the box an inset shadow is on, which over the
/// whole list was a sixth of each frame's GPU time (#422, offscreen on a Mac).
#[test]
fn the_toc_glass_draws_its_highlight_without_shading_the_whole_list() {
    const SCALE: f32 = 2.0;
    let mut rt = open(ook_testkit::toc_book(), PHONE, SCALE);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        if rt.presented("toc-list").is_none() {
            open_toc(&mut rt);
        }
        settle(&mut rt);
        let [x, y, w, h] = rect(&rt, "toc-glass");
        assert!(h > 200.0, "{theme:?}: the list is too short to tell: {h}");

        let shaded: f32 = rt
            .instances
            .iter()
            .filter(|i| i.kind() == Some(rune::render::instance::Kind::Inset))
            .filter(|i| i.rect[0] >= x * SCALE && i.rect[1] >= y * SCALE)
            .map(|i| i.rect[2] * i.rect[3] / (SCALE * SCALE))
            .sum();
        assert!(shaded > 0.0, "{theme:?}: no highlight");
        assert!(
            shaded <= w * 50.0,
            "{theme:?}: the highlight shades {shaded} pt² of a {w} × {h} glass"
        );

        // The point under the 1 pt rim, midway along: the line is more opaque than the bare glass
        // below it (the capture is the glass alone, over nothing).
        let (width, rgba) = capture(&mut rt, "toc-glass");
        let alpha =
            |across: f32, down: f32| rgba[((down * SCALE) as usize * width + (across * SCALE) as usize) * 4 + 3];
        let (line, glass) = (alpha(w / 2.0, 1.25), alpha(w / 2.0, 3.25));
        assert!(line > glass + 10, "{theme:?}: no light line: {line} over {glass}");
        // It follows the round corners: outside them, at its own height, there's only the glass's
        // soft shadow.
        let corners = [alpha(2.25, 1.25), alpha(w - 2.25, 1.25)];
        assert!(
            corners.iter().all(|a| *a < 20),
            "{theme:?}: the line sticks out past the corners: {corners:?}"
        );
    }
}

/// The soft shadows round the ToC's and Aa's glass shade nothing under the middle of the panel: Rune
/// draws each in four bands round it (#440, rune's `push_shadow_hole`), not one box over the whole
/// panel, and falls back to the box when the panel is faded, clipped round or in a cached layer.
#[test]
fn the_glass_s_shadows_are_drawn_round_the_panel_only() {
    for (size, scale) in [(PHONE, 3.0), ((900.0, 1100.0), 2.0)] {
        for (surface, key) in [("ToC", "toc-glass"), ("Aa", "reading-settings-content")] {
            let mut rt = open(ook_testkit::toc_book(), size, scale);
            if surface == "ToC" {
                open_toc(&mut rt);
            } else {
                crate::settings::open_panel(&mut rt);
            }
            settle(&mut rt);
            let [x, y, w, h] = rect(&rt, key).map(|v| v * scale);
            let bands: Vec<[f32; 4]> = (rt.instances.iter())
                .filter(|i| i.kind() == Some(rune::render::instance::Kind::Shadow))
                .filter(|i| (i.rect[0] - x).abs() < 1.0 && (i.rect[2] - w).abs() < 1.0)
                .map(|i| i.clip)
                .collect();
            assert_eq!(bands.len(), 8, "{surface} at {size:?}: two shadows, four bands each");
            let (left, right) = (x + 30.0 * scale, x + w - 30.0 * scale);
            let (top, bottom) = (y + 30.0 * scale, y + h - 30.0 * scale);
            for [x0, y0, x1, y1] in bands {
                assert!(
                    x1 <= left || x0 >= right || y1 <= top || y0 >= bottom,
                    "{surface} at {size:?}: a band crosses the panel"
                );
            }
        }
    }
}
