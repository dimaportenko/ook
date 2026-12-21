//! The book counter and the book-wide folio (#360, slice 14's tracer; ADR-0008): a second after
//! the page on screen is drawn under a layout key, the book is counted on a thread of its own, and
//! the folio, the page's label and the turn announcement go book-wide when the count lands.
//!
//! The counter is held in every other test (`Services::count_hold`); these let it go
//! (`testing::counting`) on `links.epub` (4 spine items, a dozen pages), and wait for its one
//! message (`testing::land_count`), never the wall clock.

use ook_core::{Theme, Typography};
use ook_ui::testing::{self, settle};
use ook_ui::{Services, Source, Status};
use rune::a11y::{Node, Role, TreeUpdate};
use rune::{Key, KeyEvent, Mods, Runtime};

type Rt = Runtime<ook_ui::State>;

/// A Mac window at 2×: its page is 800 pt wide.
const MAC: (f32, f32) = (800.0, 600.0);
/// 320 pt, the narrowest page Ook supports.
const NARROW: (f32, f32) = (320.0, 568.0);

/// `links.epub`'s first chapter (spine 1), counted as in the apps.
fn counting(spine: usize) -> Services {
    testing::counting(Services {
        spine: Some(spine),
        ..testing::fixture_services("links.epub")
    })
}

fn open(services: Services, size: (f32, f32)) -> Rt {
    let mut rt = testing::headless(services, size, 2.0);
    settle(&mut rt);
    rt
}

/// Whether the folio's words have the book's total: its first part, before any ` · `, is "N of M"
/// and not the chapter's ("N of M in chapter").
pub(crate) fn has_total(folio: &str) -> bool {
    let first = folio.split(" · ").next().unwrap_or_default();
    first.contains(" of ") && !first.contains(" in chapter")
}

/// The folio, as drawn.
fn folio(rt: &Rt) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("page-label"))
        .and_then(|e| e.text)
        .expect("the folio is on screen")
}

fn node<'a>(tree: &'a TreeUpdate, key: &str) -> Option<&'a Node> {
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .map(|(_, n)| n)
}

/// The page on screen's accessibility label: what VoiceOver says of the page.
fn page_label(rt: &Rt) -> String {
    let page = rt.state.book().and_then(|b| b.spot()).expect("a page").page;
    let tree = rt.accessibility_tree();
    let node = node(&tree, &format!("page-{page}")).expect("the page's document");
    node.label().expect("a label").to_string()
}

/// What the screen reader was last asked to say (the live region's words).
fn announced(rt: &Rt) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Status)
        .and_then(|(_, n)| n.label().map(|l| l.trim_end_matches('\u{200b}').to_string()))
}

fn right(rt: &mut Rt) {
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    settle(rt);
}

/// The page on screen: its index in the chapter, the chapter's pages, and its book-wide number and
/// the book's total from the counts as the test reads them: the pages of every earlier spine item
/// plus its own.
fn where_(rt: &Rt) -> (usize, usize, Option<(usize, usize)>) {
    let book = rt.state.book().expect("a book");
    let spot = book.spot().expect("a page");
    let book_wide = testing::page_counts(rt).map(|counts| {
        let before: u32 = counts[..spot.spine_index].iter().sum();
        let total: u32 = counts.iter().sum();
        (before as usize + spot.page + 1, total as usize)
    });
    (spot.page, book.pages().len(), book_wide)
}

