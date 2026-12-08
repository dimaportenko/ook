//! Page turns slide (#135, #136): `ook_ui::app` under Rune's headless runtime, on its virtual
//! clock. A finger is `touch` on an iPhone-sized runtime at 3×, keys and clicks go to a Mac-sized
//! one at 2×, and time moves in 120 Hz frames, so each frame of a slide is one step here.

use ook_core::Spot;
use ook_ui::Services;
use ook_ui::testing::{self, TestLibrary, settle, settle_workers, sliding};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

const FRAME: f64 = 1.0 / 120.0;
/// A Mac window, at 2×.
const MAC: (f32, f32) = (800.0, 600.0);
/// An iPhone in portrait, at 3×, and its safe-area insets (top, right, bottom, left).
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

/// Spine item `spine` of the fixture on a Mac-sized runtime, settled.
fn mac(services: Services, spine: usize) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(spine),
            ..services
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    rt
}

/// The Red-Headed League (spine 3) on an iPhone-sized runtime, settled.
fn phone() -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::services()
        },
        PHONE,
        3.0,
    );
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

/// A finger down and up at (`x`, `y`), a frame apart. The release is heard on the next frame.
/// (Rune drops the touch's own time before the app sees it, anomalyco/rune#4545.)
fn touch_tap(rt: &mut Rt, x: f32, y: f32) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, x, y, 0.0);
}

