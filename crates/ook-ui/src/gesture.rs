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
//! 6. **Turn keys turn** unless a surface holds the keyboard.
//!
//! Rule 5 (the swipe) and the wheel are slice 5's rows (#137, #138). Both decide a release with
//! [`commit`], the swipe commit rule, here already.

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
    /// The pointer went up on the page, and Rune counted it as a press there.
    Up { at: [f32; 2], t: f64 },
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
}

/// What the reader asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Nothing,
    /// Turn this many pages, forward if positive.
    Turn(isize),
    /// Show or hide the chrome.
    ToggleChrome,
    /// Clear the selection.
    ClearSelection,
}

/// The pointer sequence under way, if any, and what it can still become.
#[derive(Debug, Default)]
pub(crate) struct Arbiter {
    pending: Option<Pending>,
    /// Where the window's content was last reported on screen.
    window: Option<[f32; 2]>,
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
                Verdict::Nothing
            }
            Input::Move { at, .. } => {
                if self.pending.as_ref().is_some_and(|p| !p.within_slop(at)) {
                    self.pending = None;
                }
                Verdict::Nothing
            }
            Input::Up { at, .. } => match self.pending.take() {
                Some(p) if p.within_slop(at) => tap(at, p.selection, scene),
                _ => Verdict::Nothing,
            },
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the swipe's and the trackpad's rows, #137 and #138")
)]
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
    /// commit rule's: a swipe with text selected is never a swipe at all, at the slop (#137).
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