/// Runs `seconds` of virtual time at 60 Hz, asserting no frame is asked for.
fn assert_still_for(rt: &mut Rt, seconds: f64, state: &str) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "{state}: a frame was asked for at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// Until the count lands the folio shows the chapter part only, and the page's label says it's
/// the chapter's ("Page 1 of 3 in this chapter"); then the book part appears, in the one frame that
/// takes the count in, and the label and a turn's announcement are book-wide. The words are the
/// same at both widths, on one line inside the page (#398).
#[test]
fn the_folio_shows_the_chapter_part_until_counted() {
    for size in [MAC, NARROW] {
        let mut rt = open(counting(1), size);
        let (page, count, counted) = where_(&rt);
        assert!(count >= 3 && counted.is_none(), "{size:?}: {count} pages, {counted:?}");
        let chapter_part = format!("{} of {count} in chapter", page + 1);
        assert_eq!(folio(&rt), chapter_part, "{size:?}: before the count");
        assert_eq!(page_label(&rt), format!("Page {} of {count} in this chapter", page + 1));

        testing::count_book(&mut rt);
        let counts = testing::page_counts(&rt).expect("counted");
        assert_eq!(counts.len(), 4, "every spine item");
        assert_eq!(
            counts[1] as usize, count,
            "{size:?}: the chapter's count is its laid-out pages"
        );
        let (_, _, Some((number, total))) = where_(&rt) else {
            unreachable!()
        };
        assert_eq!(folio(&rt), format!("{number} of {total} · {chapter_part}"), "{size:?}");
        let ([x, _, width, height], _) = rt.presented("page-label").expect("the folio");
        assert!(height < 20.0, "{size:?}: one line, not {height} pt");
        assert!(
            x >= 0.0 && x + width <= size.0,
            "{size:?}: inside the page, {x} + {width}"
        );
        assert_eq!(page_label(&rt), format!("Page {number} of {total}"));

        right(&mut rt);
        assert_eq!(
            announced(&rt),
            Some(format!("Page {} of {total}", number + 1)),
            "{size:?}"
        );
        assert_eq!(page_label(&rt), format!("Page {} of {total}", number + 1));
    }
}

/// A resize lays the book out under a new key: from the moment it does, the old total is gone
/// (a total from another size is never drawn over the new pages), and once the page is drawn at
/// the new size and a second has passed, the book is counted again and the new total shows.
#[test]
fn a_resize_drops_the_total_until_recounted() {
    let mut rt = open(counting(1), MAC);
    testing::count_book(&mut rt);
    let before = testing::page_counts(&rt).expect("counted");
    let generation = rt.state.book().unwrap().layouts().1;

    rt.set_viewport((420.0, 600.0), 2.0);
    // Frame by frame, each update of the worker's taken in on its own between them: past the
    // resize's pause, the new layout's chapters and the page's new raster.
    let mut relaid = false;
    for frame in 0..200 {
        if relaid {
            break;
        }
        if testing::owed(&rt) {
            testing::await_update(&mut rt);
        }
        rt.frame(1.0 / 60.0);
        let book = rt.state.book().unwrap();
        let (held, latest) = book.layouts();
        let spine = book.spine_index().unwrap();
        let on_screen = held.iter().find(|&&(i, _)| i == spine).map(|&(_, g)| g);
        relaid |= on_screen == Some(latest) && latest != generation;
        // Every frame: a total is drawn only over a page of the layout it was counted under.
        if has_total(&folio(&rt)) {
            assert_eq!(on_screen, Some(generation), "frame {frame}: {}", folio(&rt));
        }
    }
    settle(&mut rt);
    assert!(relaid, "the resize laid the page on screen out again");
    let (page, count, counted) = where_(&rt);
    assert_eq!(counted, None);
    assert_eq!(folio(&rt), format!("{} of {count} in chapter", page + 1));

    testing::count_book(&mut rt);
    let after = testing::page_counts(&rt).expect("counted again");
    assert_ne!(after, before, "the narrower page has more pages");
    let (_, _, Some((number, total))) = where_(&rt) else {
        unreachable!()
    };
    assert!(
        folio(&rt).starts_with(&format!("{number} of {total} · ")),
        "{}",
        folio(&rt)
    );
}

