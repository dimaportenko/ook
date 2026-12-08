//! The gesture arbiter (ADR-0005): the one place that decides what input on the page means to
//! the reader. Rune recognises the raw input (hit-testing, its touch machine, the long press,
//! mouse drag selection, key routing); the page's Rune handlers translate what they hear into an
//! [`Input`], and apply the [`Verdict`] that [`Arbiter::step`] returns. This module never imports
//! `rune`, so every rule is a unit test here.
//!
//! The rules, highest first, and where each one lives:
//!
//! 1. **A surface over the page takes every press on it** (the chrome bar, the ToC and its
//!    scrim). Rune's hit-testing enforces it: such a press never reaches the page's handlers, so
//!    the arbiter hears a [`Input::Down`] at most (the window-wide press observer) and never the
//!    release, and gives no verdict. A surface that holds the keyboard (the ToC) also takes the
//!    turn keys: [`Scene::surface_holds_keys`].
//! 2. **A cancelled sequence means nothing.** Rune never runs the page's press for a sequence it
//!    cancelled (a touch the system took, Escape, focus loss), so the arbiter hears no
//!    [`Input::Up`] for it, and the next [`Input::Down`] starts afresh. A window move between the
//!    press and the release cancels too: a new origin in [`Input::WindowAt`] (#78: dragging the
//!    macOS window by its title bar sends the page a press and a release at the same window
//!    point, and only the window's position tells that from a click).
//! 3. **Selection beats page gestures.** A mouse press that travels past [`MOUSE_SLOP`] is
//!    Rune's selection drag and is never a tap, even where Rune still runs the page's press on its
//!    release (beyond a line's end, where it selects nothing). Rune decides the long press; a
//!    sequence it took never reaches the release here.
//! 4. **A tap goes to the first that applies:** (a) an existing selection, which it clears;
//!    (b) a link region (slice 7); (c) an edge zone, which turns the page that way; (d) the
//!    centre, which toggles the chrome.
//! 5. **A swipe beats a tap** (#137). A finger sequence the page strip's drag hears past the
//!    touch slop ([`Input::Drag`]: Rune's `claims_drag_axis` took it), mostly horizontal, with no
//!    text selected when it went down, is a swipe: the strip follows it ([`Verdict::Strip`],
//!    rubber-banded at the book's ends) and its release is never a tap. The release, or a
//!    cancel, settles the strip ([`Verdict::Settle`]) by [`commit`]. A finger held still for
//!    Rune's long press is a selection, and Rune never gives the strip its drag after that (its
//!    touch machine sends the rest of the sequence nowhere): rule 3.
//! 6. **Turn keys turn** unless a surface holds the keyboard.
//!
//! The wheel is slice 5's other row (#138). It decides a release with [`commit`] too.

/// Rune's mouse click slop (`CLICK_SLOP`, 4 pt along each axis at `2e4cf2c`,
/// `runtime/input/press_run.rs`): a mouse press that travels further is a drag, never a tap.
/// Change it with Rune's.
const MOUSE_SLOP: f32 = 4.0;
/// Rune's touch slop (`TOUCH_SLOP`, 8 pt in any direction at `2e4cf2c`,
/// `runtime/input/touch_machine.rs`). Change it with Rune's.
const TOUCH_SLOP: f32 = 8.0;
/// The share of the page's width at either edge where a tap turns the page (ook-reader's turn
/// zones). The centre between them toggles the chrome.
const EDGE_ZONE: f32 = 0.2;
/// How far a swipe has to go sideways to turn when it's let go (ook-reader's `SWIPE_MIN_PX`).
const SWIPE_MIN: f32 = 40.0;
/// How fast a release has to move sideways, in points per second, to turn however short the
/// swipe was: a flick. A starting value (#135); the walk tunes it.
const FLICK: f32 = 300.0;
/// How fast a release moving back toward where the swipe started, in points per second, cancels
/// it: slower than this is a finger coming to rest. A starting value (#135); the walk tunes it.
const REVERSING: f32 = 50.0;

use rune_motion::{VelocityTracker, rubber_band_clamp};

/// What the primary pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pointer {
    Mouse,
    Touch,
}

