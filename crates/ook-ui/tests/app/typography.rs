//! Typography, live (#204): the panel's four steppers save the settings and lay the window out
//! again under a new key, latest wins, the current chapter first, by restyling the kept blocks
//! (no parse). The page on screen stays until its chapter is laid out, then the view lands on
//! the reading position's page with no slide, its old pixels kept over it until it's drawn.

use ook_core::{FontFamily, TextAnchor, Typography};
use ook_ui::testing::{self, settle};
use ook_ui::{Book, Services};
use rune::a11y::Action;
use rune::{Key, TouchPhase};

use crate::settings::{Rt, centre_of, click, league, open_panel, panel_open, press, tap};

fn book(rt: &Rt) -> &Book {
    rt.state.book().expect("a book")
}

/// The text of the element keyed `key`, as drawn.
fn text_of(rt: &Rt, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("{key} is on screen with text"))
}

/// The accessibility node keyed `key`.
fn node(rt: &Rt, key: &str) -> serde_json::Value {
    fn find(n: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
        if n.get("key").and_then(|k| k.as_str()) == Some(key) {
            return Some(n.clone());
        }
        n.get("children")?.as_array()?.iter().find_map(|c| find(c, key))
    }
    find(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("no node {key}"))
}

/// Whether the button keyed `key` is disabled, to a screen reader (dimmed).
fn disabled(rt: &Rt, key: &str) -> bool {
    let states = node(rt, key).get("states").cloned().unwrap_or_default();
    states.as_array().is_some_and(|s| s.iter().any(|s| s == "disabled"))
}

/// The reading position, which only navigation moves.
fn anchor(rt: &Rt) -> TextAnchor {
    book(rt).position().expect("a reading position").anchor.clone()
}

/// Whether the page on screen holds `anchor`'s char (ADR-0003).
fn holds(rt: &Rt, anchor: &TextAnchor) -> bool {
    let book = book(rt);
    book.pages()[book.current()]
        .segments
        .iter()
        .any(|s| *s.path == *anchor.path && (s.source.contains(&anchor.offset) || s.source.start == anchor.offset))
}

/// League on page 6 of The Red-Headed League, with its neighbours laid out.
fn league_on_page_6(services: Services) -> Rt {
    let mut rt = league(services);
    for _ in 0..5 {
        press(&mut rt, Key::Right);
    }
    assert_eq!(book(&rt).current(), 5);
    rt
}

/// A touch tap that leaves the app to its frames: nothing settles.
fn quick_tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.03);
    rt.touch(1, TouchPhase::Ended, x, y, 0.03);
    rt.frame(0.03);
}

/// The page on screen's raster bytes, if it's drawn.
fn page_pixels(rt: &Rt) -> Option<Vec<u8>> {
    let book = book(rt);
    let (_, _, rgba) = book.pixels(book.spot()?)?.to_rgba()?;
    Some(rgba)
}

