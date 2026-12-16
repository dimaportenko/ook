//! "Opening…" (#130): a book that takes a moment shows it after 300 ms, never a blank page, and
//! never before; the failed screen is never hidden or delayed by it, and nothing is left asking
//! for frames while the book waits or once it shows. The layout worker is held with
//! `testing::hold_opening`, so how long the book loads is the virtual clock's business alone.

use ook_ui::testing::{self, TestLibrary, settle};
use ook_ui::{Services, Source, Status};
use rune::Runtime;

type Rt = Runtime<ook_ui::State>;

const PHONE: (f32, f32) = (390.0, 844.0);

/// A book held loading, the first frame run (which starts the timer), on the virtual clock at 0.
fn held(services: Services) -> Rt {
    let mut rt = testing::headless(testing::hold_opening(services), PHONE, 3.0);
    // An iPhone has no traffic lights (the headless runtime reports the macOS host's).
    rt.set_titlebar_inset(0.0);
    rt.frame(0.0);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Loading));
    rt
}

fn says_opening(rt: &Rt) -> bool {
    // Not the accessibility tree: Rune keeps the announcement's text in it after the screen
    // has moved on.
    rt.presented("opening").is_some()
}

/// What the view draws below the chrome (the page's part, #198) at scale 3 that isn't white
/// paper: the darkest channel and the bounding box (x0, y0, x1, y1) in device pixels of the whole
/// view, `None` when it is all paper. (Not `capture_subtree_pixels("opening")`: that subtree's
/// transparent pixels read as black.)
fn ink(rt: &mut Rt) -> Option<(u8, [usize; 4])> {
    let ([_, top, _, height], _) = rt.presented("chrome").expect("the chrome shows while loading");
    // Past the chrome group's soft shadow over the page's top margin (#318 §2: 3 pt down, 12 pt
    // of blur), which the chrome paints over the page (`paint_order`): it isn't the page's.
    let below = ((top + height + 16.0) * 3.0).ceil() as usize;
    let pixels = rt.capture_subtree_pixels("book").expect("the view draws");
    let (w, h, rgba) = pixels.to_rgba().expect("CPU pixels");
    let (w, h) = (w as usize, h as usize);
    assert_eq!((w, h), (1170, 2532), "the view is drawn at 3x");
    let mut found: Option<(u8, [usize; 4])> = None;
    // The Day paper's darkest channel: what plain paper reads.
    let paper = ook_core::Theme::Day.colors().0.into_iter().min().unwrap();
    for y in below..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let min = rgba[i].min(rgba[i + 1]).min(rgba[i + 2]);
            if min == paper {
                continue;
            }
            let (darkest, [x0, y0, x1, y1]) = found.get_or_insert((min, [x, y, x, y]));
            *darkest = (*darkest).min(min);
            (*x0, *y0, *x1, *y1) = ((*x0).min(x), (*y0).min(y), (*x1).max(x), (*y1).max(y));
        }
    }
    found
}

/// Nothing asks for another frame, but (optionally) the one wake the timer has armed.
fn at_rest(rt: &Rt) -> bool {
    !rt.animating && rt.wake_deadline().is_none()
}

/// A fault-named copy of the fixture, as a loose book.
fn loose(dir: &tempfile::TempDir, name: &str) -> Services {
    let copy = dir.path().join(name);
    std::fs::copy(ook_testkit::fixture("pg1661.epub"), &copy).expect("the fixture copies");
    Services {
        publication: Some(Source::Path(copy)),
        ..testing::services()
    }
}

