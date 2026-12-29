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
    phone_at(3)
}

/// Spine item `spine` of the fixture on an iPhone-sized runtime, settled.
fn phone_at(spine: usize) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(spine),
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

/// A finger down and up at (`x`, `y`), a frame apart, then 120 Hz frames until an edge tap's
/// turn has waited out the double-press window (#217): the last frame run is the one that
/// accepts the turn, as the release's frame did before the wait. A tap's times aren't read.
fn touch_tap(rt: &mut Rt, x: f32, y: f32) {
    quick_tap(rt, x, y);
    rt.frame(FRAME);
    for _ in 0..120 {
        if !testing::tap_waiting(rt) {
            return;
        }
        rt.frame(FRAME);
    }
    panic!("the tap's turn waited a virtual second");
}

/// A finger down and up at (`x`, `y`), a frame apart. The release is heard on the next frame.
fn quick_tap(rt: &mut Rt, x: f32, y: f32) {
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
/// Rune settles the strip's binding there (`rest_within`), and a host draws only while Rune
/// animates, so the model has landed by the still frame: it asks for no wake of its own, and
/// waits for no frame Rune doesn't draw (`Slide::rest_at`).
///
/// `rest_within` is inert while the model lands the strip every slide: without it, the model's
/// landing (`Strip::land`'s snap) stops the binding with the same pixels in every frame (#176's
/// PR). It states Rune's own rest, and no headless or by-hand check can see it.
fn assert_slides_then_stops(rt: &mut Rt, scale: f32, rest: f32) {
    let mut frames = Vec::new();
    for _ in 0..120 {
        rt.frame(FRAME);
        let (_, x) = current_edge(rt);
        frames.push(((x * scale).round(), x, rt.animating));
        if !rt.animating {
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
    assert_eq!(current_edge(rt).1, rest);
    assert!(!sliding(rt), "Rune is still and the model still slides");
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

/// Quick edge taps glide pages on, each retargeting the slide in flight, and no frame on the way
/// shows a blank page: the strip never slides more than a page from the page on screen, and the
/// pages either side are mounted. Since #217 each tap's turn waits for the double-press window
/// until the next tap fires it, so the taps land more than a double tap's slop apart (40 pt), or
/// they'd be a double tap: four taps, of which the first three turn mid-flight, each as the next
/// lands, and the fourth after its wait.
#[test]
fn retarget_mid_flight() {
    let mut rt = phone();
    let mut frame = 0;
    for y in [250.0, 350.0, 450.0, 550.0] {
        quick_tap(&mut rt, 380.0, y);
        for _ in 0..3 {
            slide_frame(&mut rt);
            assert_no_blank(&rt, [0.0, PHONE.0], frame);
            frame += 1;
        }
    }
    assert_eq!(rt.state.book().unwrap().current(), 3, "the fourth tap waits");
    while sliding(&rt) || testing::tap_waiting(&rt) {
        assert!(frame < 144, "it glided for {frame} frames");
        slide_frame(&mut rt);
        assert_no_blank(&rt, [0.0, PHONE.0], frame);
        frame += 1;
    }
    assert_eq!(rt.state.book().unwrap().current(), 4);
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
    // Rune still draws the ToC button's press, a frame old (13 frames since Rune `f178aae`, none
    // at `dc94252`): the chrome, not the strip. The page stays drawn at rest until Rune is still.
    for frames in 0.. {
        assert_eq!(current_edge(&rt).1, 0.0, "{frames} frames after the jump");
        if !rt.animating {
            break;
        }
        assert!(frames < 20, "still animating {frames} frames after the jump");
        rt.frame(FRAME);
    }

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

// ── The finger swipe (#137): a finger on an iPhone at 3×, one 120 Hz frame per move ─────────

/// Where a finger goes down on the phone's page, on its text.
const Y: f32 = 500.0;

/// A finger goes down at (`x`, `y`), heard in its own frame. Each touch is timed when it's sent,
/// on the window's clock, as a phone's are when each comes in its own frame.
fn finger_down(rt: &mut Rt, x: f32, y: f32) {
    let now = clock(rt);
    rt.touch(1, TouchPhase::Started, x, y, now);
    rt.frame(FRAME);
}

/// The finger moves to (`x`, `y`), heard in its own frame.
fn finger_to(rt: &mut Rt, x: f32, y: f32) {
    let now = clock(rt);
    rt.touch(1, TouchPhase::Moved, x, y, now);
    rt.frame(FRAME);
}

/// The finger lifts at (`x`, `y`). Heard on the next frame.
fn finger_up(rt: &mut Rt, x: f32, y: f32) {
    let now = clock(rt);
    rt.touch(1, TouchPhase::Ended, x, y, now);
}

/// Frames with the finger held still: 50 ms of them is past the velocity tracker's 40 ms stop,
/// so a release after them is let go at rest.
fn hold(rt: &mut Rt) {
    for _ in 0..6 {
        rt.frame(FRAME);
    }
}

/// A finger down at `x`, moved `step` points along x a frame for `steps` frames, not yet lifted.
/// Returns where it is.
fn drag_by(rt: &mut Rt, x: f32, step: f32, steps: usize) -> f32 {
    finger_down(rt, x, Y);
    let mut at = x;
    for _ in 0..steps {
        at += step;
        finger_to(rt, at, Y);
    }
    at
}

fn current(rt: &Rt) -> usize {
    rt.state.book().unwrap().current()
}

/// A finger drags the page with it, 1:1 from where it left the slop. Let go after 40 pt at rest,
/// it turns: the next page slides in from where the finger left it, and the app stops drawing
/// within two frames of its last visible movement.
#[test]
fn drag_turn_settles_and_stops_animating() {
    let mut rt = phone();
    finger_down(&mut rt, 300.0, Y);
    for k in 1..=10 {
        finger_to(&mut rt, 300.0 - 15.0 * k as f32, Y);
        // It left the slop at the first move: from there the page is the finger's.
        assert_eq!(
            current_edge(&rt),
            ("page-0".to_owned(), -15.0 * (k - 1) as f32),
            "move {k}"
        );
    }
    hold(&mut rt);
    finger_up(&mut rt, 150.0, Y);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 1, "turned on the release");
    let (_, x) = current_edge(&rt);
    assert!(
        x > 255.0 - 15.0 && x < 255.0,
        "the next page springs from where it was (-135 + 390): {x}"
    );
    assert_slides_then_stops(&mut rt, 3.0, 0.0);
    assert_eq!(current(&rt), 1);
}

/// A short flick (28 pt, let go moving) turns; the same 28 pt let go at rest springs back.
#[test]
fn flick_turns_and_a_slow_short_drag_does_not() {
    let mut rt = phone();
    let at = drag_by(&mut rt, 300.0, -7.0, 4);
    finger_up(&mut rt, at, Y);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 1, "the flick turned");
    settle(&mut rt);

    // The drag and its spring back move only the strip's live offset: the view never runs.
    let mut rt = phone();
    finger_down(&mut rt, 300.0, Y);
    let commits = rt.stats.commits;
    let mut at = 300.0;
    for _ in 0..4 {
        at -= 7.0;
        finger_to(&mut rt, at, Y);
    }
    hold(&mut rt);
    finger_up(&mut rt, at, Y);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 0, "the slow drag turned");
    settle(&mut rt);
    assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0));
    assert_eq!(rt.stats.commits, commits, "the drag or its spring back ran the view");
}