/// A font size step keeps the reader on the same text (ADR-0003): the reading position doesn't
/// move, and the page on screen after the re-layout holds its char.
#[test]
fn font_size_change_keeps_anchor() {
    let mut rt = league_on_page_6(testing::services());
    let (before, count) = (anchor(&rt), book(&rt).pages().len());
    open_panel(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    tap(&mut rt, up);
    assert_eq!(rt.state.settings().typography.font_size, 125);
    assert_eq!(text_of(&rt, "font-size-value"), "125%");
    let book = book(&rt);
    assert!(
        book.pages().len() > count,
        "laid out at 125 %: {} pages",
        book.pages().len()
    );
    assert_eq!(anchor(&rt), before, "a re-layout moved the reading position");
    assert!(holds(&rt, &before), "page {} doesn't hold {before}", book.current() + 1);
}

/// A font choice keeps the reader on the same text (#205): picked from the panel's Font listbox
/// by a finger, it's a new layout key like a step, so the reading position doesn't move and the
/// page on screen after the re-layout holds its char, now set in the chosen face (Fira Sans,
/// Humanist).
#[test]
fn font_choice_change_keeps_anchor() {
    let mut rt = league_on_page_6(testing::services());
    let before = anchor(&rt);
    let fira = std::fs::read(ook_testkit::workspace_root().join("crates/ook-layout/fonts/FiraSans-Regular.ttf"))
        .expect("the bundled face");
    let in_fira = |rt: &Rt| {
        let book = book(rt);
        book.pages()[book.current()]
            .runs
            .iter()
            .any(|r| r.font.data.data() == &fira[..])
    };
    assert!(!in_fira(&rt));
    open_panel(&mut rt);
    let trigger = centre_of(&rt, "font-trigger");
    tap(&mut rt, trigger);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let humanist = centre_of(&rt, "font-option-humanist");
    tap(&mut rt, humanist);
    assert_eq!(rt.state.settings().typography.font_family, FontFamily::Humanist);
    assert_eq!(book(&rt).typography().font_family, FontFamily::Humanist);
    assert!(panel_open(&rt), "picking leaves the panel open");
    assert_eq!(
        node(&rt, "font-trigger")["value"],
        "Humanist",
        "the picker shows the choice"
    );
    assert!(in_fira(&rt), "the page on screen is set in Fira Sans");
    assert_eq!(anchor(&rt), before, "a re-layout moved the reading position");
    assert!(
        holds(&rt, &before),
        "page {} doesn't hold {before}",
        book(&rt).current() + 1
    );
}

/// Stepping up and back down lands on the page the reader started on: the anchor never moved.
#[test]
fn step_up_and_down_returns_to_the_same_page() {
    let mut rt = league_on_page_6(testing::services());
    let (spot, before) = (book(&rt).spot(), anchor(&rt));
    open_panel(&mut rt);
    for key in ["font-size-up", "line-length-down"] {
        let at = centre_of(&rt, key);
        tap(&mut rt, at);
        let back = centre_of(
            &rt,
            &key.replace("-up", "-tmp")
                .replace("-down", "-up")
                .replace("-tmp", "-down"),
        );
        tap(&mut rt, back);
        assert_eq!(rt.state.settings().typography, Typography::default(), "{key} and back");
        assert_eq!(book(&rt).spot(), spot, "{key} and back");
        assert_eq!(anchor(&rt), before, "{key} and back");
    }
}

/// Two quick taps on +, or a double click, step twice (#201's overlap table): Rune counts clicks,
/// it doesn't swallow them.
#[test]
fn two_quick_taps_step_twice() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    quick_tap(&mut rt, up);
    quick_tap(&mut rt, up);
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.font_size, 150, "two taps");
    rt.pointer_move(up.0, up.1);
    for _ in 0..2 {
        rt.pointer_down(up.0, up.1);
        rt.pointer_up(up.0, up.1);
        rt.frame(0.05);
    }
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.font_size, 200, "a double click");
}

/// Each stepper's button at its setting's limit is disabled (dimmed to a screen reader) and a
/// press on it changes nothing; the other button stays enabled. Both ends of all four.
#[test]
fn stepper_disables_at_its_limit() {
    let mut rt = league(testing::services());
    let lowest = Typography {
        font_size: 75,
        line_height: 100,
        page_margins: 50,
        max_line_length: 45,
        ..Typography::default()
    };
    let highest = Typography {
        font_size: 250,
        line_height: 200,
        page_margins: 200,
        max_line_length: 100,
        ..Typography::default()
    };
    for (at, limit, other) in [(lowest, "down", "up"), (highest, "up", "down")] {
        testing::choose_typography(&mut rt, at);
        if !panel_open(&rt) {
            open_panel(&mut rt);
        }
        for setting in ["font-size", "line-height", "margins", "line-length"] {
            let (limit, other) = (format!("{setting}-{limit}"), format!("{setting}-{other}"));
            assert!(disabled(&rt, &limit), "{limit} enabled at its limit");
            assert!(!disabled(&rt, &other), "{other} disabled");
            let press = centre_of(&rt, &limit);
            tap(&mut rt, press);
            assert_eq!(rt.state.settings().typography, at, "{limit} stepped past its limit");
            assert!(panel_open(&rt), "a press on {limit} closed the panel");
        }
    }
    // In between, both are enabled.
    testing::choose_typography(&mut rt, Typography::default());
    for key in ["font-size-down", "font-size-up", "line-length-down", "line-length-up"] {
        assert!(!disabled(&rt, key), "{key} disabled at the default");
    }
}

