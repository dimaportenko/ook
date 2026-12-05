//! `ook_ui::app` under Rune's headless runtime (#21 Q4): the highest seam in the system.
//! If headless frames can't run on a CI runner, these become local-only (see ci.yml).

use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::{Env, Runtime};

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
    assert_eq!(book.pixels().size(), (1600, 1200));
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

#[test]
fn a_still_book_is_not_animating() {
    let mut rt = runtime(testing::services());
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.animating, "a still page draws no frames");
}