/// A swipe's release velocity comes from the touches' own times (Rune's `Drag::time`), not from
/// the frame that hears them: a phone hands over the touches that piled up since the last frame
/// together. The same 28 pt, heard in one frame, turns when its touches were 8 ms apart (a flick)
/// and springs back when they were 100 ms apart (a slow drag). The times are on a touch clock far
/// from the window's, as `UITouch`'s uptime is.
#[test]
fn release_velocity_is_the_touches_own() {
    const TOUCH_CLOCK: f64 = 1000.0;
    for (gap, turned) in [(0.008, 1), (0.1, 0)] {
        let mut rt = phone();
        rt.touch(1, TouchPhase::Started, 300.0, Y, TOUCH_CLOCK);
        rt.frame(FRAME);
        let (mut at, mut t) = (300.0, TOUCH_CLOCK);
        for _ in 0..4 {
            (at, t) = (at - 7.0, t + gap);
            rt.touch(1, TouchPhase::Moved, at, Y, t);
        }
        rt.touch(1, TouchPhase::Ended, at, Y, t);
        rt.frame(FRAME);
        assert_eq!(current(&rt), turned, "touches {gap} s apart");
    }
}

/// The finger's speed carries into the slide: let go moving, the next page comes in faster than
/// let go at rest from the same place, and Rune draws it where the model says every frame.
#[test]
fn release_velocity_carries_into_the_slide() {
    fn first_step(flick: bool) -> f32 {
        let mut rt = phone();
        let at = drag_by(&mut rt, 300.0, -15.0, 4);
        if !flick {
            hold(&mut rt);
        }
        finger_up(&mut rt, at, Y);
        rt.frame(FRAME);
        assert_eq!(current(&rt), 1);
        let (_, from) = current_edge(&rt);
        let mut step = None;
        while sliding(&rt) {
            rt.frame(FRAME);
            let (_, drawn) = current_edge(&rt);
            let model = testing::strip_offset(&mut rt);
            assert!(
                (drawn - model).abs() <= 0.5 / 3.0,
                "drawn at {drawn}, the model says {model}"
            );
            step = step.or(Some(from - drawn));
        }
        step.expect("it slid")
    }
    let (flicked, held) = (first_step(true), first_step(false));
    assert!(
        flicked > held + 5.0,
        "a flick's first frame moved {flicked} pt, a held release's {held}"
    );
}

