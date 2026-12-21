//! The ToC's page numbers (#375, slice 15's tracer; spec #374): the counter records the page each
//! ToC entry lands on in its chapter, and the open ToC shows each entry's book-wide page once the
//! book is counted under the layout on screen.
//!
//! On the ToC test book built in code (`ook_testkit::toc_book`, a few KB), never pg1661, with the
//! counter let go (`testing::counting`) and its one message waited for (`testing::land_count`).

use ook_testkit::toc_book_entry as entry;
use ook_ui::testing::{self, settle};
use ook_ui::{Services, Source, Status};
use rune::{Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

/// An iPhone's window, where a ToC tap is a touch.
const PHONE: (f32, f32) = (390.0, 844.0);

/// The test book, on its long chapter's first page, counted as in the apps.
fn open() -> Rt {
    let services = testing::counting(Services::compiled_in(ook_testkit::toc_book()));
    let mut rt = testing::headless(services, PHONE, 2.0);
    settle(&mut rt);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Ready));
    rt
}

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

/// What `key`'s text element draws.
fn drawn(rt: &Rt, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("{key} isn't on screen"))
}

/// A finger's tap at the centre of `key`.
fn tap(rt: &mut Rt, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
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

/// Every row's, title's and number cell's rect, in entry order.
fn geometry(rt: &Rt) -> Vec<[[f32; 4]; 3]> {
    (0..entries(rt))
        .map(|i| ["", "-label", "-number"].map(|part| rect(rt, &format!("toc-{i}{part}"))))
        .collect()
}

/// The page a ToC number shows is the page a tap on that entry lands on (#374 §1): for the entry
/// at a fragment a page or more into its chapter, one with no fragment and one whose fragment the
/// chapter doesn't have (it lands on the chapter's start, #17), the number drawn in the row is the
/// book-wide page the folio shows after a finger taps the row.
#[test]
fn a_toc_number_is_where_its_tap_lands() {
    let mut rt = open();
    testing::count_book(&mut rt);
    let in_chapter = testing::toc_counts(&rt).expect("counted");
    assert!(
        in_chapter[entry::FRAGMENT] >= 1,
        "the fragment is a page or more in: {in_chapter:?}"
    );
    // Last the fragment, so the two at the chapter's start aren't a page the book is already on.
    for i in [
        entry::SECOND,
        entry::FRAGMENT,
        entry::MISSING,
        entry::START,
        entry::FRAGMENT,
    ] {
        open_toc(&mut rt);
        let number = drawn(&rt, &format!("toc-{i}-page"));
        assert!(!number.is_empty(), "entry {i} has no number");
        tap(&mut rt, &format!("toc-{i}"));
        assert!(rt.presented("toc-list").is_none(), "the ToC stayed open");
        let folio = drawn(&rt, "page-label");
        let landed = folio.split(' ').next().unwrap_or_default();
        assert_eq!(
            number, landed,
            "entry {i}: the ToC said {number}, the tap landed on {folio:?}"
        );
    }
}

/// Before the count lands the ToC's number cells are there and empty (#374 §3); the count fills
/// them all in the one frame that takes it in, and no row, title or cell moves: the column is
/// reserved from the ToC's first frame, four tabular figures wide. Each number sits on its title's
/// first line, right-aligned at the row's 12 pt padding (§4), and four figures fit the column. A
/// book whose last number has five figures widens the column once, by one figure (the user's
/// answer 1).
#[test]
fn the_toc_shows_no_numbers_until_counted() {
    let mut rt = open();
    open_toc(&mut rt);
    let n = entries(&rt);
    for i in 0..n {
        assert_eq!(drawn(&rt, &format!("toc-{i}-page")), "", "entry {i} before the count");
    }
    let before = geometry(&rt);
    testing::count_book(&mut rt);
    assert!(rt.presented("toc-list").is_some(), "the count closed the ToC");
    for i in 0..n {
        let number = drawn(&rt, &format!("toc-{i}-page"));
        assert!(number.parse::<usize>().is_ok(), "entry {i}'s number is {number:?}");
    }
    assert_eq!(
        geometry(&rt),
        before,
        "a row, title or cell moved when the count landed"
    );
    for (i, [row, title, cell]) in before.iter().enumerate() {
        // The digits' own rect: the cell stretches to the title's height.
        let digits = rect(&rt, &format!("toc-{i}-page"));
        assert_eq!(
            title[1], digits[1],
            "entry {i}'s number isn't on its title's first line"
        );
        let right = cell[0] + cell[2];
        assert!(
            (row[0] + row[2] - 12.0 - right).abs() < 0.01,
            "entry {i}'s number ends at {right}, not 12 pt in from {row:?}"
        );
        assert!(
            title[0] + title[2] + 12.0 <= cell[0] + 0.01,
            "entry {i}'s title runs into its number"
        );
    }
    // Four figures fit the column; a fifth widens it by one figure, once the count says so. The
    // `linear="no"` document (spine 2, not held from spine 0) counted long puts the last entry's
    // number at four figures, then five.
    let pages = testing::page_counts(&rt).expect("counted");
    let width = before[0][2][2];
    let page = format!("toc-{}-page", entry::LONG_TITLE);
    for (notes, figures) in [(9000, 4), (99_000, 5)] {
        let mut long = pages.clone();
        long[2] = notes;
        testing::feed_count(&mut rt, long);
        settle(&mut rt);
        assert_eq!(drawn(&rt, &page).len(), figures);
        let cell = rect(&rt, &format!("toc-{}-number", entry::LONG_TITLE));
        let digits = rect(&rt, &page);
        assert!(
            digits[2] <= cell[2] && (digits[0] + digits[2] - cell[0] - cell[2]).abs() < 0.01,
            "{figures} figures {digits:?} aren't right-aligned in their column {cell:?}"
        );
        let expected = width * figures as f32 / 4.0;
        assert!(
            (cell[2] - expected).abs() < 0.01,
            "{figures} figures: the column is {}",
            cell[2]
        );
    }
}

/// The numbers are for the eye (#374 decision 4): each row is a button labelled with its title
/// alone, with the numbers shown, and no node of the accessibility tree carries a number.
#[test]
fn toc_numbers_are_hidden_from_accessibility() {
    let mut rt = open();
    testing::count_book(&mut rt);
    open_toc(&mut rt);
    let toc = rt.state.book().unwrap().toc().to_vec();
    let numbers: Vec<String> = (0..toc.len()).map(|i| drawn(&rt, &format!("toc-{i}-page"))).collect();
    assert!(numbers.iter().all(|n| !n.is_empty()), "{numbers:?}");
    let tree = rt.accessibility_tree();
    for (i, entry) in toc.iter().enumerate() {
        let row = (tree.nodes.iter())
            .find(|(_, n)| n.author_id() == Some(&format!("toc-{i}")))
            .map(|(_, n)| n)
            .unwrap_or_else(|| panic!("row {i} isn't in the tree"));
        assert_eq!(row.label(), Some(entry.label.as_str()), "row {i}'s label");
    }
    for (_, node) in &tree.nodes {
        let id = node.author_id().unwrap_or_default();
        assert!(
            !id.ends_with("-page") && !id.ends_with("-number"),
            "{id} is in the tree"
        );
        for said in [node.label(), node.value(), node.description()].into_iter().flatten() {
            assert!(!numbers.iter().any(|n| said == n), "{id} says {said:?}, a ToC number");
        }
    }
}

/// Whether ToC entry `i` shows a number, and the folio has the book's total, as drawn.
fn shown(rt: &Rt, i: usize) -> (bool, bool) {
    let text = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap_or_default()
    };
    (
        !text(&format!("toc-{i}-page")).is_empty(),
        crate::counting::has_total(&text("page-label")),
    )
}