/// Five quick steps lay out only the last value (#201: latest wins): after the last press no
/// chapter under an earlier key is ever taken in, and the page shows the last value, laid out as
/// a fresh layout at it lays it out.
#[test]
fn rapid_changes_latest_wins() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    let (before, start) = (book(&rt).layouts(), anchor(&rt));
    let laid = testing::parses_per_layout(&rt).len();
    // Five screen-reader presses with no frame between, which Rune runs in the next frame: the
    // five keys reach the worker before it can lay out more than the first (a frame between taps
    // would let the timing decide).
    for _ in 0..5 {
        let pressed = rt.accessibility_action_by_role("button", "Increase font size", Action::Click, None);
        assert_eq!(pressed, Ok(true));
    }
    rt.frame(0.0);
    let (at_last_press, last) = book(&rt).layouts();
    assert_eq!(last, before.1 + 5, "one layout asked per step");
    // Until the window is laid out: every chapter taken in after the last press is its key's.
    for frame in 0..400 {
        let (held, _) = book(&rt).layouts();
        assert!(
            held.iter().all(|h| h.1 == last || at_last_press.contains(h)),
            "frame {frame}: an earlier key's chapter was taken in: {held:?}"
        );
        if !book(&rt).busy() {
            break;
        }
        if testing::owed(&rt) {
            testing::take_one_update(&mut rt);
        }
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.font_size, 225);
    assert_eq!(text_of(&rt, "font-size-value"), "225%");
    assert!(book(&rt).layouts().0.iter().all(|&(_, g)| g == last));
    let fresh = support::fresh_pages(
        3,
        Typography {
            font_size: 225,
            ..Typography::default()
        },
        &book(&rt).pages()[0],
    );
    assert_eq!(
        book(&rt).pages().len(),
        fresh,
        "the page count of a fresh layout at 225 %"
    );
    assert_eq!(anchor(&rt), start);
    // Latest wins on the worker too: the chapter on screen is laid out at most twice (the first
    // key's, already under way, and the last's), not once per key (#212's review).
    let focus = (testing::parses_per_layout(&rt)[laid..].iter())
        .filter(|(i, _)| *i == 3)
        .count();
    assert!(focus <= 2, "the chapter on screen was laid out {focus} times");
}

/// Two presses on + at 225 % in one frame, with the mouse or a screen reader, step once: both
/// run against the panel drawn at 225 %, and the second asks for 250 % again, which lays nothing
/// out, saves nothing and leaves a selection alone (#212's review).
#[test]
fn two_presses_in_one_frame_at_a_limit_step_once() {
    let mut rt = league(testing::services());
    let at = Typography {
        font_size: 225,
        ..Typography::default()
    };
    testing::choose_typography(&mut rt, at);
    open_panel(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    let before = book(&rt).layouts().1;
    rt.pointer_move(up.0, up.1);
    for _ in 0..2 {
        rt.pointer_down(up.0, up.1);
        rt.pointer_up(up.0, up.1);
    }
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.font_size, 250);
    assert_eq!(book(&rt).layouts().1, before + 1, "two clicks: layouts asked");

    testing::choose_typography(&mut rt, at);
    let before = book(&rt).layouts().1;
    for _ in 0..2 {
        let pressed = rt.accessibility_action_by_role("button", "Increase font size", Action::Click, None);
        assert_eq!(pressed, Ok(true));
    }
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.font_size, 250);
    assert_eq!(
        book(&rt).layouts().1,
        before + 1,
        "two screen-reader presses: layouts asked"
    );
}

/// A memory warning drops the worker's kept blocks with its glyph cache (#212's review): the
/// next typography change parses the window's chapters again.
#[test]
fn memory_warning_drops_kept_blocks() {
    let mut rt = league(testing::services());
    rt.update(|s, tx| {
        ook_ui::on_memory_warning(s, tx);
    });
    let laid = testing::parses_per_layout(&rt).len();
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    let relaid = &testing::parses_per_layout(&rt)[laid..];
    assert_eq!(relaid, [(3, 1), (4, 1), (2, 1)], "(spine, parses) of each layout");
}