/// At the book's first page a swipe back, and at its last a swipe forward, stretches the page less
/// than the finger moved, turns nothing, and springs back. A swipe the other way turns there.
#[test]
fn swipe_at_book_ends_rubber_bands() {
    let mut rt = phone_at(0);
    assert_eq!((rt.state.book().unwrap().spine_index(), current(&rt)), (Some(0), 0));
    let at = drag_by(&mut rt, 100.0, 20.0, 8);
    let (_, x) = current_edge(&rt);
    assert!(
        x > 10.0 && x < 140.0 - 40.0,
        "the first page stretched to {x} for 140 pt"
    );
    // Let go moving: it springs back at the finger's speed, drawn where the model says.
    finger_up(&mut rt, at, Y);
    rt.frame(FRAME);
    while sliding(&rt) {
        rt.frame(FRAME);
        let (_, drawn) = current_edge(&rt);
        let model = testing::strip_offset(&mut rt);
        assert!(
            (drawn - model).abs() <= 0.5 / 3.0,
            "drawn at {drawn}, the model says {model}"
        );
    }
    assert_eq!((current(&rt), current_edge(&rt).1), (0, 0.0));

    let spines = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub"))
        .expect("the fixture opens")
        .spine()
        .len();
    let mut rt = phone_at(spines - 1);
    let last = rt.state.book().unwrap().pages().len() - 1;
    for _ in 0..last {
        key(&mut rt, Key::Right);
    }
    settle(&mut rt);
    assert_eq!(current(&rt), last);
    let at = drag_by(&mut rt, 300.0, -20.0, 8);
    let (_, x) = current_edge(&rt);
    assert!(x < -10.0 && x > -100.0, "the last page stretched to {x} for 140 pt");
    finger_up(&mut rt, at, Y);
    settle(&mut rt);
    assert_eq!((current(&rt), current_edge(&rt).1), (last, 0.0));
    let at = drag_by(&mut rt, 100.0, 20.0, 8);
    finger_up(&mut rt, at, Y);
    settle(&mut rt);
    assert_eq!(current(&rt), last - 1, "a swipe back from the last page");
}

