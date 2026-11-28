//! PROTOTYPE: headless checks of the fit criteria from ook #6 against the real Runtime.
use std::time::Instant;

use book_view::{State, spec};
use ook_layout_spike::{PageStyle, parse_chapter};
use rune::{App, Env, Key, KeyEvent, Mods, Runtime};

fn runtime() -> Runtime<State> {
    let mut rt = App::new(spec(book_view::desktop_state)).headless_runtime((600.0, 860.0), Env::new(false, 2.0));
    rt.frame(0.0);
    rt
}

/// Centre of the char at byte `at` of page `p`'s text, in window points.
fn point(rt: &Runtime<State>, p: usize, at: usize) -> (f32, f32) {
    let page = &rt.state.book.pages[p];
    let ci = page.text[..at].chars().count();
    let r = page.rects[ci];
    (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
}

#[test]
fn selection_across_paragraphs_reads_back_as_source_text() {
    let mut rt = runtime();
    let page = rt.state.book.pages[0].clone();
    let a = page.text.find("Holmes pulled").unwrap();
    let b = page.text.find("Very much").unwrap() + "Very much".len() - 1; // last char 'h'
    let (x0, y0) = point(&rt, 0, a);
    let (x1, y1) = point(&rt, 0, b);
    // Start a hair left of the first char's centre, end a hair right of the last's.
    let (x0, x1) = (x0 - 3.0, x1 + 3.0);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(0.05);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x1, y1);
    rt.frame(1.0 / 60.0);

    let blocks = parse_chapter(book_view::XHTML).unwrap();
    let p1 = &blocks[1].text;
    let expected = format!(
        "{}\n{}\n{}\n{}",
        &p1[p1.find("Holmes pulled").unwrap()..],
        blocks[2].text,
        blocks[3].text,
        &blocks[4].text[..blocks[4].text.find("Very much").unwrap() + "Very much".len()],
    );
    let got = rt.state.selected.clone().expect("a selection");
    eprintln!("selected (ours): {got:?}\nrune copy string: {:?}\nanchor: {:?}", rt.selected_text(), rt.state.anchor);
    assert_eq!(got, expected);
    assert_eq!(rt.state.anchor, Some((1, p1.find("Holmes pulled").unwrap())));
}

#[test]
fn page_turn_settles_and_then_draws_nothing() {
    let mut rt = runtime();
    for _ in 0..5 { rt.frame(1.0 / 60.0); }
    assert!(!rt.animating, "a fresh page is still");
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    let mut frames = 0;
    let mut worst = 0.0f64;
    let mut within_1px = None;
    loop {
        let t = Instant::now();
        rt.frame(1.0 / 120.0);
        worst = worst.max(t.elapsed().as_secs_f64() * 1e3);
        frames += 1;
        let x = rt.presented("page-1").unwrap().0[0];
        if within_1px.is_none() && x.abs() < 0.5 { within_1px = Some(frames); }
        if !rt.animating || frames > 240 { break; }
    }
    let x = rt.presented("page-1").unwrap().0[0];
    eprintln!("turn: within 1 device px after {:?} ms, animating cleared after {:.0} ms; worst runtime frame {worst:.2} ms",
        within_1px.map(|f| (f as f64 / 0.12).round()), frames as f64 / 0.12);
    assert_eq!(rt.state.page, 1);
    assert!(frames < 240, "the turn settles");
    assert!(x.abs() < 0.5, "page 2 lands at x=0");
    for _ in 0..120 {
        rt.frame(1.0 / 120.0);
        assert!(!rt.animating, "a still page keeps animating == false");
    }
}

#[test]
fn reduced_motion_snaps_the_turn() {
    let mut rt = runtime();
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    let x = rt.presented("page-1").unwrap().0[0];
    eprintln!("reduced motion: page-1 x after one frame = {x}, animating={}", rt.animating);
    assert!(x.abs() < 0.5);
}

#[test]
fn layout_of_the_story_is_under_200ms() {
    let s = State::new(PageStyle::default());
    eprintln!("fonts {:.1} ms, layout+paginate {:.1} ms, pages {}", s.book.t_fonts_ms, s.book.t_layout_ms, s.book.pages.len());
    assert!(s.book.t_layout_ms < 200.0);
}

#[test]
fn poll_driven_turn_animates_too() {
    let mut rt = runtime();
    for _ in 0..5 { rt.frame(1.0 / 60.0); }
    rt.state.queued_turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut xs = vec![];
    for _ in 0..10 { rt.frame(1.0 / 120.0); xs.push(rt.presented("page-1").unwrap().0[0]); }
    eprintln!("poll turn x over 10 frames: {xs:?}");
}