/// A count whose wake lands before the test waits for it (a small book counts in a few ms) is
/// still landed: the wait counts wakes from the counter's start, not from when it began waiting
/// (#371's CI: `land_count` waited 30 s for a second wake that never came).
#[test]
fn a_count_that_woke_before_the_wait_still_lands() {
    let mut rt = open(counting(1), MAC);
    testing::start_count(&mut rt);
    testing::await_count_wake(&rt);
    testing::land_count(&mut rt);
    assert!(testing::page_counts(&rt).is_some(), "counted");
    assert!(has_total(&folio(&rt)), "the total drawn: {}", folio(&rt));
}

/// A key change while a count is under way (the counter held between its chapters): the old
/// counter is dropped at once and stops at its next chapter, sending nothing and waking no one; no
/// total is drawn over the new layout; and the book is counted again under the new key, its
/// counts the ones a count at that size gives.
#[test]
fn a_key_change_mid_count_drops_the_old_count() {
    let mut rt = open(testing::hold_count_between_chapters(counting(1)), MAC);
    testing::start_count(&mut rt);
    let wakes = testing::count_wakes(&rt);

    rt.set_viewport((420.0, 600.0), 2.0);
    for frame in 0..200 {
        if testing::owed(&rt) {
            testing::await_update(&mut rt);
        }
        rt.frame(1.0 / 60.0);
        assert!(!has_total(&folio(&rt)), "frame {frame}: a total: {}", folio(&rt));
        if !testing::owed(&rt) && frame > 20 {
            break;
        }
    }
    settle(&mut rt);
    assert!(!testing::counting_now(&rt), "the old count outlived its key");
    testing::release_count_between_chapters(&mut rt);
    assert_eq!(testing::join_dropped_counters(&mut rt), 1, "the old counter's thread");
    assert_eq!(testing::count_wakes(&rt), wakes, "the dropped count woke the app");
    rt.frame(0.0);
    assert!(!has_total(&folio(&rt)), "{}", folio(&rt));

    testing::count_book(&mut rt);
    let counts = testing::page_counts(&rt).expect("counted under the new key");
    let mut fresh = open(counting(1), (420.0, 600.0));
    testing::count_book(&mut fresh);
    assert_eq!(Some(counts), testing::page_counts(&fresh), "a count at that size");
    let (_, _, Some((number, total))) = where_(&rt) else {
        unreachable!()
    };
    assert!(
        folio(&rt).starts_with(&format!("{number} of {total} · ")),
        "{}",
        folio(&rt)
    );
}

/// Once the book is counted, a turn through all of it numbers each page one more than the last,
/// across every chapter boundary, from `1 of N` to `N of N`; each chapter's count is the pages the
/// strip turns through in it; and the page's label and the announcement say the same number.
#[test]
fn book_wide_numbers_run_on_across_chapters() {
    let mut rt = open(counting(0), MAC);
    testing::count_book(&mut rt);
    let counts = testing::page_counts(&rt).expect("counted");
    let total: u32 = counts.iter().sum();
    let total = total as usize;
    let mut seen = std::collections::BTreeSet::new();
    for number in 1..=total {
        let book = rt.state.book().unwrap();
        let spot = book.spot().unwrap();
        assert_eq!(
            book.pages().len(),
            counts[spot.spine_index] as usize,
            "spine {}",
            spot.spine_index
        );
        seen.insert(spot.spine_index);
        assert_eq!(where_(&rt).2, Some((number, total)), "at {spot:?}");
        assert_eq!(page_label(&rt), format!("Page {number} of {total}"));
        assert!(
            folio(&rt).starts_with(&format!("{number} of {total}")),
            "{}",
            folio(&rt)
        );
        if number > 1 {
            let said = announced(&rt).expect("the turn is announced");
            assert!(said.ends_with(&format!("age {number} of {total}")), "{said}");
        }
        if number < total {
            right(&mut rt);
        }
    }
    assert_eq!(seen.len(), counts.len(), "every chapter turned through");
    right(&mut rt);
    assert_eq!(where_(&rt).2, Some((total, total)), "no page past the last");
}