/// The page on screen stays, its pixels and all, while its chapter is laid out under the new key
/// (here held back by the neighbour gate), and a turn meanwhile turns in the old layout; once the
/// chapter comes, the view lands on the page holding the reading position the turn set.
#[test]
fn old_page_stays_until_new_layout() {
    // On The Red-Headed League's neighbour (spine 4), so the gate holds its layout back.
    let mut rt = league(testing::gated_services());
    testing::open_gate(&mut rt);
    settle(&mut rt);
    testing::jump_to(&mut rt, 4);
    settle(&mut rt);
    press(&mut rt, Key::Right);
    testing::close_gate(&mut rt);
    let (spot, pixels, text) = (book(&rt).spot(), page_pixels(&rt), book(&rt).pages()[1].text.clone());
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    for frame in 0..30 {
        rt.frame(1.0 / 60.0);
        assert_eq!(book(&rt).spot(), spot, "frame {frame}");
        assert_eq!(page_pixels(&rt), pixels, "frame {frame}: the old page's pixels went");
        assert_eq!(
            book(&rt).pages()[1].text,
            text,
            "frame {frame}: the old page's layout went"
        );
    }
    // A turn meanwhile is in the old layout, and sets the reading position there.
    press(&mut rt, Key::Right);
    let turned = anchor(&rt);
    assert_eq!(book(&rt).current(), 2);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(anchor(&rt), turned);
    assert!(holds(&rt, &turned), "landed on page {}", book(&rt).current() + 1);
    assert_ne!(book(&rt).pages()[1].text, text, "laid out again at 150 %");
}

/// The page on screen never goes blank (#201's user story 17): after its chapter is laid out
/// under the new key, its old pixels stay over the page it lands on until that page is drawn.
#[test]
fn typography_change_never_draws_a_blank_page() {
    let mut rt = league_on_page_6(testing::hold_rasters(testing::services()));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    let old = page_pixels(&rt).expect("the page is drawn");
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    let landed = book(&rt).spot();
    assert_ne!(landed.map(|s| s.page), Some(5), "landed on the anchor's page at 150 %");
    for frame in 0..10 {
        rt.frame(1.0 / 60.0);
        assert_eq!(
            page_pixels(&rt).as_ref(),
            Some(&old),
            "frame {frame}: not the old pixels"
        );
    }
    testing::release_rasters(&mut rt);
    // The landed page's own raster is still owed.
    testing::take_one_update(&mut rt);
    settle(&mut rt);
    assert_eq!(book(&rt).spot(), landed);
    let new = page_pixels(&rt).expect("the landed page is drawn");
    assert_ne!(new, old, "still the old pixels");
}