/// Asserts the ToC shows a number exactly when the folio has the book's total, as drawn.
fn assert_gated(rt: &Rt, when: &str) {
    let (number, total) = shown(rt, entry::FRAGMENT);
    assert_eq!(number, total, "{when}: a number with the folio's total {total}");
}

/// Turns the phone to `size` and runs every frame to rest, asserting in each that the ToC shows
/// its numbers exactly when the folio has its total (#374 §3, the folio's gate). With `cached`
/// (the new key's count is kept), the relayout is made at once, when the resize registers, and
/// before the worker's reply can be taken in the book is asked: counted under the new key, the
/// page on screen still under the old one, so neither the folio's total nor the ToC's numbers.
/// Returns whether the numbers are shown at the end.
fn rotate_watching(rt: &mut Rt, size: (f32, f32), cached: bool) -> bool {
    rt.set_viewport(size, 2.0);
    let generation = rt.state.book().unwrap().layouts().1;
    if cached {
        // `frame(0.0)` doesn't register the resize: its first frame arms the pause's wake.
        for frame in 0.. {
            rt.frame(1.0 / 60.0);
            assert_gated(rt, &format!("{size:?}, frame {frame} of the pause"));
            // The resize's pause (150 ms), not another wake, such as a count's restart (1 s).
            if rt.wake_deadline().is_some_and(|due| due - rt.clock() < 0.5) {
                break;
            }
            assert!(frame < 10, "{size:?}: the resize armed no wake");
        }
        testing::settle_resize_now(rt);
        let book = rt.state.book().unwrap();
        assert_ne!(book.layouts().1, generation, "{size:?}: not laid out again");
        assert!(
            testing::page_counts(rt).is_some(),
            "{size:?}: the new key's count isn't recalled"
        );
        assert_eq!(
            book.book_page(),
            None,
            "{size:?}: a total over a page from the other size"
        );
        assert_eq!(
            book.toc_pages(),
            None,
            "{size:?}: ToC numbers over a page from the other size"
        );
    }
    for frame in 0..240 {
        if testing::owed(rt) {
            testing::await_update(rt);
        }
        rt.frame(1.0 / 60.0);
        assert_gated(rt, &format!("{size:?}, frame {frame}"));
        if rt.state.book().unwrap().layouts().1 != generation && !testing::owed(rt) && !rt.animating {
            break;
        }
    }
    settle(rt);
    assert_gated(rt, &format!("{size:?} at rest"));
    shown(rt, entry::FRAGMENT).0
}