/// The theme isn't in the layout key (#203): a theme change keeps the count, and starts none.
#[test]
fn a_theme_change_keeps_the_count() {
    let mut rt = open(counting(1), MAC);
    testing::count_book(&mut rt);
    let shown = folio(&rt);
    assert!(has_total(&shown), "{shown}");
    testing::choose_theme(&mut rt, Theme::Night);
    assert_eq!(rt.state.book().unwrap().shown_theme(), Theme::Night);
    assert_eq!(folio(&rt), shown);
    assert_still_for(&mut rt, 3.0, "after the theme change");
    assert!(testing::page_counts(&rt).is_some());
}

/// A typography change is a new key too: the total goes, and the book is counted again under the
/// new settings, its chapter's count the pages the strip now turns through.
#[test]
fn a_typography_change_recounts_under_the_new_settings() {
    let mut rt = open(counting(1), MAC);
    testing::count_book(&mut rt);
    let before = testing::page_counts(&rt).expect("counted");
    testing::choose_typography(
        &mut rt,
        Typography {
            font_size: 200,
            ..Typography::default()
        },
    );
    assert_eq!(where_(&rt).2, None, "the old total over the new pages");
    testing::count_book(&mut rt);
    let after = testing::page_counts(&rt).expect("counted again");
    let (_, count, _) = where_(&rt);
    assert_eq!(after[1] as usize, count, "counted under the new settings");
    assert!(after[1] > before[1], "{before:?} → {after:?}");
}

/// Frames at rest (#359, story 12): the count's start is one wake, a second after the page is
/// drawn; while the counter works the app asks for no frame (no animation, no wake); its count
/// lands in one view run; then nothing is drawn.
#[test]
fn counting_draws_no_frames_until_it_lands() {
    // Not before the page on screen is drawn: with its raster held back, nothing is armed.
    let mut rt = open(testing::hold_rasters(counting(1)), MAC);
    assert_eq!(rt.wake_deadline(), None, "a count due before the page was drawn");
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    rt.check_live_only(false);
    let drawn_at = rt.clock();
    let due = rt.wake_deadline().expect("the count's start is a wake");
    assert!(
        (due - drawn_at - 1.0).abs() < 0.1,
        "a second after the page is drawn: {due} from {drawn_at}"
    );
    assert!(!rt.animating);

    testing::start_count(&mut rt);
    assert!(
        !rt.animating && rt.wake_deadline().is_none(),
        "the count asked for frames (deadline {:?})",
        rt.wake_deadline()
    );
    let runs = rt.stats.rebuilds;
    testing::land_count(&mut rt);
    assert_eq!(rt.stats.rebuilds, runs + 1, "the count landed in one view run");
    assert!(has_total(&folio(&rt)), "{}", folio(&rt));
    assert_still_for(&mut rt, 10.0, "after the count");
}

/// A panic in the count (author CSS reaches a lot of layout code) is caught: the book stays
/// readable on the chapter part of the folio, and it isn't counted again under the same key.
#[test]
fn a_panic_in_the_count_leaves_the_book_readable() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let copy = dir.path().join(testing::fault::COUNT_PANICS);
    std::fs::copy(ook_testkit::fixture("links.epub"), &copy).expect("the fixture copies");
    let mut rt = open(
        Services {
            publication: Some(Source::Path(copy)),
            ..counting(1)
        },
        MAC,
    );
    testing::count_book(&mut rt);
    assert_eq!(testing::page_counts(&rt), None);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Ready));
    let (page, count, _) = where_(&rt);
    assert_eq!(folio(&rt), format!("{} of {count} in chapter", page + 1));
    assert_still_for(&mut rt, 3.0, "after the failed count");
    right(&mut rt);
    assert_eq!(where_(&rt).0, page + 1, "the book turns");
}

// ---- The count's lifecycle (#361) ----