/// A mouse click at (`x`, `y`). Heard on the next frame.
fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The key of the page at `spot` with `current` on screen (`page-{i}` in the current chapter,
/// `page-{spine}-{i}` in a neighbour).
fn page_key(current: Spot, spot: Spot) -> String {
    if spot.spine_index == current.spine_index {
        format!("page-{}", spot.page)
    } else {
        format!("page-{}-{}", spot.spine_index, spot.page)
    }
}

/// The drawn left edge of the page keyed `key`.
fn edge(rt: &Rt, key: &str) -> f32 {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0[0]
}

/// The drawn left edge of the page on screen (by the book's spot), and the page's key.
fn current_edge(rt: &Rt) -> (String, f32) {
    let current = rt.state.book().unwrap().spot().unwrap();
    let key = page_key(current, current);
    let x = edge(rt, &key);
    (key, x)
}

/// The window's clock, in seconds.
fn clock(rt: &mut Rt) -> f64 {
    let mut now = 0.0;
    rt.update_if(|_, tx| {
        now = tx.clock();
        false
    });
    now
}

/// #135's "stops animating", stepping 120 Hz frames from the one that hears a turn's release
/// (frame 0) until the strip is still: (b) the first frame Rune isn't animating comes at most two
/// frames after (a) the last frame the page on screen's drawn left edge moved to another device
/// pixel, and within 600 ms of the release. The page has to have slid on the way, and comes to
/// rest at `rest`.
///
/// Rune draws motion on a 1/64 px grid, not on device pixels, so "moved by half a device pixel or
/// more" is taken on the pixel grid: the edge rounded to its device pixel changed. That's where
/// the slide's rest is (within half a device pixel of 0).
///
/// The slide also asks to be woken at its rest, between that last move and the still frame: a
/// host draws only when asked, and Rune's own spring runs far past the last visible pixel
/// (anomalyco/rune#4546), so the wake is what lands it there if nothing else draws.
fn assert_slides_then_stops(rt: &mut Rt, scale: f32, rest: f32) {
    let start = clock(rt);
    let mut wake = None;
    let mut frames = Vec::new();
    for _ in 0..120 {
        rt.frame(FRAME);
        wake = wake.or(rt.wake_deadline());
        let (_, x) = current_edge(rt);
        frames.push(((x * scale).round(), x, rt.animating));
        if !rt.animating && rt.wake_deadline().is_none() {
            break;
        }
    }
    let slid = frames.iter().filter(|(_, x, _)| (x - rest).abs() > 1.0).count();
    assert!(slid >= 10, "it slid for only {slid} frames: {frames:?}");
    let moved = (1..frames.len()).rfind(|&k| frames[k].0 != frames[k - 1].0);
    let still = frames.iter().position(|(_, _, animating)| !animating);
    let (Some(a), Some(b)) = (moved, still) else {
        panic!("no last move or no still frame: {frames:?}");
    };
    assert!(
        b >= a && b - a <= 2,
        "still at frame {b}, {} frames after the last move at {a}: {frames:?}",
        b - a
    );
    assert!(
        b as f64 * FRAME <= 0.6,
        "still {} s after the release",
        b as f64 * FRAME
    );
    // Frame k ran at `start + (k + 1) · FRAME`.
    let at = |k: usize| start + (k + 1) as f64 * FRAME;
    let wake = wake.expect("the slide asked to be woken at its rest");
    assert!(
        wake > at(a) - FRAME && wake <= at(b) + 1e-9,
        "it asked to wake at {wake}, not between the last move ({}) and the still frame ({})",
        at(a),
        at(b)
    );
    assert_eq!(current_edge(rt).1, rest);
    assert_eq!(rt.wake_deadline(), None, "a wake left at rest");
}

/// The model's offset is where Rune draws the page on screen, every frame from the one that
/// hears the turn until it rests, within half a device pixel: a finger catching the slide (#137)
/// starts from the model's offset, so any gap is a jump under the finger. A tap on an iPhone at
/// 3×, and a key, a second key the same way mid-slide (the clamp) and one back (a retarget) on a
/// Mac at 2×.
#[test]
fn model_tracks_the_drawn_strip() {
    fn track(rt: &mut Rt, scale: f32, what: &str) {
        for frame in 0..90 {
            rt.frame(FRAME);
            let (_, drawn) = current_edge(rt);
            let model = testing::strip_offset(rt);
            assert!(
                (drawn - model).abs() <= 0.5 / scale,
                "{what}, frame {frame}: drawn at {drawn}, the model says {model}"
            );
            if !sliding(rt) {
                return;
            }
        }
        panic!("{what}: still sliding after 90 frames");
    }
    let mut rt = phone();
    touch_tap(&mut rt, 380.0, 400.0);
    track(&mut rt, 3.0, "a tap");

    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    track(&mut rt, 2.0, "a key");
    key(&mut rt, Key::Right);
    for _ in 0..4 {
        rt.frame(FRAME);
    }
    key(&mut rt, Key::Right);
    track(&mut rt, 2.0, "a second key mid-slide");
    key(&mut rt, Key::Right);
    for _ in 0..6 {
        rt.frame(FRAME);
    }
    key(&mut rt, Key::Left);
    track(&mut rt, 2.0, "a key back mid-slide");
}

/// An edge tap and a turn key slide the next page in, and the app stops drawing within two
/// frames of its last visible movement: by touch on an iPhone at 3×, by key on a Mac at 2×.
#[test]
fn tap_turn_slides_and_stops_animating() {
    let mut rt = phone();
    touch_tap(&mut rt, 380.0, 400.0);
    assert_slides_then_stops(&mut rt, 3.0, 0.0);
    assert_eq!(rt.state.book().unwrap().current(), 1);

    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    assert_slides_then_stops(&mut rt, 2.0, 0.0);
    key(&mut rt, Key::Left);
    assert_slides_then_stops(&mut rt, 2.0, 0.0);
    assert_eq!(rt.state.book().unwrap().current(), 0);
}

/// The next page's drawn edge in a turn's first frame, at 2×: a page width on, less one 120 Hz
/// frame of the spring from rest (`Spring::new(0.3, 0)`: 10.9 pt of 800). Anything nearer is a
/// jump; anything at the page width, a frame that didn't move.
fn first_frame(width: f32) -> std::ops::Range<f32> {
    width - 11.5..width - 10.0
}

/// A turn is accepted in the frame that hears it (the label says so), and in that frame the page
/// moves by one frame of the spring and no more: the next one comes in from beside it, inside a
/// chapter and across a chapter boundary, where every mounted page's key changes. A turn back
/// mid-slide keeps the strip's speed: no stall, no jump.
#[test]
fn turn_is_continuous_across_accept() {
    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    assert_eq!(rt.state.book().unwrap().current(), 1, "accepted");
    let (old, new) = (edge(&rt, "page-0"), edge(&rt, "page-1"));
    assert!(first_frame(800.0).contains(&new) && new - old == 800.0, "{old}, {new}");
    settle(&mut rt);

    let mut rt = mac(testing::services(), 2);
    let last = rt.state.book().unwrap().pages().len() - 1;
    for _ in 0..last {
        key(&mut rt, Key::Right);
        settle(&mut rt);
    }
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3), "accepted");
    let (old, new) = (edge(&rt, &format!("page-2-{last}")), edge(&rt, "page-0"));
    assert!(first_frame(800.0).contains(&new) && new - old == 800.0, "{old}, {new}");

    // Back mid-slide: the page it goes back to was moving left, and in its accept frame it still
    // is, before it springs back.
    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    for _ in 0..4 {
        rt.frame(FRAME);
    }
    let was = edge(&rt, "page-0");
    key(&mut rt, Key::Left);
    rt.frame(FRAME);
    assert_eq!(rt.state.book().unwrap().current(), 0, "accepted");
    let next = edge(&rt, "page-0");
    assert!(next < was, "it stalled or turned at once: {was} then {next}");
    settle(&mut rt);
    assert_eq!(edge(&rt, "page-0"), 0.0);
}