/// The numbers follow the folio's gate (#374 §3), in every frame, through the whole lifecycle on
/// one runtime (#376): a resize or rotation drops them with the folio's total
/// (`a_resize_blanks_the_toc_numbers_until_recounted`: never a stale number, in any frame), and
/// rotating back brings them back from the cache (`rotating_back_shows_the_toc_numbers_from_the_
/// cache`) only once the page on screen is laid out under that key again, never a number from the
/// other size before, and with no counter run. Then a theme change keeps them
/// (`a_theme_change_keeps_the_toc_numbers`), and a memory warning that cancels a count in flight
/// leaves the cached ones. (Headless, no view runs between the relayout and the
/// chapter's landing, so that moment is read from `Book::toc_pages` itself: in the apps any view
/// run there, a scroll of the ToC, would draw it.)
#[test]
fn the_toc_numbers_show_only_with_the_folio_s_total() {
    // The counter is held between its chapters, so a count can be in flight when a test says.
    let services = testing::hold_count_between_chapters(Services::compiled_in(ook_testkit::toc_book()));
    let mut rt = testing::headless(testing::counting(services), PHONE, 2.0);
    settle(&mut rt);
    let count = |rt: &mut Rt| {
        testing::start_count(rt);
        testing::release_count_between_chapters(rt);
        testing::land_count(rt);
    };
    count(&mut rt);
    open_toc(&mut rt);
    assert_eq!(shown(&rt, entry::FRAGMENT), (true, true));
    let numbers = |rt: &Rt| -> Vec<String> { (0..entries(rt)).map(|i| drawn(rt, &format!("toc-{i}-page"))).collect() };
    let portrait = numbers(&rt);
    let landscape = (PHONE.1, PHONE.0);
    assert!(!rotate_watching(&mut rt, landscape, false), "a number after rotating");
    assert!(
        numbers(&rt).iter().all(String::is_empty),
        "a number drawn after rotating"
    );
    count(&mut rt);
    let sideways = numbers(&rt);
    assert_ne!(sideways, portrait, "the landscape page has other numbers");
    // Both keys counted: rotating back is a cache hit, with no counter run.
    let wakes = testing::count_wakes(&rt);
    assert!(
        rotate_watching(&mut rt, PHONE, true),
        "the cached count's numbers didn't come back"
    );
    assert_eq!(numbers(&rt), portrait, "the cached numbers are the ones from before");
    assert_eq!(testing::count_wakes(&rt), wakes, "a count ran");
    assert!(!testing::counting_now(&rt), "a count is under way");
    // A theme change keeps them (the theme isn't in the key).
    testing::choose_theme(&mut rt, ook_core::Theme::Night);
    assert_eq!(numbers(&rt), portrait, "the theme change took the numbers");
    assert_gated(&rt, "after the theme change");
    // A memory warning cancels a count in flight and keeps the cached results (#361): a third,
    // uncounted size starts a count, held before its second chapter; the warning stops it; and
    // rotating back to the counted size brings its numbers back with no recount.
    assert!(
        !rotate_watching(&mut rt, (360.0, 780.0), false),
        "a number at a third size"
    );
    testing::close_count_between_chapters(&mut rt);
    testing::start_count(&mut rt);
    assert!(testing::counting_now(&rt), "no count in flight");
    let wakes = testing::count_wakes(&rt);
    assert!(rt.update_if(ook_ui::on_memory_warning), "no frame asked for");
    assert!(!testing::counting_now(&rt), "the count outlived the warning");
    testing::release_count_between_chapters(&mut rt);
    assert_eq!(testing::join_dropped_counters(&mut rt), 1);
    assert_eq!(testing::count_wakes(&rt), wakes, "the cancelled count woke the app");
    assert!(
        rotate_watching(&mut rt, PHONE, true),
        "the cached numbers didn't come back after the warning"
    );
    assert_eq!(numbers(&rt), portrait, "the memory warning took the cached numbers");
    assert!(!testing::counting_now(&rt), "a recount started");
    assert_eq!(testing::count_wakes(&rt), wakes, "a count ran");
}