/// A swipe the system takes (a notification pulled down, a call) springs back and turns nothing,
/// however far it went.
#[test]
fn cancelled_swipe_springs_back() {
    let mut rt = phone();
    let at = drag_by(&mut rt, 300.0, -20.0, 8);
    let now = clock(&mut rt);
    rt.touch(1, TouchPhase::Cancelled, at, Y, now);
    assert_slides_then_stops(&mut rt, 3.0, 0.0);
    assert_eq!(current(&rt), 0);
}

/// A swipe that starts in an edge zone turns once, as a swipe; one that comes back to where it
/// started in the zone is a swipe pulled back, not a tap there.
#[test]
fn swipe_from_edge_zone_turns_once() {
    let mut rt = phone();
    let at = drag_by(&mut rt, 380.0, -20.0, 5);
    finger_up(&mut rt, at, Y);
    settle(&mut rt);
    assert_eq!(current(&rt), 1);

    let mut rt = phone();
    let at = drag_by(&mut rt, 380.0, -20.0, 2);
    for x in [350.0, 360.0, 370.0, 378.0] {
        finger_to(&mut rt, x, Y);
    }
    finger_up(&mut rt, 378.0, Y);
    settle(&mut rt);
    assert!(at < 350.0);
    assert_eq!(current(&rt), 0, "the swipe back was a tap in the edge zone");
}

/// A swipe from a chapter's last page lands on the next chapter's first, as a turn does.
#[test]
fn swipe_across_chapter_lands_on_first_page() {
    let mut rt = phone();
    let last = rt.state.book().unwrap().pages().len() - 1;
    for _ in 0..last {
        key(&mut rt, Key::Right);
    }
    settle(&mut rt);
    assert_eq!(current(&rt), last);
    let at = drag_by(&mut rt, 300.0, -20.0, 5);
    finger_up(&mut rt, at, Y);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), book.current()), (Some(4), 0));
    assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0));
}

/// A word under the finger on the phone's page, in window points.
fn word_at(rt: &Rt, word: &str) -> (f32, f32) {
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let at = page.text.find(word).unwrap_or_else(|| panic!("{word:?} on the page")) + 1;
    let [x, y, w, h] = page.rects[page.text[..at].chars().count()];
    let ([left, top, _, _], _) = rt.presented("page-0").expect("page-0");
    (left + x + w * 0.5, top + y + h * 0.5)
}

/// A finger held still on a word for Rune's long press selects it, as the phone does.
fn long_press(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..72 {
        rt.frame(FRAME);
    }
}

/// A long press selects, and dragging after it never moves or turns the page: Rune's long press
/// takes the rest of the sequence, and the strip's drag never hears it (#137's finding).
#[test]
fn long_press_then_drag_selects_not_turns() {
    let mut rt = phone();
    let (x, y) = word_at(&rt, "pulled");
    long_press(&mut rt, (x, y));
    let selected = rt.selected_text();
    assert!(selected.is_some(), "the long press selected nothing");
    for k in 1..=10 {
        finger_to(&mut rt, x - 15.0 * k as f32, y);
        assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0), "move {k}");
    }
    finger_up(&mut rt, x - 150.0, y);
    settle(&mut rt);
    assert_eq!((current(&rt), current_edge(&rt).1), (0, 0.0));
    assert!(rt.selected_text().is_some(), "the selection went");
}

/// With text selected by long press, as the phone selects, a swipe never moves or turns the page
/// (rule 5). Here Rune's menu and handles take the press before the strip can claim it; the
/// arbiter's veto is `selection_without_menu_vetoes_swipe`.
#[test]
fn selection_vetoes_swipe() {
    let mut rt = phone();
    let (x, y) = word_at(&rt, "pulled");
    long_press(&mut rt, (x, y));
    finger_up(&mut rt, x, y);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "the long press selected nothing");
    finger_down(&mut rt, 300.0, Y);
    for k in 1..=8 {
        finger_to(&mut rt, 300.0 - 20.0 * k as f32, Y);
        assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0), "move {k}");
    }
    finger_up(&mut rt, 140.0, Y);
    settle(&mut rt);
    assert_eq!((current(&rt), current_edge(&rt).1), (0, 0.0));
}

