//! A layout worker that dies (#129): the book is shown as failed, with the way back, never a
//! blank page the view waits on forever. The faults are files named for them
//! (`testing::fault`), which only test builds look at.

use ook_ui::testing::{self, TestLibrary, settle};
use ook_ui::{Services, Source, Status};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

fn centre_of(rt: &Rt, key: &str) -> (f32, f32) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen"));
    (x + w * 0.5, y + h * 0.5)
}

fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn failed_message(rt: &Rt) -> String {
    let status = rt.state.book().expect("a book").status();
    assert!(matches!(status, Status::Failed(_)), "{status:?}");
    let tree = rt.accessibility_json().to_string();
    assert!(
        tree.contains("couldn't be laid out"),
        "the message isn't on screen: {tree}"
    );
    assert!(tree.contains("Back to library"), "{tree}");
    tree
}

/// The fixture copied to `dir` under a fault's name, as a loose book opened at its first chapter
/// with text (spine 1; with none it opens on its one-page cover, #182).
fn loose(dir: &tempfile::TempDir, name: &str) -> Services {
    let copy = dir.path().join(name);
    std::fs::copy(ook_testkit::fixture("pg1661.epub"), &copy).expect("the fixture copies");
    Services {
        publication: Some(Source::Path(copy)),
        spine: Some(1),
        ..testing::gated_services()
    }
}

/// The worker dies laying out the first chapter, which is all the reader is waiting for: the
/// book fails at once (it was a blank page forever), and Back to library works by finger and by
/// mouse and opens the book again to the same.
#[test]
fn layout_worker_dying_on_the_first_chapter_shows_the_book_as_failed_with_the_way_back() {
    let library = TestLibrary::naming_every_copy(testing::fault::LAYOUT_PANICS_AT_OPEN);
    let id = library.seed_fixture("holmes");
    for (size, scale, press) in [
        ((390.0, 844.0), 3.0, tap as fn(&mut Rt, (f32, f32))),
        ((1100.0, 800.0), 2.0, click),
    ] {
        let mut rt = testing::headless(library.services(), size, scale);
        settle(&mut rt);
        let cover = centre_of(&rt, &format!("cover-{id}"));
        for _ in 0..2 {
            press(&mut rt, cover);
            let tree = failed_message(&rt);
            assert!(
                // A library book with no stored position opens on its cover (#182).
                tree.contains("a test fault: laying out chapter 0"),
                "the reason isn't shown: {tree}"
            );
            let back = centre_of(&rt, "back-to-library");
            press(&mut rt, back);
            assert!(rt.state.book().is_none(), "Back to library left the book open");
        }
    }
}

/// The worker dies after the first chapter is on screen, laying out a neighbour (a turn would
/// have gone there): the page gives way to the message and the way back, and turns, taps and
/// keys meanwhile do nothing.
#[test]
fn layout_worker_dying_after_a_page_is_up_replaces_it_with_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(
        loose(&dir, testing::fault::LAYOUT_PANICS_ON_A_NEIGHBOUR),
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
    assert!(rt.presented("page-0").is_some(), "the first page is on screen");

    // Off the chapter's start, so a jump back to it would land.
    key(&mut rt, Key::Right);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    failed_message(&rt);
    assert!(
        rt.presented("page-0").is_none(),
        "the page is still up under the message"
    );

    key(&mut rt, Key::Right);
    click(&mut rt, (400.0, 300.0));
    click(&mut rt, (790.0, 300.0));
    failed_message(&rt);
    // A ToC jump (or a link, slice 7) lands on a chapter that is held, which would call the
    // book Ready over a view that has no page.
    testing::jump_to(&mut rt, 1);
    settle(&mut rt);
    // Still the worker's own message: unguarded, the jump flips the status to Ready and the
    // closed channel fails it again with the generic one.
    let tree = failed_message(&rt);
    assert!(tree.contains("a test fault: laying out chapter 2"), "{tree}");
}

