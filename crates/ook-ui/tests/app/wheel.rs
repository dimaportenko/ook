//! The trackpad and the mouse wheel turn pages on the Mac (#138): `ook_ui::app` on a Mac-sized
//! headless runtime at 2×, events through `Runtime::wheel_event` the way Rune sends them, with a
//! 120 Hz frame between them, on Rune's virtual clock. No test sleeps; a timer test (the wheel's
//! 160 ms of quiet) steps frames, never `settle`, which moves the clock by up to a second.
//!
//! What no test here reaches is AppKit's own phase and momentum sequence: these are synthetic
//! events that follow Rune's contract (`on_wheel` in `lib.rs` says so). The walk's trackpad step
//! (#140) is that check.

use ook_core::Spot;
use ook_ui::Services;
use ook_ui::testing::{self, settle, sliding};
use rune::{GesturePhase, Runtime, WheelEvent};

type Rt = Runtime<ook_ui::State>;

const FRAME: f64 = 1.0 / 120.0;
const MAC: (f32, f32) = (800.0, 600.0);
const SCALE: f32 = 2.0;

/// Spine item `spine` of the fixture on a Mac-sized runtime, settled.
fn mac(spine: usize) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(spine),
            ..testing::services()
        },
        MAC,
        SCALE,
    );
    settle(&mut rt);
    rt
}

/// One wheel event over the page, then a frame to hear it.
fn wheel(rt: &mut Rt, dx: f32, dy: f32, phase: GesturePhase, momentum: bool) {
    rt.wheel_event(WheelEvent::new(dx, dy).at(400.0, 300.0).phase(phase).momentum(momentum));
    rt.frame(FRAME);
}

/// A trackpad swipe by `dxs`, a delta per frame (the first `Began`, the rest `Moved`), then
/// `pause` frames with the fingers still, then the lift (`Ended`, no delta).
fn swipe(rt: &mut Rt, dxs: &[f32], pause: usize) {
    for (k, &dx) in dxs.iter().enumerate() {
        let phase = if k == 0 {
            GesturePhase::Began
        } else {
            GesturePhase::Moved
        };
        wheel(rt, dx, 0.0, phase, false);
    }
    for _ in 0..pause {
        rt.frame(FRAME);
    }
    wheel(rt, 0.0, 0.0, GesturePhase::Ended, false);
}

/// The coast after a lift: `n` momentum events of `dx` a frame apart, with the phases AppKit
/// gives them.
fn coast(rt: &mut Rt, dx: f32, n: usize) {
    wheel(rt, dx, 0.0, GesturePhase::Began, true);
    for _ in 0..n {
        wheel(rt, dx, 0.0, GesturePhase::Moved, true);
    }
    wheel(rt, 0.0, 0.0, GesturePhase::Ended, true);
}

fn page_key(current: Spot, spot: Spot) -> String {
    if spot.spine_index == current.spine_index {
        format!("page-{}", spot.page)
    } else {
        format!("page-{}-{}", spot.spine_index, spot.page)
    }
}

/// The drawn left edge of the page on screen.
fn current_edge(rt: &Rt) -> f32 {
    let current = rt.state.book().unwrap().spot().unwrap();
    rt.presented(&page_key(current, current)).expect("the page is drawn").0[0]
}

fn current(rt: &Rt) -> usize {
    rt.state.book().unwrap().current()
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

/// Frames until the app stops drawing, and whether it did.
fn at_rest(rt: &mut Rt) -> bool {
    for _ in 0..120 {
        if !rt.animating && rt.wake_deadline().is_none() && !sliding(rt) {
            return true;
        }
        rt.frame(FRAME);
    }
    false
}

/// A phased swipe then a long burst of momentum: exactly one page on, then the app at rest. The
/// page follows the fingers 1:1 while they're down, and the coast moves nothing.
#[test]
fn trackpad_swipe_turns_once() {
    let mut rt = mac(3);
    wheel(&mut rt, -10.0, 0.0, GesturePhase::Began, false);
    for k in 2..=4 {
        wheel(&mut rt, -10.0, 0.0, GesturePhase::Moved, false);
        let x = current_edge(&rt);
        // The first delta decided it (10 pt): the page follows the travel since then.
        assert!(
            (x + 10.0 * (k - 1) as f32).abs() < 0.01,
            "after {k} deltas the page is at {x}"
        );
    }
    assert_eq!(current(&rt), 0, "the fingers are still down");
    for _ in 0..6 {
        rt.frame(FRAME);
    }
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    assert_eq!(current(&rt), 1, "40 pt turned it as it lifted");
    coast(&mut rt, -40.0, 40);
    assert!(at_rest(&mut rt), "still drawing");
    assert_eq!(current(&rt), 1, "the coast turned a second page");
    assert_eq!(current_edge(&rt), 0.0);
}

/// A trackpad swipe the system takes away (Rune's `Ended` with `cancelled`: a notification, Mission
/// Control) springs back and turns nothing, however far it went (#140's step 24).
#[test]
fn cancelled_trackpad_swipe_springs_back() {
    let mut rt = mac(3);
    wheel(&mut rt, -30.0, 0.0, GesturePhase::Began, false);
    for _ in 0..3 {
        wheel(&mut rt, -30.0, 0.0, GesturePhase::Moved, false);
    }
    let ended = WheelEvent::new(0.0, 0.0).at(400.0, 300.0).phase(GesturePhase::Ended);
    rt.wheel_event(ended.cancelled(true));
    rt.frame(FRAME);
    assert!(at_rest(&mut rt), "still drawing");
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));
}

