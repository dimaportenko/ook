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

/// The fixture copied to `dir` under a fault's name, as a loose book.
fn loose(dir: &tempfile::TempDir, name: &str) -> Services {
    let copy = dir.path().join(name);
    std::fs::copy(ook_testkit::fixture("pg1661.epub"), &copy).expect("the fixture copies");
    Services {
        publication: Some(Source::Path(copy)),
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
                tree.contains("a test fault: laying out chapter 1"),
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