/// A second quick turn the same way jumps by what was left of the last slide (the one-page
/// clamp), and in the same frame springs on at the speed it had, not from rest.
#[test]
fn clamped_turn_keeps_its_speed() {
    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    for _ in 0..4 {
        rt.frame(FRAME);
    }
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    let (page, x) = current_edge(&rt);
    assert_eq!(page, "page-2");
    let step = 800.0 - x;
    assert!(step > 30.0 && x > 0.0, "{step} pt in its first frame: launched at rest");
    assert_no_blank(&rt, [0.0, 800.0], 0);
}

/// Every mounted page covering the page's viewport at `[left, left + width]` (sampled every 5 pt)
/// is drawn: no frame shows a blank page or the paper between pages.
fn assert_no_blank(rt: &Rt, [left, width]: [f32; 2], frame: usize) {
    let book = rt.state.book().unwrap();
    let current = book.spot().unwrap();
    let pages: Vec<([f32; 4], bool)> = (book.mounted().into_iter())
        .filter_map(|spot| {
            let (rect, _) = rt.presented(&page_key(current, spot))?;
            Some((rect, book.pixels(spot).is_some()))
        })
        .collect();
    let mut x = left;
    while x < left + width {
        assert!(
            pages
                .iter()
                .any(|([px, _, pw, _], drawn)| *drawn && *px <= x && x < px + pw),
            "frame {frame}: nothing drawn at x = {x}: {pages:?}"
        );
        x += 5.0;
    }
}

/// One 120 Hz frame of a slide, then the layout worker's rasters for the pages it mounted (they
/// come from a thread; a turn never waits for them, #12, so the test does).
fn slide_frame(rt: &mut Rt) {
    rt.frame(FRAME);
    settle_workers(rt);
}

/// Three quick edge taps glide three pages on, each retargeting the slide in flight, and no frame
/// on the way shows a blank page: the strip never slides more than a page from the page on
/// screen, and the pages either side are mounted.
#[test]
fn retarget_mid_flight() {
    let mut rt = phone();
    let mut frame = 0;
    for _ in 0..3 {
        touch_tap(&mut rt, 380.0, 400.0);
        for _ in 0..3 {
            slide_frame(&mut rt);
            assert_no_blank(&rt, [0.0, PHONE.0], frame);
            frame += 1;
        }
    }
    while sliding(&rt) {
        assert!(frame < 72, "it glided for {frame} frames");
        slide_frame(&mut rt);
        assert_no_blank(&rt, [0.0, PHONE.0], frame);
        frame += 1;
    }
    assert_eq!(rt.state.book().unwrap().current(), 3);
    assert_eq!(current_edge(&rt).1, 0.0);
}