/// A mouse drag on the page (from the margin and across the text) selects, as on the Mac (#47),
/// and never moves the strip or turns: a mouse never swipes (rule 3).
#[test]
fn mouse_drag_never_moves_the_strip() {
    let mut rt = mac(testing::services(), 3);
    // Both drags run along the first line at or under y = 300, the second back from past its
    // end: where the lines fall depends on the book's own stylesheet (#156, #157).
    let y = {
        let book = rt.state.book().unwrap();
        let page = &book.pages()[0];
        // In window points: the page sits below the chrome (#198).
        let oy = testing::page_origin(&rt)[1];
        let [_, top, _, h] = *page
            .rects
            .iter()
            .find(|r| r[2] > 0.0 && oy + r[1] + r[3] > 300.0)
            .unwrap();
        oy + top + h * 0.5
    };
    for (from, to) in [((10.0, y), (600.0, y)), ((600.0, y), (50.0, y + 4.0))] {
        rt.pointer_move(from.0, from.1);
        rt.pointer_down(from.0, from.1);
        rt.frame(FRAME);
        for k in 1..=10 {
            let t = k as f32 / 10.0;
            rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            rt.frame(FRAME);
            assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0), "{from:?}, step {k}");
        }
        rt.pointer_up(to.0, to.1);
        settle(&mut rt);
        assert_eq!(current(&rt), 0);
        assert!(
            rt.selected_text().is_some_and(|t| t.len() > 20),
            "{from:?} selected nothing"
        );
    }
}

/// A swipe that starts on the chrome bar does nothing to the page (rule 1).
#[test]
fn swipe_on_chrome_bar_does_not_turn() {
    let mut rt = phone();
    let ([_, top, _, height], _) = rt.presented("chrome").expect("the chrome shows");
    let y = top + height * 0.5;
    finger_down(&mut rt, 250.0, y);
    for k in 1..=8 {
        finger_to(&mut rt, 250.0 - 20.0 * k as f32, y);
        assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0), "move {k}");
    }
    finger_up(&mut rt, 90.0, y);
    settle(&mut rt);
    assert_eq!(current(&rt), 0);
    assert!(rt.presented("chrome").is_some(), "the chrome went");
}

/// Once a swipe's slide is over, the app draws nothing: ten virtual seconds with no frame asked
/// for.
#[test]
fn not_animating_after_swipe() {
    let mut rt = phone();
    let at = drag_by(&mut rt, 300.0, -20.0, 5);
    finger_up(&mut rt, at, Y);
    settle(&mut rt);
    assert_eq!(current(&rt), 1);
    for frame in 0..100 {
        rt.frame(0.1);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "frame {frame}: animating {}, wake {:?}",
            rt.animating,
            rt.wake_deadline()
        );
    }
}

/// With Reduce Motion on, the page still follows the finger frame by frame (direct manipulation
/// isn't motion), and the release lands at once: a turn, and a drag let go short.
#[test]
fn reduced_motion_snaps_but_drag_follows() {
    let mut rt = phone();
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    finger_down(&mut rt, 300.0, Y);
    for k in 1..=10 {
        finger_to(&mut rt, 300.0 - 15.0 * k as f32, Y);
        assert_eq!(
            current_edge(&rt),
            ("page-0".to_owned(), -15.0 * (k - 1) as f32),
            "move {k}"
        );
    }
    finger_up(&mut rt, 150.0, Y);
    rt.frame(FRAME);
    assert_eq!(
        current_edge(&rt),
        ("page-1".to_owned(), 0.0),
        "landed in the release frame"
    );
    assert!(!rt.animating && rt.wake_deadline().is_none());

    let at = drag_by(&mut rt, 300.0, -10.0, 3);
    hold(&mut rt);
    assert_eq!(current_edge(&rt).1, -20.0);
    finger_up(&mut rt, at, Y);
    rt.frame(FRAME);
    assert_eq!(current_edge(&rt), ("page-1".to_owned(), 0.0), "sprang back at once");
    assert!(!rt.animating && rt.wake_deadline().is_none());
}