/// One input on the page, in window points. `t` is when it happened, in seconds on the window's
/// clock: the swipe's velocity comes from it (#137).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Input {
    /// The primary pointer went down: a pointer sequence starts.
    Down { at: [f32; 2], t: f64, pointer: Pointer },
    /// The pointer moved while down.
    Move { at: [f32; 2], t: f64 },
    /// The pointer went up on the page, and Rune counted it as a press there; or the page strip's
    /// drag ended (#137).
    Up { at: [f32; 2], t: f64 },
    /// The page strip's drag moved (#137): Rune gave the strip a finger past the touch slop,
    /// mostly sideways (`claims_drag_axis`), or a mouse drag on it.
    Drag { at: [f32; 2], t: f64 },
    /// The page strip's drag was cancelled (#137): the system took the touch, Escape, focus loss,
    /// a surface appearing.
    Cancel,
    /// The window's content is at this origin on screen (its top-left, in global points), as
    /// the system reports it. A change from the last report is a window move; the first report
    /// isn't. The system reports a position only once it has moved by its own threshold, so any
    /// change is a real move.
    WindowAt([f32; 2]),
    /// A page-turn key: a page forward (1) or back (-1).
    TurnKey(isize),
}

/// What the page looks like as the input arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scene {
    /// The page's rect, `[x, y, width, height]` in window points (the safe area's).
    pub page: [f32; 4],
    /// Whether text on the page is selected.
    pub selection: bool,
    /// Whether a surface over the page (the ToC) holds the keyboard.
    pub surface_holds_keys: bool,
    /// Whether text was selected as the input arrived, for rule 5's swipe veto only (#137): rule
    /// 4 (a) reads [`Scene::selection`].
    pub text_selected: bool,
    /// Where the page strip draws the page on screen, in points from its rest: a finger catching
    /// a slide drags it from there (#137).
    pub strip_offset: f32,
    /// Whether the page on screen is the book's first, or its last: a swipe past it rubber-bands.
    pub at_start: bool,
    pub at_end: bool,
}

/// What the reader asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verdict {
    Nothing,
    /// Turn this many pages, forward if positive.
    Turn(isize),
    /// Show or hide the chrome.
    ToggleChrome,
    /// Clear the selection.
    ClearSelection,
    /// Draw the page on screen at `offset` points from its rest: a finger is dragging the strip.
    Strip {
        offset: f32,
    },
    /// Let go of the strip: turn `turn` pages (-1, 0 or 1), and spring to rest from where the
    /// strip is at `velocity` points per second along x.
    Settle {
        turn: isize,
        velocity: f32,
    },
}

/// The pointer sequence under way, if any, and what it can still become.
#[derive(Debug, Default)]
pub(crate) struct Arbiter {
    pending: Option<Pending>,
    /// Where the window's content was last reported on screen.
    window: Option<[f32; 2]>,
    /// The finger sequence under way that the strip's drag hasn't heard yet: it can still become
    /// a swipe (#137).
    finger: Option<Finger>,
    /// The swipe under way.
    swipe: Option<Swipe>,
}

/// A finger that went down, not yet heard by the strip's drag.
#[derive(Debug)]
struct Finger {
    from: [f32; 2],
    /// Whether text was selected as it went down: rule 5's veto.
    selected: bool,
}

/// A swipe: a finger dragging the page strip.
#[derive(Debug)]
struct Swipe {
    from: [f32; 2],
    /// Where the strip drew the page on screen when the swipe took it, and how far the finger had
    /// travelled then: the strip moves with the finger from there, so a finger that catches a
    /// slide (or leaves the slop) never jumps it.
    caught: f32,
    travel: f32,
    /// The finger's x over time, for the release's velocity.
    tracker: VelocityTracker<f32>,
}

impl Swipe {
    /// Where the strip draws the page on screen with the finger at `x`: 1:1 with the finger from
    /// where it caught the strip, through [`banded`].
    fn offset(&self, x: f32, scene: &Scene) -> f32 {
        banded(self.caught + (x - self.from[0]) - self.travel, scene)
    }
}

/// The strip's offset (points from the page on screen's rest, positive to the right) for a
/// dragged `raw` offset: as it is within reach, and rubber-banded (`rune_motion`'s iOS curve, over
/// a page width) past it. Out of reach is past the book's first page to the right (`at_start`)
/// or its last to the left (`at_end`), and past one page either side anywhere: the strip shows at
/// most the neighbour it's sliding to (#135's decision 4). For anything that drags the strip
/// (the finger here, the trackpad, #138).
pub(crate) fn banded(raw: f32, scene: &Scene) -> f32 {
    let width = scene.page[2];
    let min = if scene.at_end { 0.0 } else { -width };
    let max = if scene.at_start { 0.0 } else { width };
    rubber_band_clamp(raw, min, max, width)
}