/// A sideways wheel (no phases, as a mouse sends it) turns one page per 40 pt, and not again until
/// it's been quiet for 160 ms, however long it keeps rolling.
#[test]
fn wheel_turns_once_per_40pt() {
    let mut rt = mac(3);
    let moved = GesturePhase::Moved;
    // 30 pt in three deltas: not yet. The page doesn't stir.
    for _ in 0..3 {
        wheel(&mut rt, -10.0, 0.0, moved, false);
    }
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));
    wheel(&mut rt, -10.0, 0.0, moved, false);
    assert_eq!(current(&rt), 1, "40 pt");
    // It keeps rolling for 0.5 s (60 frames), a turn's worth every 4 frames: nothing more.
    for _ in 0..60 {
        wheel(&mut rt, -10.0, 0.0, moved, false);
    }
    assert_eq!(current(&rt), 1);
    // 160 ms of quiet (20 frames, a little over), then the next 40 pt.
    for _ in 0..20 {
        rt.frame(FRAME);
    }
    wheel(&mut rt, -40.0, 0.0, moved, false);
    assert_eq!(current(&rt), 2);
    // And back, the other way (content moving right).
    for _ in 0..20 {
        rt.frame(FRAME);
    }
    wheel(&mut rt, 40.0, 0.0, moved, false);
    assert_eq!(current(&rt), 1);
    assert!(at_rest(&mut rt));
}

/// The wheel's 160 ms of quiet is measured between the events' own times (Rune's
/// `WheelEvent::time`), not between the frames that hear them. Two events of one roll 20 ms apart,
/// with a slow frame (200 ms) between them, turn once; two events 170 ms apart, heard in the same
/// frame, turn twice.
#[test]
fn wheel_quiet_is_between_the_events_own_times() {
    let mut rt = mac(3);
    let roll = |rt: &mut Rt, t: f64| {
        let ev = WheelEvent::new(-40.0, 0.0).at(400.0, 300.0).phase(GesturePhase::Moved);
        rt.wheel_event(ev.time(Some(t)));
    };
    let t = clock(&mut rt);
    roll(&mut rt, t);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 1);
    rt.frame(0.2);
    roll(&mut rt, t + 0.02);
    rt.frame(FRAME);
    assert_eq!(current(&rt), 1, "one roll, a slow frame inside it, turned twice");

    let t = clock(&mut rt) + 1.0;
    roll(&mut rt, t);
    roll(&mut rt, t + 0.17);
    rt.frame(FRAME);
    assert_eq!(
        current(&rt),
        3,
        "two rolls 170 ms apart, heard in one frame, turned once"
    );
}

/// A vertical wheel and a mostly vertical trackpad swipe leave the page where it was, nothing
/// drawn and nothing turned, and a vertical swipe's coast too.
#[test]
fn vertical_wheel_and_swipe_leave_the_page() {
    let mut rt = mac(3);
    for _ in 0..20 {
        wheel(&mut rt, 0.0, -30.0, GesturePhase::Moved, false);
    }
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));
    assert!(at_rest(&mut rt));
    // A swipe that starts vertical and drifts sideways later is still nothing.
    wheel(&mut rt, 1.0, -9.0, GesturePhase::Began, false);
    for _ in 0..5 {
        wheel(&mut rt, -30.0, -1.0, GesturePhase::Moved, false);
        assert_eq!(current_edge(&rt), 0.0);
    }
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    coast(&mut rt, -40.0, 20);
    assert!(at_rest(&mut rt));
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));
}