/// The reading position is saved in the frame the turn is accepted, while the page is still
/// sliding: quitting mid-slide never loses the turn (#12, #108).
#[test]
fn position_commits_on_accept() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    settle(&mut rt);
    let (x, y) = {
        let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).expect("the cover");
        (x + w * 0.5, y + h * 0.5)
    };
    click(&mut rt, (x, y));
    settle(&mut rt);
    let before = library.library().position(id).unwrap();

    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    assert!(sliding(&rt), "the slide is under way");
    let saved = library.library().position(id).unwrap();
    assert_ne!(saved, before, "the turn wasn't saved on accept");
    assert_eq!(saved.as_ref(), rt.state.book().unwrap().position());
}

/// A turn into a chapter that isn't laid out yet leaves the old page still. Once the chapter
/// lands, its page slides in from beside the old one, forward and back.
#[test]
fn awaited_landing_slides() {
    let mut rt = mac(testing::gated_services(), 3);
    let last = rt.state.book().unwrap().pages().len() - 1;
    for _ in 0..last {
        key(&mut rt, Key::Right);
        settle(&mut rt);
    }
    key(&mut rt, Key::Right);
    settle(&mut rt);
    assert!(!sliding(&rt), "nothing slides while the chapter is awaited");
    assert_eq!(
        (current_edge(&rt), rt.state.book().unwrap().current()),
        (("page-".to_owned() + &last.to_string(), 0.0), last)
    );

    testing::open_gate(&mut rt);
    // Frames with no time passing: the landing's frame, where the slide starts.
    settle_workers(&mut rt);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(4), "landed");
    assert!(sliding(&rt), "the landing slides");
    let old = format!("page-3-{last}");
    assert_eq!((edge(&rt, &old), edge(&rt, "page-0")), (0.0, 800.0));
    settle(&mut rt);
    assert_eq!((current_edge(&rt).1, rt.state.book().unwrap().current()), (0.0, 0));

    // Back: the previous chapter's last page comes in from the left.
    let mut rt = mac(testing::gated_services(), 3);
    key(&mut rt, Key::Left);
    settle(&mut rt);
    assert!(!sliding(&rt));
    testing::open_gate(&mut rt);
    settle_workers(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!(book.spine_index(), Some(2), "landed");
    let (current, x) = current_edge(&rt);
    assert_eq!((x, edge(&rt, "page-3-0")), (-800.0, 0.0), "{current}");
    settle(&mut rt);
    assert_eq!(current_edge(&rt).1, 0.0);
}

/// The centre of the element keyed `key` as presented.
fn centre_of(rt: &Rt, key: &str) -> (f32, f32) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen"));
    (x + w * 0.5, y + h * 0.5)
}

/// A ToC jump made mid-slide lands at once: in the frame it's picked, the page it lands on is
/// still, and nothing slides through the chapters between.
#[test]
fn toc_jump_snaps() {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::services()
        },
        (800.0, 1100.0),
        2.0,
    );
    settle(&mut rt);
    click(&mut rt, (400.0, 300.0));
    settle(&mut rt);
    let toc = centre_of(&rt, "chrome-toc");
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    click(&mut rt, toc);
    rt.frame(FRAME);
    let entry = (rt.state.book().unwrap().toc().iter())
        .position(|e| e.label.contains("A CASE OF IDENTITY") || e.label.contains("Case of Identity"))
        .expect("the entry");
    let at = centre_of(&rt, &format!("toc-{entry}"));
    assert!(sliding(&rt), "still sliding when the entry is picked");
    click(&mut rt, at);
    rt.frame(FRAME);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(4), "jumped");
    assert!(!sliding(&rt), "a jump doesn't slide");
    assert_eq!(current_edge(&rt).1, 0.0);
    assert!(!rt.animating);

    // A jump into a chapter that isn't laid out, picked while a turn waits for its own chapter,
    // replaces the turn: when it lands, it lands at once too.
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::gated_services()
        },
        (800.0, 1100.0),
        2.0,
    );
    settle(&mut rt);
    let last = rt.state.book().unwrap().pages().len() - 1;
    for _ in 0..last {
        key(&mut rt, Key::Right);
        settle(&mut rt);
    }
    key(&mut rt, Key::Right);
    settle(&mut rt);
    click(&mut rt, (400.0, 300.0));
    settle(&mut rt);
    let toc = centre_of(&rt, "chrome-toc");
    click(&mut rt, toc);
    settle(&mut rt);
    let entry = (rt.state.book().unwrap().toc().iter())
        .position(|e| e.target.spine_index == 6)
        .expect("an entry in spine item 6");
    let at = centre_of(&rt, &format!("toc-{entry}"));
    click(&mut rt, at);
    settle(&mut rt);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3), "the jump is awaited");
    testing::open_gate(&mut rt);
    settle_workers(&mut rt);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(6), "jumped");
    assert!(!sliding(&rt), "a jump doesn't slide");
    assert_eq!(current_edge(&rt).1, 0.0);
}