/// A sequence still within its slop, so still a tap if it lifts now.
#[derive(Debug)]
struct Pending {
    from: [f32; 2],
    pointer: Pointer,
    /// Whether text was selected when the sequence started: Rune clears the selection on the
    /// mouse's press, before the release asks what the tap means.
    selection: bool,
}

impl Pending {
    /// Rune's slop: a square for the mouse, a disc for a finger.
    fn within_slop(&self, [x, y]: [f32; 2]) -> bool {
        let (dx, dy) = (x - self.from[0], y - self.from[1]);
        match self.pointer {
            Pointer::Mouse => dx.abs() <= MOUSE_SLOP && dy.abs() <= MOUSE_SLOP,
            Pointer::Touch => dx.hypot(dy) <= TOUCH_SLOP,
        }
    }
}

impl Arbiter {
    /// One input, what the page looks like now, and what the reader asked for.
    pub(crate) fn step(&mut self, input: Input, scene: &Scene) -> Verdict {
        match input {
            Input::Down { at, pointer, .. } => {
                self.pending = Some(Pending {
                    from: at,
                    pointer,
                    selection: scene.selection,
                });
                self.finger = (pointer == Pointer::Touch).then_some(Finger {
                    from: at,
                    selected: scene.text_selected,
                });
                // A swipe whose end never arrived lets go of the strip.
                match self.swipe.take() {
                    Some(_) => Verdict::Settle { turn: 0, velocity: 0.0 },
                    None => Verdict::Nothing,
                }
            }
            Input::Move { at, .. } => {
                if self.pending.as_ref().is_some_and(|p| !p.within_slop(at)) {
                    self.pending = None;
                }
                Verdict::Nothing
            }
            Input::Up { at, t } => {
                self.finger = None;
                if let Some(mut swipe) = self.swipe.take() {
                    self.pending = None;
                    swipe.tracker.add(t, at[0]);
                    let velocity = swipe.tracker.velocity();
                    let (dx, dy) = (at[0] - swipe.from[0], at[1] - swipe.from[1]);
                    // Whether the strip can slide a turn of `turn` from where the finger left it
                    // without the one-page clamp.
                    let (width, offset) = (scene.page[2], swipe.offset(at[0], scene));
                    let slides = |turn: isize| (offset + turn as f32 * width).abs() <= width;
                    let turn = match commit(dx, dy, velocity) {
                        1 if scene.at_end => 0,
                        -1 if scene.at_start => 0,
                        // A turn the strip can't take without jumping: a finger that caught a page
                        // sliding in and pushed it on the same way. It finishes the turn it caught
                        // (iOS pages decide from where the page is), not a second one the
                        // one-page clamp would jump into.
                        turn if !slides(turn) => 0,
                        turn => turn,
                    };
                    return Verdict::Settle { turn, velocity };
                }
                match self.pending.take() {
                    Some(p) if p.within_slop(at) => tap(at, p.selection, scene),
                    _ => Verdict::Nothing,
                }
            }
            Input::Drag { at, t } => {
                if let Some(finger) = self.finger.take_if(|f| {
                    let (dx, dy) = (at[0] - f.from[0], at[1] - f.from[1]);
                    dx.hypot(dy) > TOUCH_SLOP
                }) {
                    let (dx, dy) = (at[0] - finger.from[0], at[1] - finger.from[1]);
                    if !finger.selected && dx.abs() > dy.abs() {
                        // A swipe's release is never a tap.
                        self.pending = None;
                        self.swipe = Some(Swipe {
                            from: finger.from,
                            caught: scene.strip_offset,
                            travel: dx,
                            tracker: VelocityTracker::new(),
                        });
                    }
                }
                match &mut self.swipe {
                    Some(swipe) => {
                        swipe.tracker.add(t, at[0]);
                        Verdict::Strip {
                            offset: swipe.offset(at[0], scene),
                        }
                    }
                    None => Verdict::Nothing,
                }
            }
            Input::Cancel => {
                (self.pending, self.finger) = (None, None);
                match self.swipe.take() {
                    Some(_) => Verdict::Settle { turn: 0, velocity: 0.0 },
                    None => Verdict::Nothing,
                }
            }
            Input::WindowAt(origin) => {
                if self.window.replace(origin).is_some_and(|was| was != origin) {
                    self.pending = None;
                }
                Verdict::Nothing
            }
            Input::TurnKey(delta) if !scene.surface_holds_keys => Verdict::Turn(delta),
            Input::TurnKey(_) => Verdict::Nothing,
        }
    }
}

