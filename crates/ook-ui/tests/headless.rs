//! `ook_ui::app` under Rune's headless runtime (#21 Q4): the highest seam in the system.
//! If headless frames can't run on a CI runner, these become local-only (see ci.yml).

use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn runtime(services: Services) -> Runtime<ook_ui::State> {
    let mut rt = ook_ui::app(services).headless_runtime((800.0, 600.0), Env::new(false, 2.0));
    settle(&mut rt);
    rt
}

fn first_page_text(rt: &Runtime<ook_ui::State>) -> &str {
    &rt.state.book().expect("a book").pages()[0].text
}

#[test]
fn opens_the_first_document_with_text_on_its_first_page() {
    let rt = runtime(testing::services());
    let book = rt.state.book().expect("a book");

    // Spine item 0 is the cover wrapper: an image, no text.
    assert_eq!(book.spine_index(), Some(1));
    assert!(
        first_page_text(&rt).contains("The Adventures of Sherlock Holmes"),
        "{}",
        first_page_text(&rt)
    );

    // The page fills the view and its raster is at the window's scale.
    let ([_, _, w, h], _) = rt.presented("page-0").expect("the first page is on screen");
    assert_eq!((w, h), (800.0, 600.0));
    assert_eq!(book.pixels(0).expect("page 1 is drawn").size(), (1600, 1200));
}

#[test]
fn spine_opens_that_document() {
    let rt = runtime(Services {
        spine: Some(3),
        ..testing::services()
    });
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3));
    assert!(first_page_text(&rt).contains("THE RED-HEADED LEAGUE"));
}

fn press(rt: &mut Runtime<ook_ui::State>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt);
}

/// The "N of M" label as drawn.
fn label(rt: &Runtime<ook_ui::State>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("page-label"))
        .and_then(|e| e.text)
        .expect("the page label is on screen")
}

/// The page drawn over the view, by its index in the chapter.
fn shown(rt: &Runtime<ook_ui::State>) -> usize {
    let count = rt.state.book().expect("a book").pages().len();
    let on_screen: Vec<usize> = (0..count)
        .filter(|i| rt.presented(&format!("page-{i}")).is_some_and(|([x, ..], _)| x == 0.0))
        .collect();
    assert_eq!(on_screen.len(), 1, "one page covers the view: {on_screen:?}");
    on_screen[0]
}

/// The Red-Headed League: a chapter long enough to turn through.
fn league() -> (Runtime<ook_ui::State>, usize) {
    let rt = runtime(Services {
        spine: Some(3),
        ..testing::services()
    });
    let count = rt.state.book().expect("a book").pages().len();
    assert!(count > 5, "the chapter has {count} pages");
    (rt, count)
}

#[test]
fn key_turns_forward_and_back() {
    let (mut rt, count) = league();
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));

    for key in [Key::Right, Key::PageDown] {
        press(&mut rt, key, false);
    }
    press(&mut rt, Key::Text(" ".into()), false);
    assert_eq!((shown(&rt), label(&rt)), (3, format!("4 of {count}")));

    press(&mut rt, Key::Left, false);
    press(&mut rt, Key::PageUp, false);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    press(&mut rt, Key::Text(" ".into()), true);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));
}

fn click(rt: &mut Runtime<ook_ui::State>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn edge_click_turns() {
    let (mut rt, count) = league();
    // The view is 800 pt wide: the outer 160 pt either side turn.
    click(&mut rt, 790.0, 300.0);
    click(&mut rt, 650.0, 50.0);
    assert_eq!((shown(&rt), label(&rt)), (2, format!("3 of {count}")));
    click(&mut rt, 10.0, 590.0);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

#[test]
fn centre_click_does_not_turn() {
    let (mut rt, count) = league();
    click(&mut rt, 795.0, 300.0);
    for x in [170.0, 400.0, 630.0] {
        click(&mut rt, x, 300.0);
    }
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

#[test]
fn no_turn_past_chapter_ends() {
    let (mut rt, count) = league();
    press(&mut rt, Key::Left, false);
    click(&mut rt, 10.0, 300.0);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));

    // Past the last page, in one burst of keys.
    for _ in 0..count + 3 {
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }
    settle(&mut rt);
    assert_eq!((shown(&rt), label(&rt)), (count - 1, format!("{count} of {count}")));
    click(&mut rt, 790.0, 300.0);
    assert_eq!((shown(&rt), label(&rt)), (count - 1, format!("{count} of {count}")));
}

/// Runs `seconds` of virtual time at 60 Hz, asserting the app asks for no frame on any of them:
/// nothing is moving and no wake is scheduled.
fn assert_still_for(rt: &mut Runtime<ook_ui::State>, seconds: f64) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "a still page asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

#[test]
fn not_animating_on_still_page() {
    let (mut rt, _) = league();
    assert_still_for(&mut rt, 10.0);
}

#[test]
fn not_animating_after_turn() {
    let (mut rt, _) = league();
    press(&mut rt, Key::Right, false);
    assert!(!rt.animating, "a key turn snaps");
    click(&mut rt, 790.0, 300.0);
    assert!(!rt.animating, "an edge click turn snaps");
    assert_still_for(&mut rt, 1.0);
}