/// A book still loading at 300 ms says so, and not a frame before; saying it asks for no more
/// frames, however long the wait goes on, and the page replaces it when the book opens.
#[test]
fn opening_shows_at_300ms_of_loading_and_the_page_replaces_it() {
    let mut rt = held(testing::services());
    let due = rt.wake_deadline().expect("the timer is armed with a wake");
    assert!((due - 0.3).abs() < 0.01, "the wake is for {due}, not 300 ms");
    for _ in 0..29 {
        rt.frame(0.01);
        assert!(!says_opening(&rt), "Opening… showed at {} s", rt.clock());
    }
    assert_eq!(ink(&mut rt), None, "something is drawn on the blank page at 290 ms");
    for _ in 0..3 {
        rt.frame(0.01);
    }
    assert!(says_opening(&rt), "Opening… isn't up at {} s", rt.clock());
    // Drawn in the folio grey (darkest channel about 113), centred on the page: 44 to 844 pt,
    // below the chrome.
    let (darkest, [x0, y0, x1, y1]) = ink(&mut rt).expect("Opening… draws nothing at 320 ms");
    assert!(
        (100..=125).contains(&darkest),
        "the text is not folio grey: darkest channel {darkest}"
    );
    let (cx, cy) = ((x0 + x1) / 2, (y0 + y1) / 2);
    assert!(
        cx.abs_diff(585) <= 6 && cy.abs_diff(1332) <= 8,
        "the text's box {x0},{y0}-{x1},{y1} is centred on {cx},{cy}, not the page's 585,1332"
    );
    for _ in 0..600 {
        rt.frame(0.01);
        assert!(at_rest(&rt), "frames are asked for while the book waits");
    }
    assert!(says_opening(&rt));

    testing::release_opening(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("page-0").is_some(), "the page is up");
    assert!(!says_opening(&rt), "Opening… is still up over the page");
    for _ in 0..60 {
        rt.frame(0.1);
        assert!(at_rest(&rt));
    }
}

/// A book that opens before 300 ms never flashes it, and the timer's wake is gone with it, so
/// the app sits at rest instead of running a frame at 300 ms for nothing.
#[test]
fn quick_open_never_shows_opening_and_leaves_no_wake() {
    let mut rt = held(testing::services());
    rt.frame(0.1);
    testing::release_opening(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("page-0").is_some());
    assert!(at_rest(&rt), "the timer's wake outlived the loading");
    for _ in 0..60 {
        rt.frame(0.1);
        assert!(!says_opening(&rt));
        assert!(at_rest(&rt));
    }
}

/// A worker that dies while the book waits: the failed screen replaces "Opening…" at once if
/// it was up, and is never held back for it if it wasn't.
#[test]
fn failure_replaces_opening_and_is_never_held_back_by_it() {
    let dir = tempfile::tempdir().unwrap();
    for waited in [0.1, 0.5] {
        let mut rt = held(loose(&dir, testing::fault::LAYOUT_PANICS_AT_OPEN));
        rt.frame(waited);
        assert_eq!(says_opening(&rt), waited > 0.3);
        testing::release_opening(&mut rt);
        settle(&mut rt);
        let tree = rt.accessibility_json().to_string();
        assert!(matches!(rt.state.book().unwrap().status(), Status::Failed(_)));
        assert!(tree.contains("a test fault"), "the reason isn't shown: {tree}");
        assert!(tree.contains("Back to library"), "{tree}");
        assert!(!says_opening(&rt), "Opening… is up beside the failure");
        for _ in 0..60 {
            rt.frame(0.1);
            assert!(!says_opening(&rt));
            assert!(at_rest(&rt));
        }
    }
}

/// A book whose file is gone fails in the worker's own opening: held for 500 ms it says
/// "Opening…", then the message naming the file replaces it, with the way back.
#[test]
fn a_book_that_cannot_be_opened_shows_its_failure_over_opening() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    std::fs::remove_file(library.config().books_dir.join("book-1.epub")).unwrap();
    let mut rt = testing::headless(testing::hold_opening(library.services()), PHONE, 3.0);
    settle(&mut rt);
    let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).unwrap();
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, rune::TouchPhase::Ended, x, y, 0.05);
    rt.frame(0.0);
    rt.frame(0.5);
    assert!(says_opening(&rt));
    testing::release_opening(&mut rt);
    settle(&mut rt);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Failed(_)));
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("book-1.epub"), "{tree}");
    assert!(tree.contains("Back to library"), "{tree}");
    assert!(!says_opening(&rt));
    for _ in 0..60 {
        rt.frame(0.1);
        assert!(!says_opening(&rt));
        assert!(at_rest(&rt));
    }
}

/// The wait starts when the book does, not when the app did: a book opened from the library
/// after a long stay there still gets its 300 ms.
#[test]
fn the_wait_is_counted_from_the_books_own_start() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(testing::hold_opening(library.services()), PHONE, 3.0);
    settle(&mut rt);
    for _ in 0..50 {
        rt.frame(0.1);
    }
    let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).unwrap();
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, rune::TouchPhase::Ended, x, y, 0.05);
    rt.frame(0.0);
    assert!(matches!(rt.state.book().unwrap().status(), Status::Loading));
    assert!(!says_opening(&rt), "Opening… at once, on the library's old time");
    rt.frame(0.2);
    assert!(!says_opening(&rt));
    rt.frame(0.15);
    assert!(says_opening(&rt));
}
