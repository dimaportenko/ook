//! `ook_ui::app` under Rune's headless runtime (#21 Q4): the highest seam in the system.
//! If headless frames can't run on a CI runner, these become local-only (see ci.yml).

use rune::Env;

fn runtime() -> rune::Runtime<ook_ui::State> {
    ook_ui::app(ook_ui::testing::services()).headless_runtime((800.0, 600.0), Env::new(false, 2.0))
}

#[test]
fn the_app_runs_a_headless_frame_showing_the_book() {
    let mut rt = runtime();
    rt.frame(0.0);
    let ([_, _, w, h], _) = rt.presented("book").expect("the book view is on screen");
    assert_eq!((w, h), (800.0, 600.0), "the book fills the window");
}

#[test]
fn a_still_book_is_not_animating() {
    let mut rt = runtime();
    rt.frame(0.0);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.animating, "a still page draws no frames");
}