/// Rule 4: what a tap at `at` means.
fn tap([x, _]: [f32; 2], selection: bool, scene: &Scene) -> Verdict {
    let [left, _, width, _] = scene.page;
    if selection {
        Verdict::ClearSelection
    } else if x < left + width * EDGE_ZONE {
        Verdict::Turn(-1)
    } else if x > left + width * (1.0 - EDGE_ZONE) {
        Verdict::Turn(1)
    } else {
        Verdict::ToggleChrome
    }
}

/// The swipe commit rule (#135), one rule for the finger swipe (#137) and the trackpad (#138):
/// what letting go after travelling `dx`, `dy` points, moving at `v` points per second along x,
/// asks for. A turn forward (1, a swipe to the left), back (-1), or none (0).
///
/// A release moving back faster than [`REVERSING`] cancels: the reader changed their mind. Else a
/// mostly horizontal swipe turns its way once it's gone [`SWIPE_MIN`], or is let go at
/// [`FLICK`] or faster. Anything else springs back.
pub(crate) fn commit(dx: f32, dy: f32, v: f32) -> isize {
    let reversing = v * dx < 0.0 && v.abs() > REVERSING;
    let far_or_fast = dx.abs() >= SWIPE_MIN || v.abs() >= FLICK;
    if reversing || !far_or_fast || dx.abs() <= dy.abs() {
        return 0;
    }
    if dx < 0.0 { 1 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::{Arbiter, Input, Pointer, Scene, Verdict, commit};

    /// An 800 × 600 page at the window's origin: the edge zones are its outer 160 pt.
    fn scene() -> Scene {
        Scene {
            page: [0.0, 0.0, 800.0, 600.0],
            ..Scene::default()
        }
    }

    /// The verdict of the last of `inputs`, after the others. Every other one gives nothing.
    fn verdict(inputs: &[Input], scene: &Scene) -> Verdict {
        let mut arbiter = Arbiter::default();
        let (last, before) = inputs.split_last().expect("an input");
        for &input in before {
            assert_eq!(arbiter.step(input, scene), Verdict::Nothing, "{input:?}");
        }
        arbiter.step(*last, scene)
    }

    fn tap(pointer: Pointer, x: f32, y: f32) -> [Input; 2] {
        [down(pointer, x, y), up(x, y)]
    }

    fn down(pointer: Pointer, x: f32, y: f32) -> Input {
        Input::Down {
            at: [x, y],
            t: 0.0,
            pointer,
        }
    }

    fn to(x: f32, y: f32) -> Input {
        Input::Move { at: [x, y], t: 0.0 }
    }

    fn up(x: f32, y: f32) -> Input {
        Input::Up { at: [x, y], t: 0.0 }
    }

    #[test]
    fn tap_in_edge_zone_turns() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            assert_eq!(verdict(&tap(pointer, 10.0, 300.0), &scene()), Verdict::Turn(-1));
            assert_eq!(verdict(&tap(pointer, 790.0, 12.0), &scene()), Verdict::Turn(1));
        }
        // The zones are the page's, inset by the safe area: 20 % of its width from its edges.
        let inset = Scene {
            page: [50.0, 0.0, 300.0, 600.0],
            ..Scene::default()
        };
        assert_eq!(verdict(&tap(Pointer::Touch, 105.0, 300.0), &inset), Verdict::Turn(-1));
        assert_eq!(
            verdict(&tap(Pointer::Touch, 115.0, 300.0), &inset),
            Verdict::ToggleChrome
        );
        assert_eq!(
            verdict(&tap(Pointer::Touch, 285.0, 300.0), &inset),
            Verdict::ToggleChrome
        );
        assert_eq!(verdict(&tap(Pointer::Touch, 295.0, 300.0), &inset), Verdict::Turn(1));
    }

    #[test]
    fn tap_in_centre_toggles_chrome() {
        for x in [170.0, 400.0, 630.0] {
            assert_eq!(verdict(&tap(Pointer::Touch, x, 300.0), &scene()), Verdict::ToggleChrome);
        }
    }

    /// Rule 3: a mouse press that travels past the 4 pt slop is a drag, never a tap, even when
    /// it comes back to where it went down. Within the slop it's still a click.
    #[test]
    fn tap_after_mouse_travel_is_nothing() {
        let down = down(Pointer::Mouse, 780.0, 590.0);
        let away = up(740.0, 590.0);
        assert_eq!(verdict(&[down, away], &scene()), Verdict::Nothing);
        let out = to(775.0, 590.0);
        let back = up(780.0, 590.0);
        assert_eq!(verdict(&[down, out, back], &scene()), Verdict::Nothing);
        let wobble = to(783.0, 592.0);
        let near = up(782.0, 591.0);
        assert_eq!(verdict(&[down, wobble, near], &scene()), Verdict::Turn(1));
        // Rune's click slop is 4 pt along each axis, not a disc: a (3.5, 3.5) drift is a click.
        let drift = up(783.5, 593.5);
        assert_eq!(verdict(&[down, drift], &scene()), Verdict::Turn(1));
        for [x, y] in [[784.5, 590.0], [780.0, 594.5]] {
            assert_eq!(verdict(&[down, up(x, y)], &scene()), Verdict::Nothing, "{x}, {y}");
        }
    }

    /// A finger has Rune's 8 pt slop: 6 pt of wobble is still a tap, 10 pt is not.
    #[test]
    fn touch_past_slop_is_not_a_tap() {
        let down = down(Pointer::Touch, 10.0, 300.0);
        let wobble = [down, to(16.0, 300.0), up(16.0, 300.0)];
        assert_eq!(verdict(&wobble, &scene()), Verdict::Turn(-1));
        let slid = [down, to(20.0, 300.0), up(12.0, 300.0)];
        assert_eq!(verdict(&slid, &scene()), Verdict::Nothing);
    }

    /// #78: a press and release at the same window point with the window moved between them is a
    /// drag of the window, not a tap. The window's first report and a report of where it already
    /// was aren't moves, a move before the press doesn't count, and the next sequence starts
    /// afresh.
    #[test]
    fn window_moved_cancels_tap() {
        let [down, up] = tap(Pointer::Mouse, 400.0, 12.0);
        let (here, there) = (Input::WindowAt([400.0, 200.0]), Input::WindowAt([700.0, 360.0]));
        assert_eq!(verdict(&[here, down, there, up], &scene()), Verdict::Nothing);
        let again = [here, down, there, up, down, up];
        assert_eq!(verdict(&again, &scene()), Verdict::ToggleChrome);
        assert_eq!(verdict(&[here, there, down, up], &scene()), Verdict::ToggleChrome);
        assert_eq!(
            verdict(&[down, here, up], &scene()),
            Verdict::ToggleChrome,
            "first report"
        );
        assert_eq!(
            verdict(&[here, down, here, up], &scene()),
            Verdict::ToggleChrome,
            "same origin"
        );
    }

    /// A sequence whose release never reached the page (Rune cancelled it, or it was let go off
    /// the page) doesn't stick: the next press starts afresh, so a tap elsewhere means what it
    /// means there.
    #[test]
    fn missed_release_does_not_stick() {
        let [a, _] = tap(Pointer::Touch, 400.0, 300.0);
        let [b, up] = tap(Pointer::Touch, 790.0, 300.0);
        assert_eq!(verdict(&[a, b, up], &scene()), Verdict::Turn(1));
    }

    /// Rule 1: a press on a surface reaches the arbiter as a `Down` only (Rune gives the page
    /// no release), and a release with no sequence under way means nothing.
    #[test]
    fn surface_press_gives_no_verdict() {
        let [down, up] = tap(Pointer::Mouse, 10.0, 20.0);
        assert_eq!(verdict(&[down], &scene()), Verdict::Nothing);
        assert_eq!(verdict(&[up], &scene()), Verdict::Nothing);
        // One release, one verdict.
        let mut arbiter = Arbiter::default();
        arbiter.step(down, &scene());
        assert_eq!(arbiter.step(up, &scene()), Verdict::Turn(-1));
        assert_eq!(arbiter.step(up, &scene()), Verdict::Nothing);
    }

    #[test]
    fn turn_key_ignored_while_surface_holds_keys() {
        let toc = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        assert_eq!(verdict(&[Input::TurnKey(1)], &toc), Verdict::Nothing);
        assert_eq!(verdict(&[Input::TurnKey(-1)], &toc), Verdict::Nothing);
        assert_eq!(verdict(&[Input::TurnKey(1)], &scene()), Verdict::Turn(1));
        assert_eq!(verdict(&[Input::TurnKey(-1)], &scene()), Verdict::Turn(-1));
    }

    /// Rule 4 (a): with text selected, a tap anywhere on the page clears it and does nothing else,
    /// though the selection is gone by the release (Rune clears it on the mouse's press).
    #[test]
    fn selection_clears_before_turn() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        for (x, y) in [(10.0, 300.0), (790.0, 300.0), (400.0, 300.0)] {
            let [down, up] = tap(Pointer::Mouse, x, y);
            let mut arbiter = Arbiter::default();
            assert_eq!(arbiter.step(down, &selected), Verdict::Nothing);
            assert_eq!(arbiter.step(up, &scene()), Verdict::ClearSelection, "a tap at x = {x}");
        }
    }

    /// A finger at `x`, `y` on the strip's drag, at `t`.
    fn drag(x: f32, y: f32, t: f64) -> Input {
        Input::Drag { at: [x, y], t }
    }

    fn lift(x: f32, y: f32, t: f64) -> Input {
        Input::Up { at: [x, y], t }
    }

    /// Every verdict of `inputs`, in order.
    fn verdicts(inputs: &[Input], scene: &Scene) -> Vec<Verdict> {
        let mut arbiter = Arbiter::default();
        inputs.iter().map(|&input| arbiter.step(input, scene)).collect()
    }

    /// A finger from (`x`, 300) along x through `xs`, one 120 Hz frame apart, then lifted where
    /// it last was, `hold` seconds later.
    fn swipe(x: f32, xs: &[f32], hold: f64) -> Vec<Input> {
        let mut inputs = vec![down(Pointer::Touch, x, 300.0)];
        let mut t = 0.0;
        for &x in xs {
            t += 1.0 / 120.0;
            inputs.push(drag(x, 300.0, t));
        }
        inputs.push(lift(*xs.last().unwrap(), 300.0, t + hold));
        inputs
    }

    fn settled(verdicts: &[Verdict]) -> (isize, f32) {
        match verdicts.last() {
            Some(&Verdict::Settle { turn, velocity }) => (turn, velocity),
            other => panic!("no settle: {other:?} in {verdicts:?}"),
        }
    }

    /// Rule 5: a finger the strip's drag hears past the slop, mostly sideways, drags the strip 1:1
    /// from where it left the slop, and its release settles by the commit rule with the finger's
    /// velocity: 40 pt slow turns, a short flick turns, a short slow drag and a drag moving back
    /// as it's let go spring back. Left is forward.
    #[test]
    fn swipe_drags_the_strip_and_settles_by_the_commit_rule() {
        let slow = swipe(400.0, &[390.0, 380.0, 370.0, 360.0, 355.0], 0.1);
        let v = verdicts(&slow, &scene());
        assert_eq!(
            &v[1..3],
            &[Verdict::Strip { offset: 0.0 }, Verdict::Strip { offset: -10.0 }]
        );
        assert_eq!(settled(&v), (1, 0.0), "45 pt, let go at rest");
        let back = swipe(400.0, &[410.0, 420.0, 430.0, 440.0, 445.0], 0.1);
        assert_eq!(settled(&verdicts(&back, &scene())).0, -1, "right is back");

        let flick = swipe(400.0, &[390.0, 385.0, 380.0], 0.0);
        let (turn, v) = settled(&verdicts(&flick, &scene()));
        assert!(turn == 1 && v < -300.0, "a 20 pt flick at {v} pt/s turned {turn}");
        let short = swipe(400.0, &[390.0, 389.0, 388.0, 387.0, 386.0], 0.1);
        assert_eq!(settled(&verdicts(&short, &scene())).0, 0, "14 pt, let go at rest");
        // 150 pt left, then back for the tracker's last 100 ms.
        let mut path = vec![350.0, 300.0, 250.0];
        path.extend((1..=12).map(|k| 250.0 + k as f32 * 2.0));
        let (turn, v) = settled(&verdicts(&swipe(400.0, &path, 0.0), &scene()));
        assert!(turn == 0 && v > 50.0, "126 pt, moving back at {v} pt/s, turned {turn}");
    }

    /// A mostly vertical finger is nothing, however far it goes sideways after the slop: the
    /// decision is made once, as it leaves it.
    #[test]
    fn vertical_drag_ignored() {
        let mut inputs = vec![down(Pointer::Touch, 400.0, 300.0), drag(405.0, 309.0, 0.01)];
        inputs.extend([drag(300.0, 320.0, 0.02), lift(200.0, 320.0, 0.03)]);
        assert!(verdicts(&inputs, &scene()).iter().all(|v| *v == Verdict::Nothing));
    }

    /// At the book's first page a swipe right, and at its last a swipe left, stretches with
    /// resistance (`rubber_band`, less than the finger's travel) and always settles back, however
    /// far or fast. The other way it turns as anywhere.
    #[test]
    fn rubber_band_at_book_ends() {
        let first = Scene {
            at_start: true,
            ..scene()
        };
        let last = Scene {
            at_end: true,
            ..scene()
        };
        let right = swipe(100.0, &[110.0, 200.0, 300.0], 0.0);
        let left = swipe(700.0, &[690.0, 600.0, 500.0], 0.0);
        for (scene, inputs) in [(first, &right), (last, &left)] {
            let v = verdicts(inputs, &scene);
            let Verdict::Strip { offset } = v[v.len() - 2] else {
                panic!("{v:?}")
            };
            assert!(offset.abs() > 10.0 && offset.abs() < 100.0, "{offset} for 190 pt");
            assert_eq!(settled(&v).0, 0, "{v:?}");
        }
        assert_eq!(settled(&verdicts(&left, &first)).0, 1);
        assert_eq!(settled(&verdicts(&right, &last)).0, -1);
    }

    /// Rule 5: a swipe that started in an edge zone is never also a tap there, even where Rune
    /// still counts the release as a press on the page, back near where it went down.
    #[test]
    fn swipe_from_edge_zone_is_never_a_tap() {
        let mut inputs = swipe(790.0, &[780.0, 760.0, 790.0], 0.1);
        inputs.push(lift(790.0, 300.0, 0.2));
        let v = verdicts(&inputs, &scene());
        assert_eq!(settled(&v[..v.len() - 1]).0, 0);
        assert_eq!(v.last(), Some(&Verdict::Nothing), "a tap after the swipe");
    }

    /// Rule 3: a sequence the strip's drag never hears never moves the strip. Rune's long press
    /// takes the rest of the finger's sequence (its moves reach nothing, and the strip's drag
    /// never starts: `long_press_then_drag_selects_not_turns`), and the page's own moves past the
    /// slop are nothing, as a press on a surface's are (rule 1).
    #[test]
    fn long_press_never_swipes() {
        let inputs = [
            down(Pointer::Touch, 400.0, 300.0),
            to(300.0, 300.0),
            to(200.0, 300.0),
            up(200.0, 300.0),
        ];
        assert!(verdicts(&inputs, &scene()).iter().all(|v| *v == Verdict::Nothing));
        // A mouse on the strip's drag is a selection drag, never a swipe.
        let mouse = [
            down(Pointer::Mouse, 400.0, 300.0),
            drag(380.0, 300.0, 0.01),
            lift(300.0, 300.0, 0.02),
        ];
        assert!(verdicts(&mouse, &scene()).iter().all(|v| *v == Verdict::Nothing));
    }

    /// Rule 2: a swipe that's cancelled (the system took the touch) springs back from where it is,
    /// and turns nothing. So does one whose end never came, at the next press.
    #[test]
    fn cancelled_swipe_settles_back() {
        let mut inputs = swipe(400.0, &[380.0, 300.0, 200.0], 0.0);
        inputs.pop();
        inputs.push(Input::Cancel);
        let still = Verdict::Settle { turn: 0, velocity: 0.0 };
        assert_eq!(verdicts(&inputs, &scene()).last(), Some(&still));
        inputs.pop();
        inputs.push(down(Pointer::Touch, 400.0, 300.0));
        assert_eq!(verdicts(&inputs, &scene()).last(), Some(&still));
    }

    /// A finger that lands on a sliding page drags it from where it's drawn as the finger leaves
    /// the slop, with no jump, and its release decides from there.
    #[test]
    fn catching_a_slide_starts_from_its_offset() {
        let mut arbiter = Arbiter::default();
        let sliding = |offset| Scene {
            strip_offset: offset,
            ..scene()
        };
        arbiter.step(down(Pointer::Touch, 400.0, 300.0), &sliding(150.0));
        assert_eq!(
            arbiter.step(drag(390.0, 300.0, 0.01), &sliding(120.0)),
            Verdict::Strip { offset: 120.0 }
        );
        // The slide's offset after the catch is the swipe's own: it no longer moves the strip.
        assert_eq!(
            arbiter.step(drag(370.0, 300.0, 0.02), &sliding(0.0)),
            Verdict::Strip { offset: 100.0 }
        );
    }

    /// A finger that caught a page sliding in and pushes it on the same way settles it there,
    /// however far or fast: a second turn would start beyond the page either side the strip can
    /// slide from. Pulled back, it turns back as anywhere.
    #[test]
    fn pushing_a_caught_slide_on_turns_no_further() {
        let mut arbiter = Arbiter::default();
        let sliding_in = Scene {
            strip_offset: 150.0,
            ..scene()
        };
        let mut inputs = swipe(400.0, &[390.0, 370.0, 350.0, 330.0], 0.0);
        let up = inputs.pop().unwrap();
        for input in inputs {
            arbiter.step(input, &sliding_in);
        }
        let Verdict::Settle { turn, velocity } = arbiter.step(up, &sliding_in) else {
            panic!()
        };
        assert!(turn == 0 && velocity < -300.0, "turned {turn} at {velocity}");
        let back = swipe(400.0, &[410.0, 430.0, 450.0, 470.0], 0.0);
        let v = verdicts(&back, &sliding_in);
        assert_eq!(settled(&v).0, -1);
    }

    /// Past a page either side the drag rubber-bands, mid-book too: a finger that caught a page
    /// 300 pt in and drags it 200 pt further shows the page beyond it only a little.
    #[test]
    fn drag_past_a_page_rubber_bands() {
        let mut arbiter = Arbiter::default();
        let caught = Scene {
            strip_offset: 300.0,
            page: [0.0, 0.0, 390.0, 600.0],
            ..scene()
        };
        arbiter.step(down(Pointer::Touch, 100.0, 300.0), &caught);
        arbiter.step(drag(110.0, 300.0, 0.01), &caught);
        let Verdict::Strip { offset } = arbiter.step(drag(310.0, 300.0, 0.02), &caught) else {
            panic!()
        };
        assert!(offset > 390.0 && offset < 500.0, "{offset}");
    }

    /// Rule 5: with text selected as the finger went down, a sideways drag is nothing: the strip
    /// stays, and nothing turns.
    #[test]
    fn selection_vetoes_swipe() {
        let selected = Scene {
            text_selected: true,
            ..scene()
        };
        let mut arbiter = Arbiter::default();
        let inputs = swipe(400.0, &[380.0, 300.0, 200.0], 0.0);
        arbiter.step(inputs[0], &selected);
        for &input in &inputs[1..] {
            assert_eq!(arbiter.step(input, &scene()), Verdict::Nothing, "{input:?}");
        }
    }

    /// Rule 4 (d) mid-slide: a centre tap toggles the chrome, and leaves the slide alone (it gives
    /// no strip verdict); an edge tap turns.
    #[test]
    fn centre_tap_mid_slide_toggles_chrome() {
        let sliding = Scene {
            strip_offset: 200.0,
            ..scene()
        };
        assert_eq!(
            verdict(&tap(Pointer::Touch, 400.0, 300.0), &sliding),
            Verdict::ToggleChrome
        );
        assert_eq!(verdict(&tap(Pointer::Touch, 790.0, 300.0), &sliding), Verdict::Turn(1));
    }

    /// A swipe that's gone 40 pt sideways turns when it's let go, however slowly: left is forward.
    /// Under 40 pt and slow, it springs back.
    #[test]
    fn commit_on_40pt() {
        assert_eq!(commit(-40.0, 0.0, 0.0), 1);
        assert_eq!(commit(40.0, 10.0, 0.0), -1);
        assert_eq!(commit(-39.0, 0.0, -20.0), 0);
        assert_eq!(commit(39.0, 0.0, 20.0), 0);
    }

    /// A short swipe let go at the flick speed or faster turns its way.
    #[test]
    fn commit_on_flick() {
        assert_eq!(commit(-12.0, 3.0, -300.0), 1);
        assert_eq!(commit(15.0, 0.0, 900.0), -1);
        assert_eq!(commit(-12.0, 3.0, -299.0), 0);
    }

    /// A swipe moving back as it's let go cancels, however far it went; a finger coming to rest
    /// (slower than the dead band) doesn't.
    #[test]
    fn cancel_when_reversing() {
        assert_eq!(commit(-200.0, 0.0, 120.0), 0);
        assert_eq!(commit(200.0, 0.0, -600.0), 0);
        assert_eq!(commit(-200.0, 0.0, 40.0), 1, "within the dead band");
    }

    /// ook-reader's `Turn::of_swipe` tests, ported: they hold with the release at rest. What the
    /// rule adds is the flick and the reversing cancel (above). Its `selected` veto isn't the
    /// commit rule's: a swipe with text selected is never a swipe at all, at the slop
    /// (`selection_vetoes_swipe`).
    #[test]
    fn of_swipe_cases_still_hold() {
        assert_eq!(commit(0.0, 0.0, 0.0), 0);
        assert_eq!(commit(-12.0, 3.0, 0.0), 0, "under 40 pt and slow");
        assert_eq!(commit(-140.0, 220.0, 0.0), 0, "mostly vertical");
        assert_eq!(commit(-140.0, 6.0, 0.0), 1);
        assert_eq!(commit(140.0, -6.0, 0.0), -1);
        assert_eq!(commit(f32::MIN, 0.0, 0.0), 1);
    }
}