/// A resize mid-slide lands the page at once when the chapter is laid out at the new size, on
/// the page holding the reading position.
#[test]
fn resize_mid_slide_lands_at_once() {
    let mut rt = mac(testing::services(), 3);
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    rt.frame(FRAME);
    let position = rt.state.book().unwrap().position().cloned();
    rt.set_viewport((700.0, 600.0), 2.0);
    rt.frame(FRAME);
    rt.frame(FRAME);
    // Past the resize's 150 ms debounce: the chapter is laid out again.
    rt.frame(0.16);
    assert!(sliding(&rt), "still sliding at the old size");
    settle_workers(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!(book.pages()[book.current()].width, 700.0, "laid out at the new size");
    assert!(!sliding(&rt), "the re-layout landed the slide");
    let (key, x) = current_edge(&rt);
    assert_eq!((x, rt.presented(&key).unwrap().0[2]), (0.0, 700.0));
    assert_eq!(book.position().cloned(), position);
}

/// Close mid-slide goes back to the library, and nothing of the slide is left asking for frames.
#[test]
fn close_mid_slide_leaves_library_still() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    settle(&mut rt);
    click(&mut rt, (400.0, 300.0));
    settle(&mut rt);
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert!(sliding(&rt));
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    settle_workers(&mut rt);
    assert!(rt.state.book().is_none(), "the library shows");
    for frame in 0..120 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "the library asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// With Reduce Motion on, every turn lands in the frame it's drawn in, with no slide frames and
/// no wake after it: a key on a Mac, a second key 0.2 s later (inside the half second a slide
/// would take), and an edge tap on an iPhone, each in its own frame.
#[test]
fn reduced_motion_lands_taps_and_keys_at_once() {
    fn assert_still(rt: &mut Rt, page: &str, frames: usize) {
        for frame in 0..frames {
            rt.frame(FRAME);
            assert_eq!(current_edge(rt), (page.to_owned(), 0.0), "frame {frame}");
            assert!(!rt.animating && rt.wake_deadline().is_none(), "frame {frame}");
        }
    }
    let mut rt = mac(testing::services(), 3);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    assert_eq!(
        current_edge(&rt),
        ("page-1".to_owned(), 0.0),
        "landed in the accept frame"
    );
    assert_eq!(rt.wake_deadline(), None, "a wake after a turn that didn't slide");
    assert_still(&mut rt, "page-1", 24);
    key(&mut rt, Key::Right);
    rt.frame(FRAME);
    assert_eq!(
        current_edge(&rt),
        ("page-2".to_owned(), 0.0),
        "the second landed in its frame"
    );
    assert_eq!(rt.wake_deadline(), None);
    assert_eq!(edge(&rt, "page-1"), -800.0);
    assert_still(&mut rt, "page-2", 60);

    let mut rt = phone();
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    touch_tap(&mut rt, 380.0, 400.0);
    rt.frame(FRAME);
    assert_eq!(
        current_edge(&rt),
        ("page-1".to_owned(), 0.0),
        "landed in the release frame"
    );
    assert_eq!(rt.wake_deadline(), None);
    assert_still(&mut rt, "page-1", 60);
}