/// A finger that lands on a sliding page catches it where it's drawn, with no jump, drags it
/// 1:1, and lets it go, which the commit rule decides from where the finger landed; and every
/// frame of that, Rune draws the page where the model
/// says (`model_tracks_the_drawn_strip`'s rule, through a catch, a drag, a release and a settle).
/// A twin app that gets no finger shows where the slide would have been.
#[test]
fn caught_slide_follows_the_finger_with_no_jump() {
    fn tracks(rt: &mut Rt, what: &str) -> f32 {
        let (_, drawn) = current_edge(rt);
        let model = testing::strip_offset(rt);
        assert!(
            (drawn - model).abs() <= 0.5 / 3.0,
            "{what}: drawn at {drawn}, the model says {model}"
        );
        drawn
    }
    let (mut rt, mut twin) = (phone(), phone());
    for rt in [&mut rt, &mut twin] {
        touch_tap(rt, 380.0, Y);
        for _ in 0..6 {
            rt.frame(FRAME);
        }
    }
    finger_down(&mut rt, 200.0, Y);
    twin.frame(FRAME);
    assert_eq!(
        tracks(&mut rt, "down"),
        current_edge(&twin).1,
        "the finger's press stopped the slide"
    );
    finger_to(&mut rt, 195.0, Y);
    twin.frame(FRAME);
    assert_eq!(tracks(&mut rt, "within the slop"), current_edge(&twin).1);
    // Out of the slop: the strip is the finger's, from where the slide drew it.
    finger_to(&mut rt, 185.0, Y);
    twin.frame(FRAME);
    let caught = tracks(&mut rt, "caught");
    // Equal but for a float's rounding (0.00002 pt since Rune `f45386f`).
    let slid = current_edge(&twin).1;
    assert!(
        (caught - slid).abs() < 0.001,
        "the catch jumped the page: {caught}, {slid}"
    );
    let mut at = 185.0;
    for k in 1..=5 {
        at += 12.0;
        finger_to(&mut rt, at, Y);
        let drawn = tracks(&mut rt, &format!("drag {k}"));
        assert_eq!(drawn, caught + 12.0 * k as f32, "drag {k}");
    }
    // Held still for `hold`'s six frames: drawn where the model says, still, asking for nothing.
    let held = current_edge(&rt).1;
    for frame in 0..6 {
        rt.frame(FRAME);
        assert_eq!(tracks(&mut rt, &format!("held {frame}")), held, "held {frame}");
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "held {frame}: a page held still asks for frames: wake {:?}",
            rt.wake_deadline()
        );
    }
    finger_up(&mut rt, at, Y);
    for frame in 0..90 {
        rt.frame(FRAME);
        tracks(&mut rt, &format!("settle {frame}"));
        if !sliding(&rt) {
            break;
        }
    }
    assert!(!sliding(&rt), "still sliding");
    // The finger let go 45 pt right of where it landed: a turn back, to the page it caught
    // sliding away.
    assert_eq!((current(&rt), current_edge(&rt).1), (0, 0.0));
}

/// A finger that catches a page sliding in and pushes it on the same way finishes the turn it
/// caught: the page it caught comes to rest, with no second turn and no jump to clamp one (the
/// strip can't slide two pages, #135's decision 4). Rune draws it where the model says, every
/// frame, and no frame moves it further than the spring's own step.
#[test]
fn caught_slide_pushed_on_finishes_its_turn() {
    let mut rt = phone();
    touch_tap(&mut rt, 380.0, Y);
    for _ in 0..8 {
        rt.frame(FRAME);
    }
    assert_eq!(current(&rt), 1);
    let mut last = edge(&rt, "page-1");
    assert!(last > 60.0, "the slide is under way: {last}");
    let mut track = |rt: &mut Rt, what: &str| {
        let (key, drawn) = current_edge(rt);
        let model = testing::strip_offset(rt);
        assert!(
            (drawn - model).abs() <= 0.5 / 3.0,
            "{what}: drawn at {drawn}, the model says {model}"
        );
        assert_eq!(key, "page-1", "{what}: a second turn");
        assert!((drawn - last).abs() < 40.0, "{what}: jumped from {last} to {drawn}");
        last = drawn;
    };
    finger_down(&mut rt, 200.0, Y);
    track(&mut rt, "down");
    let mut at = 200.0;
    for k in 1..=5 {
        at -= 12.0;
        finger_to(&mut rt, at, Y);
        track(&mut rt, &format!("push {k}"));
    }
    finger_up(&mut rt, at, Y);
    for frame in 0..90 {
        rt.frame(FRAME);
        track(&mut rt, &format!("settle {frame}"));
        if !sliding(&rt) {
            break;
        }
    }
    assert_eq!((current(&rt), current_edge(&rt).1), (1, 0.0));
}