/// A touchscreen's two-finger pan reaches `on_wheel` with `touch` set: the page leaves it alone.
#[test]
fn touch_pan_is_not_the_trackpad() {
    let mut rt = mac(3);
    for (k, phase) in [
        GesturePhase::Began,
        GesturePhase::Moved,
        GesturePhase::Moved,
        GesturePhase::Ended,
    ]
    .into_iter()
    .enumerate()
    {
        let dx = if k == 3 { 0.0 } else { -40.0 };
        rt.wheel_event(
            WheelEvent::new(dx, 0.0)
                .at(400.0, 300.0)
                .phase(phase)
                .touch(true)
                .precise(true),
        );
        rt.frame(FRAME);
    }
    assert!(at_rest(&mut rt));
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));
}

/// With Reduce Motion on, the page still follows the fingers, and the release lands at once: the
/// new page is on screen in the frame that hears the lift, and the app stops drawing. A pulled-back
/// swipe lands back at once too.
#[test]
fn reduced_motion_snaps_but_drag_follows() {
    let mut rt = mac(3);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    wheel(&mut rt, -10.0, 0.0, GesturePhase::Began, false);
    for _ in 0..4 {
        wheel(&mut rt, -10.0, 0.0, GesturePhase::Moved, false);
    }
    assert_eq!(current_edge(&rt), -40.0, "the drag follows, from where it decided");
    for _ in 0..6 {
        rt.frame(FRAME);
    }
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    assert_eq!(
        (current(&rt), current_edge(&rt)),
        (1, 0.0),
        "landed in the release frame"
    );
    assert_eq!(rt.wake_deadline(), None);
    coast(&mut rt, -40.0, 10);
    assert!(at_rest(&mut rt));
    assert_eq!(current(&rt), 1);

    // Pulled short: the page was at -20, and lands at 0, on the same page.
    swipe(&mut rt, &[-10.0, -10.0], 6);
    assert_eq!((current(&rt), current_edge(&rt)), (1, 0.0));
    assert_eq!(rt.wake_deadline(), None);
}

/// At the book's first page a swipe right stretches the page with resistance, never as far as the
/// fingers went, and springs back to 0 on the same page, flicked or not. The book's last page is
/// the same toward the left.
#[test]
fn trackpad_at_the_book_ends_rubber_bands() {
    let mut rt = mac(0);
    assert_eq!(current(&rt), 0);
    wheel(&mut rt, 20.0, 0.0, GesturePhase::Began, false);
    for _ in 0..4 {
        wheel(&mut rt, 20.0, 0.0, GesturePhase::Moved, false);
    }
    let x = current_edge(&rt);
    assert!(x > 20.0 && x < 100.0, "100 pt of finger gave {x} of page");
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    assert!(at_rest(&mut rt));
    assert_eq!((current(&rt), current_edge(&rt)), (0, 0.0));

    // The book's last page (the fixture's spine has 15 items): swipe left, a flick that would
    // turn anywhere else.
    let mut rt = mac(14);
    let count = rt.state.book().unwrap().pages().len();
    for _ in 1..count {
        rt.key(rune::KeyEvent {
            key: rune::Key::Right,
            mods: rune::Mods::default(),
        });
        settle(&mut rt);
    }
    assert_eq!(current(&rt), count - 1);
    swipe(&mut rt, &[-30.0, -30.0, -30.0], 0);
    assert_eq!(current(&rt), count - 1, "there is no page to turn to");
    assert!(at_rest(&mut rt));
    assert_eq!(current_edge(&rt), 0.0);
    // Held, it stretches the other way round: left of the page, less than the fingers' 90 pt.
    wheel(&mut rt, -30.0, 0.0, GesturePhase::Began, false);
    wheel(&mut rt, -30.0, 0.0, GesturePhase::Moved, false);
    wheel(&mut rt, -30.0, 0.0, GesturePhase::Moved, false);
    let x = current_edge(&rt);
    assert!(x < -20.0 && x > -90.0, "90 pt of finger gave {x} of page");
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    assert!(at_rest(&mut rt));
    assert_eq!(current_edge(&rt), 0.0);
}