/// The old pixels kept over the landed page never stand for its own raster (#204): the book
/// still owes it, so the view waits for it (and a book whose worker dies then fails). A cover,
/// one page with no neighbour laid out, so nothing else is owed.
#[test]
fn kept_pixels_still_owe_the_pages_raster() {
    let services = testing::hold_rasters(testing::gate_neighbours(testing::fixture_services("images.epub")));
    let mut rt = testing::headless(
        Services {
            spine: Some(0),
            ..services
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    assert_eq!(book(&rt).mounted().len(), 1, "the cover alone");
    let old = page_pixels(&rt).expect("the cover is drawn");
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    assert_eq!(page_pixels(&rt).as_ref(), Some(&old), "the old pixels stay");
    testing::release_rasters(&mut rt);
    // Panics if the book owes nothing.
    testing::take_one_update(&mut rt);
}

/// A resize still lands as it did (#204 changes only its cost): a page's old pixels aren't kept
/// over a page of another size, where they'd be stretched.
#[test]
fn resize_keeps_no_stretched_pixels() {
    let mut rt = league_on_page_6(testing::hold_rasters(testing::services()));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    rt.set_viewport((700.0, 560.0), 2.0);
    // Past the resize's 150 ms pause (as `resize_keeps_anchor` waits it out).
    for dt in [0.05, 0.1, 0.06] {
        rt.frame(dt);
        settle(&mut rt);
    }
    let book = book(&rt);
    let page = &book.pages()[book.current()];
    assert_eq!(page.width, 700.0, "laid out at the new size");
    if let Some(pixels) = book.pixels(book.spot().unwrap()) {
        let (w, h, _) = pixels.to_rgba().unwrap();
        assert_eq!(
            (w, h),
            ((page.width * 2.0) as u32, (page.height * 2.0) as u32),
            "a stretched page"
        );
    }
}

/// A theme picked while the landed page shows its old pixels swaps once its raster comes: the
/// kept pixels never count as the page's own (#203's swap, #204's stand-in).
#[test]
fn theme_change_over_kept_pixels_swaps() {
    let mut rt = league_on_page_6(testing::hold_rasters(testing::services()));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    testing::choose_theme(&mut rt, ook_core::Theme::Night);
    assert_eq!(rt.state.theme(), ook_core::Theme::Day, "the swap waits");
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.theme(), ook_core::Theme::Night);
    assert!(page_pixels(&rt).is_some());
}

/// A typography change lands without a slide: the strip never moves while the page on screen
/// is laid out again (GLOSSARY **Slide**: a jump lands without one).
#[test]
fn typography_change_lands_without_a_slide() {
    let mut rt = league_on_page_6(testing::services());
    let spot = book(&rt).spot();
    testing::step_typography(
        &mut rt,
        Typography {
            font_size: 125,
            ..Typography::default()
        },
    );
    // The workers only: a slide would still be under way after them.
    testing::settle_workers(&mut rt);
    assert_ne!(book(&rt).spot(), spot, "landed on another page at 125 %");
    for frame in 0..60 {
        assert!(!testing::sliding(&rt), "frame {frame}: the strip slides");
        assert_eq!(testing::strip_offset(&mut rt), 0.0, "frame {frame}");
        rt.frame(1.0 / 120.0);
    }
}

/// A typography change clears a selection: its text moves (#201's overlap table).
#[test]
fn typography_change_clears_selection() {
    let mut rt = league(testing::services());
    let book = book(&rt);
    let page = &book.pages()[book.current()];
    let from = page.text.find("Holmes pulled").unwrap();
    let [ox, oy] = testing::page_origin(&rt);
    let [x, y, _, h] = page.rects[page.text[..from].chars().count()];
    let (x0, y0) = (ox + x + 1.0, oy + y + h * 0.5);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.pointer_move(x0 + 60.0, y0);
    rt.pointer_up(x0 + 60.0, y0);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "selected");
    // A screen reader's presses: no pointer, so nothing of Rune's own clears the selection (a tap
    // or a click on the "Aa" button already does).
    let pressed = rt.accessibility_action_by_role("button", "Reading settings", Action::Click, None);
    assert_eq!(pressed, Ok(true));
    settle(&mut rt);
    assert!(panel_open(&rt));
    assert!(rt.selected_text().is_some(), "opening the panel cleared the selection");
    let pressed = rt.accessibility_action_by_role("button", "Increase line height", Action::Click, None);
    assert_eq!(pressed, Ok(true));
    settle(&mut rt);
    assert_eq!(rt.state.settings().typography.line_height, 150);
    assert_eq!(rt.selected_text(), None, "the selection stayed");
}

/// A change while a landing awaits its chapter (a ToC jump the gate holds back): the newest key
/// wins, and the landing lands on its target under it (#201's overlap table).
#[test]
fn typography_change_during_awaited_landing_lands_on_target() {
    let mut rt = league(testing::gated_services());
    testing::jump_to(&mut rt, 6);
    assert_eq!(book(&rt).spine_index(), Some(3), "the jump waits");
    testing::choose_typography(
        &mut rt,
        Typography {
            max_line_length: 45,
            ..Typography::default()
        },
    );
    assert_eq!(book(&rt).spine_index(), Some(3), "the jump still waits");
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = book(&rt);
    assert_eq!((book.spine_index(), book.current()), (Some(6), 0));
    assert_eq!(book.position().unwrap().anchor, TextAnchor::default());
    assert!(
        book.layouts().0.iter().all(|&(_, g)| g == book.layouts().1),
        "under the new key"
    );
}