/// Resizes the window to `width` × 600 and runs the relayout to rest, without the count's start
/// (a wake a second on).
fn resize_to(rt: &mut Rt, width: f32) {
    let generation = rt.state.book().unwrap().layouts().1;
    rt.set_viewport((width, 600.0), 2.0);
    // Past the resize's pause, taking in what the worker owes as it comes.
    for _ in 0..120 {
        if testing::owed(rt) {
            testing::await_update(rt);
        }
        rt.frame(1.0 / 60.0);
        if rt.state.book().unwrap().layouts().1 != generation && !testing::owed(rt) {
            break;
        }
    }
    settle(rt);
    assert_ne!(
        rt.state.book().unwrap().layouts().1,
        generation,
        "{width} laid the book out again"
    );
}

/// Rotating back (here: a resize back) shows the total at once: the key is looked up in the cache,
/// so no counter starts, none wakes the app, and nothing is asked of a clock. A fifth key drops
/// the least recently used one: back at the first, it's counted again, and the fourth is still
/// kept.
#[test]
fn rotating_back_reuses_the_count() {
    let mut rt = open(counting(1), MAC);
    testing::count_book(&mut rt);
    let first = testing::page_counts(&rt).expect("counted");

    resize_to(&mut rt, 420.0);
    assert_eq!(testing::page_counts(&rt), None, "a new key's count isn't in yet");
    testing::count_book(&mut rt);
    let second = testing::page_counts(&rt).expect("counted");
    assert_ne!(first, second);

    let wakes = testing::count_wakes(&rt);
    resize_to(&mut rt, MAC.0);
    assert_eq!(
        testing::page_counts(&rt),
        Some(first.clone()),
        "the total comes back with the page"
    );
    assert!(
        !testing::counting_now(&rt) && rt.wake_deadline().is_none(),
        "a recount was asked for"
    );
    let (_, _, book_wide) = where_(&rt);
    assert!(book_wide.is_some() && has_total(&folio(&rt)), "{}", folio(&rt));
    assert_still_for(&mut rt, 3.0, "after rotating back");
    assert_eq!(testing::count_wakes(&rt), wakes, "no counter ran on the way back");

    // Three more keys make five: the least recently used (the 420 pt one) goes, the first, used
    // again just now, stays.
    for width in [500.0, 600.0, 700.0] {
        resize_to(&mut rt, width);
        testing::count_book(&mut rt);
    }
    resize_to(&mut rt, MAC.0);
    assert!(
        testing::page_counts(&rt).is_some(),
        "the first key was used last but three"
    );
    resize_to(&mut rt, 420.0);
    assert_eq!(
        testing::page_counts(&rt),
        None,
        "the fifth key dropped the least recently used"
    );
    assert!(!testing::counting_now(&rt));
    testing::count_book(&mut rt);
    assert_eq!(testing::page_counts(&rt), Some(second), "counted again, the same");
}

/// A live Mac resize changes the key every 150 ms or so: the window stepped every 0.5 s starts
/// no count until a second after its last step, and then counts.
#[test]
fn a_count_waits_a_second_after_the_last_resize_step() {
    let mut rt = open(counting(1), MAC);
    // 60 Hz, the worker's updates taken in as they come.
    let run = |rt: &mut Rt, seconds: f64, counting: bool| {
        for _ in 0..(seconds * 60.0) as usize {
            if testing::owed(rt) {
                testing::await_update(rt);
            }
            rt.frame(1.0 / 60.0);
            assert_eq!(testing::counting_now(rt), counting, "at {} s", rt.clock());
        }
    };
    for step in 0..6 {
        rt.set_viewport((700.0 + 10.0 * step as f32, 600.0), 2.0);
        run(&mut rt, 0.5, false);
    }
    // A second after the last step, the quiet isn't over: it ran from when the page was drawn.
    run(&mut rt, 0.5, false);
    for _ in 0..240 {
        if testing::counting_now(&rt) {
            break;
        }
        if testing::owed(&rt) {
            testing::await_update(&mut rt);
        }
        rt.frame(1.0 / 60.0);
    }
    assert!(testing::counting_now(&rt), "no count started once the window was still");
    testing::land_count(&mut rt);
    assert!(has_total(&folio(&rt)), "{}", folio(&rt));
}