/// The model's offset is where Rune draws the page on screen, every frame, through a swipe: the
/// fingers' drag, the release that springs on from their speed, and a swipe that takes the strip
/// mid-slide (it starts from where the page is, never a jump). Within half a device pixel.
#[test]
fn model_tracks_the_strip_through_a_swipe() {
    fn agree(rt: &mut Rt, what: &str) {
        let (drawn, model) = (current_edge(rt), testing::strip_offset(rt));
        assert!(
            (drawn - model).abs() <= 0.5 / SCALE,
            "{what}: drawn at {drawn}, the model says {model}"
        );
    }
    let mut rt = mac(3);
    wheel(&mut rt, -15.0, 0.0, GesturePhase::Began, false);
    for k in 0..4 {
        wheel(&mut rt, -15.0, 0.0, GesturePhase::Moved, false);
        agree(&mut rt, &format!("drag {k}"));
    }
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    for k in 0..8 {
        agree(&mut rt, &format!("slide {k}"));
        rt.frame(FRAME);
    }
    // Take it mid-slide, with small deltas: the fingers are under the slop for two frames while
    // the slide goes on, and the page takes them from where it is when they leave it, never
    // from rest. Every frame it's where the model says, and the frame it decides moves it by a
    // frame of the slide and the fingers' own 3 pt, no more.
    let mut edges = vec![current_edge(&rt)];
    wheel(&mut rt, -3.0, 0.0, GesturePhase::Began, false);
    for k in 0..4 {
        edges.push(current_edge(&rt));
        agree(&mut rt, &format!("under the slop {k}"));
        wheel(&mut rt, -3.0, 0.0, GesturePhase::Moved, false);
    }
    edges.push(current_edge(&rt));
    agree(&mut rt, "dragged on");
    let steps: Vec<f32> = edges.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(edges[0] > 50.0, "the slide is still far from rest: {edges:?}");
    for (k, step) in steps.iter().enumerate() {
        // The slide slows as it goes: a step may be the last one's, less, plus the fingers' 3 pt.
        let before = if k == 0 { *step } else { steps[k - 1] };
        assert!(
            *step <= 1.0 && step.abs() <= before.abs() + 3.5,
            "step {k} of {steps:?}"
        );
    }
    wheel(&mut rt, 0.0, 0.0, GesturePhase::Ended, false);
    for k in 0..90 {
        rt.frame(FRAME);
        agree(&mut rt, &format!("second slide {k}"));
        if !sliding(&rt) {
            return;
        }
    }
    panic!("still sliding");
}

/// The fingers' speed carries into the slide: a fast lift that turns keeps moving the page on
/// at that speed, and a fast pull-back that cancels springs home in a few frames, where a spring
/// from rest would still be most of the way out.
#[test]
fn release_carries_the_fingers_speed() {
    // A turn at 3600 pt/s (30 pt a frame): the first frame after the release moves the page on by
    // more than a spring from rest does in a frame (10.9 pt of 800).
    let mut rt = mac(3);
    swipe(&mut rt, &[-30.0, -30.0, -30.0], 0);
    assert_eq!(current(&rt), 1);
    let (a, b) = (current_edge(&rt), {
        rt.frame(FRAME);
        current_edge(&rt)
    });
    assert!(a - b > 25.0, "the page moved {} pt in a frame, at 3600 pt/s", a - b);

    // A cancel: dragged 30 pt left from where it decided, pulled back 40 pt in two frames, then
    // let go moving right at 2400 pt/s: no turn, and the page (10 pt right of rest) goes on
    // right at that speed before it springs back, where a spring from rest would be moving left.
    let mut rt = mac(3);
    swipe(&mut rt, &[-30.0, -30.0, 20.0, 20.0], 0);
    assert_eq!(current(&rt), 0, "moving back as it lifted: no turn");
    let a = current_edge(&rt);
    rt.frame(FRAME);
    rt.frame(FRAME);
    let b = current_edge(&rt);
    assert!(b > a + 2.0, "it went {a} then {b}: the speed wasn't carried");
}

/// A trackpad swipe starts with small deltas, and the page follows the fingers from where the
/// swipe decided (8 pt of travel), not by everything they've gone: `Began −3`, then `Moved −3` ×3
/// gave `[0, 0, −9, −12]` before, a 9 pt jump in one frame.
#[test]
fn trackpad_leaving_the_slop_never_jumps_the_page() {
    let mut rt = mac(3);
    wheel(&mut rt, -3.0, 0.0, GesturePhase::Began, false);
    let mut edges = vec![current_edge(&rt)];
    for _ in 0..4 {
        wheel(&mut rt, -3.0, 0.0, GesturePhase::Moved, false);
        edges.push(current_edge(&rt));
    }
    // 3 and 6 pt are under the slop, 9 decides it: the page is still at rest, then follows 3 pt a
    // frame.
    assert_eq!(edges, [0.0, 0.0, 0.0, -3.0, -6.0]);
}