/// The current chapter is laid out first under the new key, then the next, then the previous
/// (#18), each a restyle of its kept blocks: no chapter is parsed again (ADR-0002).
#[test]
fn neighbours_relaid_after_current() {
    let mut rt = league(testing::services());
    let laid = testing::parses_per_layout(&rt).len();
    testing::choose_typography(
        &mut rt,
        Typography {
            page_margins: 150,
            ..Typography::default()
        },
    );
    let relaid = &testing::parses_per_layout(&rt)[laid..];
    assert_eq!(relaid, [(3, 0), (4, 0), (2, 0)], "(spine, parses) of each layout");
}

/// The kept blocks go with the window, as its chapters do: a chapter laid out again after the
/// window left it is parsed again.
#[test]
fn kept_blocks_go_with_the_window() {
    let mut rt = league(testing::services());
    testing::jump_to(&mut rt, 8);
    settle(&mut rt);
    let laid = testing::parses_per_layout(&rt).len();
    testing::jump_to(&mut rt, 3);
    settle(&mut rt);
    let back = &testing::parses_per_layout(&rt)[laid..];
    assert_eq!(
        back.first(),
        Some(&(3, 1)),
        "spine 3 came back without a parse: {back:?}"
    );
}

/// A resize during a typography change's layout: both are keys, and the newest, with the newest
/// size and settings, wins (#201's overlap table). The view lands on the reading position.
#[test]
fn resize_during_typography_change_lands_under_both() {
    let mut rt = league_on_page_6(testing::services());
    let before = anchor(&rt);
    let stepped = Typography {
        font_size: 150,
        ..Typography::default()
    };
    testing::step_typography(&mut rt, stepped);
    rt.set_viewport((640.0, 560.0), 2.0);
    for dt in [0.05, 0.1, 0.06] {
        rt.frame(dt);
        settle(&mut rt);
    }
    let book = book(&rt);
    assert_eq!((book.pages()[0].width, book.typography()), (640.0, stepped));
    assert!(
        book.layouts().0.iter().all(|&(_, g)| g == book.layouts().1),
        "under the newest key"
    );
    assert_eq!(support::fresh_pages(3, stepped, &book.pages()[0]), book.pages().len());
    assert_eq!(anchor(&rt), before);
    assert!(holds(&rt, &before));
}

/// A jump made before a typography change's layout lands goes where it was going, under the new
/// key: the window moves with it.
#[test]
fn jump_mid_relayout_lands_on_its_target() {
    let mut rt = league(testing::services());
    testing::step_typography(
        &mut rt,
        Typography {
            line_height: 200,
            ..Typography::default()
        },
    );
    testing::jump_to(&mut rt, 5);
    settle(&mut rt);
    let book = book(&rt);
    assert_eq!((book.spine_index(), book.current()), (Some(5), 0));
    assert_eq!(book.position().unwrap().anchor, TextAnchor::default());
    assert!(
        book.layouts().0.iter().all(|&(_, g)| g == book.layouts().1),
        "under the new key"
    );
}

/// The folio follows the new layout: its pages left in the chapter (the book isn't counted here).
#[test]
fn folio_follows_relayout() {
    let mut rt = league_on_page_6(testing::services());
    let before = text_of(&rt, "page-label");
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 200,
            ..Typography::default()
        },
    );
    let book = book(&rt);
    let label = format!("{} left in chapter", book.pages().len() - book.current() - 1);
    assert_ne!(label, before);
    assert_eq!(text_of(&rt, "page-label"), label);
}

/// Nothing draws at rest once a typography change has landed, the panel open or closed.
#[test]
fn not_animating_after_typography_change() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    tap(&mut rt, up);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    for (what, close) in [("the panel open", false), ("the panel closed", true)] {
        if close {
            press(&mut rt, Key::Escape);
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
        }
        for frame in 0..600 {
            rt.frame(1.0 / 60.0);
            assert!(
                !rt.animating && rt.wake_deadline().is_none(),
                "{what}: asked for a frame at frame {frame}"
            );
        }
    }
}