/// Rule 5 for a selection with no menu up, the arbiter's own veto: a selection made the way caret
/// browsing (#23) makes one, not by long press. After a long press Rune's
/// menu and handles take the next press themselves (`selection_vetoes_swipe`); with no menu up
/// Rune hands the finger to the strip, and only the arbiter stops it.
#[test]
fn selection_without_menu_vetoes_swipe() {
    let mut rt = phone();
    rt.update(|_, tx| tx.select_text("text-0-0", 0..30));
    rt.frame(FRAME);
    settle(&mut rt);
    assert!(rt.selected_text().is_some(), "nothing selected");
    finger_down(&mut rt, 300.0, Y);
    for k in 1..=8 {
        finger_to(&mut rt, 300.0 - 20.0 * k as f32, Y);
        assert_eq!(current_edge(&rt), ("page-0".to_owned(), 0.0), "move {k}");
    }
    finger_up(&mut rt, 140.0, Y);
    settle(&mut rt);
    assert_eq!((current(&rt), current_edge(&rt).1), (0, 0.0));
}

/// A centre tap on the page's text, anywhere down it, does nothing (#198): it leaves no selection,
/// so the next swipe turns (#144, the guard for rune#4595's fix), and the chrome stays. On the
/// iPhone's runtime with its 59 pt top inset, at `scale`: a tap every 17 pt from just under the
/// chrome bar (y 112; the page starts at 103) to y 770, above the text's bottom edge (786: below it
/// the folio's button takes the tap, #362), each followed by a swipe from where it tapped, through
/// the chapter's pages.
/// One test per scale: 1×, 1.5× (a scaled Mac display's kind), 2× and 3×.
fn centre_tap_on_text_leaves_the_next_swipe_free(scale: f32) {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::services()
        },
        PHONE,
        scale,
    );
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    for (k, y) in (124..=785).step_by(17).enumerate() {
        let y = y as f32;
        let page = current(&rt);
        touch_tap(&mut rt, 195.0, y);
        rt.frame(FRAME);
        assert!(
            rt.presented("chrome").is_some(),
            "{scale}×: the tap at y {y} hid the chrome"
        );
        assert_eq!(current(&rt), page, "{scale}×: the tap at y {y} turned");
        finger_down(&mut rt, 300.0, y);
        for step in 1..=4 {
            finger_to(&mut rt, 300.0 - 20.0 * step as f32, y);
        }
        finger_up(&mut rt, 220.0, y);
        for _ in 0..60 {
            rt.frame(FRAME);
        }
        assert_eq!(
            current(&rt),
            page + 1,
            "{scale}×: tap {k} at y {y}: the swipe after it didn't turn"
        );
    }
}

#[test]
fn centre_tap_on_text_leaves_the_next_swipe_free_at_1x() {
    centre_tap_on_text_leaves_the_next_swipe_free(1.0);
}

#[test]
fn centre_tap_on_text_leaves_the_next_swipe_free_at_1_5x() {
    centre_tap_on_text_leaves_the_next_swipe_free(1.5);
}

#[test]
fn centre_tap_on_text_leaves_the_next_swipe_free_at_2x() {
    centre_tap_on_text_leaves_the_next_swipe_free(2.0);
}

#[test]
fn centre_tap_on_text_leaves_the_next_swipe_free_at_3x() {
    centre_tap_on_text_leaves_the_next_swipe_free(3.0);
}