/// The dying worker wakes the app after it sends the failure: without the wake the real app,
/// which polls only when woken, would go on showing the loading screen. Headless frames poll
/// every frame, so only a waker of the test's own sees it.
#[test]
fn layout_worker_dying_wakes_the_app_after_sending_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let Some(Source::Path(copy)) = loose(&dir, testing::fault::LAYOUT_PANICS_AT_OPEN).publication else {
        unreachable!()
    };
    let (woken, wakes) = std::sync::mpsc::channel();
    let wake: rune::Waker = std::sync::Arc::new(move || {
        let _ = woken.send(());
    });
    let opening = ook_ui::Opening {
        source: Source::Path(copy),
        spine: None,
        position: None,
    };
    let mut book = ook_ui::Book::open(opening, None, wake);
    // The opening wakes first, and nothing is laid out until the view asks, so the one wake
    // after that can only be the death's.
    let wait = std::time::Duration::from_secs(20);
    wakes.recv_timeout(wait).expect("the book opened");
    book.poll();
    let size = ook_layout::Viewport {
        width: 800.0,
        height: 600.0,
    };
    book.resize(size, 2.0, 0.0);
    if let Err(e) = wakes.recv_timeout(wait) {
        panic!("the dying worker never woke the app ({e}): {:?}", book.status());
    }
    book.poll();
    assert!(matches!(book.status(), Status::Failed(_)), "{:?}", book.status());
}

/// A failure the worker reported keeps its own message when the closed channel is found after
/// it, even with a landing still awaited (a jump to a chapter the dead worker never laid out).
#[test]
fn closed_channel_after_a_reported_failure_keeps_the_reported_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(
        loose(&dir, testing::fault::LAYOUT_PANICS_ON_A_NEIGHBOUR),
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    testing::jump_to(&mut rt, 2);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let tree = failed_message(&rt);
    assert!(tree.contains("a test fault: laying out chapter 2"), "{tree}");
}

/// A worker that ends without a word (no panic to catch, so no failure sent) while the book is
/// still loading: the closed channel fails the book instead of leaving the loading screen up.
#[test]
fn layout_worker_ending_silently_while_loading_shows_the_book_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(loose(&dir, testing::fault::LAYOUT_EXITS_AT_OPEN), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let tree = failed_message(&rt);
    assert!(tree.contains("the layout worker stopped"), "{tree}");
}

/// A ready book that loses its worker with nothing owed stays on the page it shows, readable:
/// nothing is blank. Turning asks the worker for a page, which fails it with the way back.
#[test]
fn ready_book_losing_its_worker_stays_readable_until_a_turn_asks_it_for_something() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(
        loose(&dir, testing::fault::LAYOUT_EXITS_ON_A_MEMORY_WARNING),
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    // The worker ends on the memory warning, with the book settled and nothing owed.
    rt.update(|s, tx| {
        ook_ui::on_memory_warning(s, tx);
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    let book = rt.state.book().unwrap();
    assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
    assert!(rt.presented("page-0").is_some(), "the page on screen went");

    key(&mut rt, Key::Right);
    failed_message(&rt);
}

/// The worker that ends silently wakes the app, with its channel already closed: the real app
/// polls only when woken. Headless frames poll every frame, so only a waker of the test's own
/// sees it.
#[test]
fn layout_worker_ending_silently_wakes_the_app_to_a_closed_channel() {
    let dir = tempfile::tempdir().unwrap();
    let Some(Source::Path(copy)) = loose(&dir, testing::fault::LAYOUT_EXITS_AT_OPEN).publication else {
        unreachable!()
    };
    let (woken, wakes) = std::sync::mpsc::channel();
    let wake: rune::Waker = std::sync::Arc::new(move || {
        let _ = woken.send(());
    });
    let opening = ook_ui::Opening {
        source: Source::Path(copy),
        spine: None,
        position: None,
    };
    let mut book = ook_ui::Book::open(opening, None, wake);
    let wait = std::time::Duration::from_secs(20);
    wakes.recv_timeout(wait).expect("the book opened");
    book.poll();
    book.resize(
        ook_layout::Viewport {
            width: 800.0,
            height: 600.0,
        },
        2.0,
        0.0,
    );
    if let Err(e) = wakes.recv_timeout(wait) {
        panic!("the worker that ended never woke the app ({e}): {:?}", book.status());
    }
    book.poll();
    assert!(matches!(book.status(), Status::Failed(_)), "{:?}", book.status());
}