/// A worker that ends while the window is laid out again (here on a memory warning that comes
/// with the change) fails the book, with the way back: the view doesn't wait on a layout that
/// won't come.
#[test]
fn worker_failing_mid_relayout_fails_the_book() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join(testing::fault::LAYOUT_EXITS_ON_A_MEMORY_WARNING);
    std::fs::copy(ook_testkit::fixture("pg1661.epub"), &copy).unwrap();
    let mut rt = league(Services {
        publication: Some(ook_ui::Source::Path(copy)),
        ..testing::services()
    });
    testing::step_typography(
        &mut rt,
        Typography {
            font_size: 150,
            ..Typography::default()
        },
    );
    rt.update(|s, tx| {
        ook_ui::on_memory_warning(s, tx);
    });
    settle(&mut rt);
    let status = book(&rt).status().clone();
    assert!(matches!(status, ook_ui::Status::Failed(_)), "{status:?}");
    assert!(rt.presented("back-to-library").is_some(), "the way back");
}

/// A typography change's span on the Mac (#204, for #207's device reading): from the stepper's
/// release to the first frame drawing the re-laid-out page landed on the reading position, each
/// step from the `testing` hook (`Book::typography_change_timings`). Three runs of 100 → 125 %
/// and back on The Red-Headed League's page 6, a library book (a real save). Gates nothing.
#[test]
#[ignore = "timing: `just perf`"]
fn typography_change_timing() {
    for run in 1..=3 {
        let library = testing::TestLibrary::new();
        let id = library.seed_fixture("pg1661.epub");
        let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
        settle(&mut rt);
        let cover = centre_of(&rt, &format!("cover-{id}"));
        click(&mut rt, cover);
        testing::jump_to(&mut rt, 3);
        settle(&mut rt);
        for _ in 0..5 {
            press(&mut rt, Key::Right);
        }
        open_panel(&mut rt);
        for key in ["font-size-up", "font-size-down"] {
            let at = centre_of(&rt, key);
            tap(&mut rt, at);
            let t = book(&rt).typography_change_timings();
            let release = t.release.expect("the release");
            let ms = |at: Option<std::time::Instant>, what: &str| {
                let at = at.unwrap_or_else(|| panic!("no {what} instant"));
                format!("{what} {:.1}", (at - release).as_secs_f64() * 1e3)
            };
            println!(
                "typography_change run {run} {key}: whole {:.1} ms; steps (ms from release): {}, {}, {}, {}, {}, {}, {}, {}, {}, {}",
                (t.frame.expect("the frame") - release).as_secs_f64() * 1e3,
                ms(t.saved, "saved"),
                ms(t.layout_received, "Job::Layout received"),
                ms(t.applied, "applied"),
                ms(t.paginated, "paginated"),
                ms(t.laid_sent, "Laid sent"),
                ms(t.landed, "landed"),
                ms(t.raster_received, "raster asked"),
                ms(t.rastered, "rastered"),
                ms(t.drawn_taken, "Drawn taken"),
                ms(t.frame, "frame"),
            );
        }
    }
}

mod support {
    use ook_core::{Publication, Typography};
    use ook_layout::{BookEngine, BookFonts, ContentDocument, Page, ReaderEngine, StylesheetCache, Viewport};

    /// How many pages pg1661's spine `index` lays out to under `typography`, fresh (a new engine,
    /// a parse and a cascade), at `like`'s page size.
    pub(super) fn fresh_pages(index: usize, typography: Typography, like: &Page) -> usize {
        let book = StylesheetCache::new(Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap());
        let mut engine = ReaderEngine::new();
        engine.register_book_fonts(&BookFonts::of(&book), &book);
        let (href, bytes) = (book.spine()[index].clone(), book.content_document(index).unwrap());
        let viewport = Viewport {
            width: like.width,
            height: like.height,
        };
        let document = ContentDocument {
            href: &href,
            bytes: &bytes,
        };
        engine
            .paginate(document, &book, &typography, viewport)
            .unwrap()
            .pages()
            .len()
    }
}