/// A memory warning stops a count under way after its chapter, keeps the totals it has, and the
/// count starts again after the quiet second.
#[test]
fn a_memory_warning_restarts_the_count() {
    let mut rt = open(testing::hold_count_between_chapters(counting(1)), MAC);
    testing::start_count(&mut rt);
    let wakes = testing::count_wakes(&rt);
    // Asks for a frame (`update_if` runs no poll), whose poll arms the restart's quiet second.
    assert!(rt.update_if(ook_ui::on_memory_warning), "no frame asked for");
    assert!(!testing::counting_now(&rt), "the count outlived the warning");
    testing::release_count_between_chapters(&mut rt);
    assert_eq!(testing::join_dropped_counters(&mut rt), 1);
    assert_eq!(testing::count_wakes(&rt), wakes, "the cancelled count woke the app");
    rt.frame(0.0);
    // The restart waits its quiet second.
    let due = rt.wake_deadline().expect("the restart is a wake");
    assert!((due - rt.clock() - 1.0).abs() < 0.1, "{due} from {}", rt.clock());
    assert!(!testing::counting_now(&rt));
    testing::count_book(&mut rt);
    let counted = testing::page_counts(&rt).expect("counted again");
    let shown = folio(&rt);
    assert!(has_total(&shown), "{shown}");

    // A counted book keeps its totals, and nothing restarts.
    rt.update_if(ook_ui::on_memory_warning);
    assert_eq!(testing::page_counts(&rt), Some(counted));
    assert_eq!(folio(&rt), shown);
    assert_still_for(&mut rt, 3.0, "after a warning on a counted book");
}

/// A count that has finished and not been taken in yet isn't thrown away by a memory warning.
#[test]
fn a_memory_warning_keeps_a_finished_count() {
    let mut rt = open(counting(1), MAC);
    testing::start_count(&mut rt);
    testing::finish_count(&mut rt);
    assert!(rt.update_if(ook_ui::on_memory_warning), "no frame asked for");
    assert!(testing::page_counts(&rt).is_some(), "the finished count was dropped");
    assert!(!testing::counting_now(&rt));
    rt.frame(0.0);
    assert!(has_total(&folio(&rt)), "{}", folio(&rt));
}

/// The debug cross-check: a chapter laid out for the window under a key the book has a count for
/// must have the pages the count says, so a deliberately wrong count is caught the moment a
/// chapter is laid out under it.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "count cross-check: spine")]
fn a_wrong_count_is_caught_when_a_chapter_is_laid_out() {
    let mut rt = open(counting(1), MAC);
    let right_counts = {
        let mut fresh = open(counting(1), MAC);
        testing::count_book(&mut fresh);
        testing::page_counts(&fresh).expect("counted")
    };
    let mut wrong = right_counts;
    wrong[3] += 1;
    testing::feed_count(&mut rt, wrong);
    // Spine 3 isn't in the window yet: turn on until it's laid out.
    for _ in 0..40 {
        right(&mut rt);
    }
}

/// The same check as the count lands: the one held chapter that disagrees with it. (Only the
/// chapter on screen is off, so the check has to look at the right entry.)
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "count cross-check: spine")]
fn a_mismatch_is_caught_for_the_chapters_already_held() {
    let mut fresh = open(counting(1), MAC);
    testing::count_book(&mut fresh);
    let mut counts = testing::page_counts(&fresh).expect("counted");
    // Every entry right but the page on screen's chapter, a page over.
    counts[1] += 1;
    let mut rt = open(counting(1), MAC);
    testing::feed_count(&mut rt, counts);
}