/// The counted book's ToC numbers, from the book itself, by entry.
fn counted() -> (Rt, Vec<usize>, Vec<u32>) {
    let mut rt = open();
    testing::count_book(&mut rt);
    let numbers = (rt.state.book().unwrap().toc_pages().expect("counted"))
        .into_iter()
        .map(|n| n.expect("every entry has a page"))
        .collect();
    let pages = testing::page_counts(&rt).expect("counted");
    (rt, numbers, pages)
}

/// An entry whose `#id` names no element of its document shows its chapter's first page, where a
/// tap lands (#17, #374 §2), the same number as the entry with no fragment, and the counter says
/// nothing about it: `Chapter::target_page` doesn't log (the landing does, once, on the tap).
#[test]
fn a_missing_fragment_shows_its_chapter_start() {
    let (rt, n, _) = counted();
    assert_eq!(n[entry::MISSING], n[entry::START], "{n:?}");
    assert_eq!(n[entry::START], 1, "the first chapter's first page");
    assert!(
        n[entry::FRAGMENT] > n[entry::MISSING],
        "a real fragment is further in: {n:?}"
    );
    assert_eq!(testing::toc_counts(&rt).expect("counted")[entry::MISSING], 0);
}

/// Duplicate targets show the same number, and different targets on one page each show it: no
/// "same as above" blanking (#374 §2). The cells are drawn, not just derived.
#[test]
fn duplicate_targets_show_the_same_number() {
    let (mut rt, n, _) = counted();
    assert_eq!(n[entry::DUPLICATE], n[entry::SECOND], "{n:?}");
    assert_eq!(n[entry::SAME_PAGE], n[entry::FRAGMENT], "{n:?}");
    open_toc(&mut rt);
    for (a, b) in [
        (entry::DUPLICATE, entry::SECOND),
        (entry::SAME_PAGE, entry::FRAGMENT),
        (entry::MISSING, entry::START),
    ] {
        let (a, b) = (
            drawn(&rt, &format!("toc-{a}-page")),
            drawn(&rt, &format!("toc-{b}-page")),
        );
        assert!(!a.is_empty(), "a blank where a number repeats");
        assert_eq!(a, b);
    }
}

/// A `linear="no"` document is counted, as the strip turns through it, so its entry is numbered in
/// spine order: after the chapter before it, before the chapter after it (#374 §2).
#[test]
fn a_non_linear_document_s_entry_is_numbered_in_spine_order() {
    let (_, n, pages) = counted();
    let before: u32 = pages[..2].iter().sum();
    assert_eq!(n[entry::NOTES], before as usize + 1, "{n:?} over {pages:?}");
    assert_eq!(n[entry::LONG_TITLE], (before + pages[2]) as usize + 1);
    assert!(n[entry::SECOND] < n[entry::NOTES] && n[entry::NOTES] < n[entry::LONG_TITLE]);
}

/// A count that fails (a panic, #129) leaves the ToC's numbers blank and the column reserved: every
/// cell empty and no row, title or cell moves, and nothing is counted again (#374 §2).
#[test]
fn a_failed_count_leaves_the_toc_blank() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let copy = dir.path().join(testing::fault::COUNT_PANICS);
    std::fs::write(&copy, ook_testkit::toc_book()).expect("the book is written");
    let services = testing::counting(Services {
        publication: Some(Source::Path(copy)),
        ..Services::library(None)
    });
    let mut rt = testing::headless(services, PHONE, 2.0);
    settle(&mut rt);
    open_toc(&mut rt);
    let before = geometry(&rt);
    testing::count_book(&mut rt);
    assert_eq!(testing::page_counts(&rt), None, "the count failed");
    assert_eq!(rt.state.book().unwrap().toc_pages(), None);
    assert!(rt.presented("toc-list").is_some());
    for i in 0..entries(&rt) {
        assert_eq!(
            drawn(&rt, &format!("toc-{i}-page")),
            "",
            "entry {i} after the failed count"
        );
    }
    assert_eq!(geometry(&rt), before, "the column wasn't reserved");
}

/// The debug cross-check covers the ToC (#375, ADR-0008): a count whose page for a ToC entry
/// differs from where the shared rule lands it in the held chapter is caught as it lands.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "count cross-check: ToC entry 1")]
fn a_wrong_toc_page_is_caught_when_the_count_lands() {
    let mut rt = open();
    testing::count_book(&mut rt);
    let pages = testing::page_counts(&rt).expect("counted");
    let mut toc = testing::toc_counts(&rt).expect("counted");
    toc[entry::FRAGMENT] += 1;
    testing::feed_toc_count(&mut rt, pages, toc);
}
