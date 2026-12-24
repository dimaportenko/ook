//! The gesture arbiter (ADR-0005): the one place that decides what input on the page means to
//! the reader. Rune recognises the raw input (hit-testing, its touch machine, the long press,
//! mouse drag selection, key routing); the page's Rune handlers translate what they hear into an
//! [`Input`], and apply the [`Verdict`] that [`Arbiter::step`] returns. This module never imports
//! `rune`, so every rule is a unit test here.
//!
//! The rules, highest first, and where each one lives:
//!
//! 1. **A surface over the page takes every press on it** (the header, the ToC and its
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
//!    From slice 9 a double tap or double click is a selection too (#217): the second press of
//!    one, by Rune's count, never becomes a tap (see [`Held`]).
//! 4. **A tap goes to the first that applies:** (a) an existing selection, which it clears;
//!    (b) a link region, which it follows (#181); (c) an edge zone, which turns the page that
//!    way; (d) the centre, which means nothing (#198: the header is always shown, so there's
//!    no chrome to toggle; ADR-0005's addendum). Rune hit-tests a link's glyph boxes and
//!    tells the page of a tap on one ([`Input::Link`]), in place of the page's own release: a tap
//!    off them is an edge or centre tap. Every row reads (a) from whether text was selected when
//!    the sequence went down ([`Scene::selection`]). An edge tap's turn (c) waits for Rune's
//!    double-press window first (#217, [`EDGE_TAPS_WAIT`]): it's [`Held`], and fires on the
//!    [`Input::Tick`] at its deadline unless a second press makes it a double tap.
//!    VoiceOver's activation of a link is no tap ([`Input::Activate`], #218): it follows the link
//!    whatever is selected, and never waits. Nor is a right-click or another button's press
//!    ([`Input::OtherButton`]): it drops a held turn, as the menu it opens is a surface.
//! 5. **A swipe beats a tap** (#137). A finger sequence the page strip's drag hears past the
//!    touch slop ([`Input::Drag`]: Rune's `claims_drag_axis` took it), mostly horizontal, with no
//!    text selected when it went down, is a swipe: the strip follows it ([`Verdict::Strip`],
//!    rubber-banded at the book's ends) and its release is never a tap. The release, or a
//!    cancel, settles the strip ([`Verdict::Settle`]) by [`commit`]. A finger held still for
//!    Rune's long press is a selection, and Rune never gives the strip its drag after that (its
//!    touch machine sends the rest of the sequence nowhere): rule 3.
//! 6. **Turn keys turn** unless a surface holds the keyboard, and so do **assistive turns**
//!    ([`Input::A11yTurn`], #220: VoiceOver's "Next page" and "Previous page").
//!
//!    **Wheel and trackpad (macOS, #138)** are rule 6's other rows: a phased two-finger swipe
//!    drags the strip and its release is decided by [`commit`] too; its momentum is nothing; a
//!    mostly vertical one is nothing; a plain wheel adds its sideways deltas up to
//!    [`WHEEL_TURN`] for one turn, then needs [`WHEEL_QUIET`] between events before the next. See
//!    [`Input::Wheel`].

/// Rune's mouse click slop (`CLICK_SLOP`, 4 pt along each axis at `2e4cf2c`,
/// `runtime/input/press_run.rs`): a mouse press that travels further is a drag, never a tap.
/// Change it with Rune's.
const MOUSE_SLOP: f32 = 4.0;
/// Rune's touch slop (`TOUCH_SLOP`, 8 pt in any direction at `2e4cf2c`,
/// `runtime/input/touch_machine.rs`). Change it with Rune's.
const TOUCH_SLOP: f32 = 8.0;
/// How far apart two finger taps' lifts can be and still be a double tap, by Rune's count
/// (`TOUCH_MULTI_TAP_SLOP`, 40 pt in any direction at `4007e61`, `runtime/input/pointer/mod.rs`;
/// `press_run::within_slop`). A mouse's is [`MOUSE_SLOP`] along each axis between the presses.
/// Change it with Rune's.
const TOUCH_MULTI_TAP_SLOP: f32 = 40.0;
/// **The switch for the edge tap's wait (#217, decision 1 on #216).** `true`: an edge tap's turn
/// is [`Held`] for Rune's double-press window, so a double tap or double click in an edge zone
/// selects a word and never turns. `false` is the fallback the walk may pick (#224): an edge tap
/// turns at once, as before slice 9, and a double tap selects a word only in the page's centre
/// (the first tap of one in an edge zone has turned the page, so the second lands on the next
/// page, a new element Rune doesn't count it with). Nothing else reads it: the rows that fire or
/// drop a held turn never see one.
const EDGE_TAPS_WAIT: bool = true;
/// The share of the page's width at either edge where a tap turns the page (ook-reader's turn
/// zones). A tap in the centre between them means nothing (#198).
pub(crate) const EDGE_ZONE: f32 = 0.2;
/// How far a swipe has to go sideways to turn when it's let go (ook-reader's `SWIPE_MIN_PX`).
const SWIPE_MIN: f32 = 40.0;
/// How fast a release has to move sideways, in points per second, to turn however short the
/// swipe was: a flick. A starting value (#135); the walk tunes it.
const FLICK: f32 = 300.0;
/// How fast a release moving back toward where the swipe started, in points per second, cancels
/// it: slower than this is a finger coming to rest. A starting value (#135); the walk tunes it.
const REVERSING: f32 = 50.0;

/// How much sideways wheel travel turns one page (ook-reader's `SWIPE_MIN_PX` too).
const WHEEL_TURN: f32 = 40.0;
/// How long a plain wheel has to be quiet after a turn before the next one: every event inside
/// the window restarts it and adds nothing (ook-reader's debounce).
const WHEEL_QUIET: f64 = 0.160;

use ook_core::Spot;
use rune_motion::{VelocityTracker, rubber_band_clamp};

/// A link region on a page (#181): the page's spot, and the region's index in its
/// `Page::links`, and the Rune element its press lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LinkAt {
    pub spot: Spot,
    pub region: usize,
    pub element: Element,
}

/// The Rune element a link's press lands on, which is what Rune pairs presses by (`PressRun`
/// counts a press only on the same element as the last): a text link's is its paragraph's text,
/// shared with the paragraph's other links and words, and an image link's is its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Element {
    Text { spot: Spot, block: usize },
    Image { spot: Spot, region: usize },
}

/// Whether two presses are on one element as far as the arbiter can tell: a press that was on no
/// link might be on a link's paragraph, so only two links on different elements are told apart.
fn same_element(a: Option<Element>, b: Option<Element>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// What the primary pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pointer {
    Mouse,
    Touch,
}

/// One input on the page, in window points. `t` is when it happened, in seconds, the event's own
/// time from Rune: a finger's on its touch clock, a mouse's and a wheel's on the window clock. Only
/// differences within one sequence are read: a swipe's release velocity (#137) and the wheel's
/// quiet window (#138).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Input {
    /// The primary pointer went down: a pointer sequence starts.
    Down { at: [f32; 2], pointer: Pointer },
    /// Another mouse button went down with no sequence under way (a right-click, a middle
    /// click; #238's review): no page gesture. A right-click is Rune's selection menu (a surface,
    /// rule 1, once open), so it drops a held turn, as a surface opening does, and counts no press:
    /// the menu acts on the page on screen, which a turn fired now would move out from under it.
    OtherButton,
    /// The pointer moved while down.
    Move { at: [f32; 2] },
    /// The pointer went up on the page, and Rune counted it as a press there (no event time: Rune
    /// gives a press none); or the page strip's drag ended (#137), at `t`.
    Up { at: [f32; 2], t: Option<f64> },
    /// A finger lifted at `at`, whatever Rune made of it (#417). It means something only when Rune
    /// told no handler: at `6069225` it takes the finger away while the edit menu is up
    /// ([`Scene::menu`]), so the lift of the tap that closes the menu reaches no element.
    Lift { at: [f32; 2] },
    /// The page strip's drag moved (#137): Rune gave the strip a finger past the touch slop,
    /// mostly sideways (`claims_drag_axis`), or a mouse drag on it.
    Drag { at: [f32; 2], t: f64 },
    /// The page strip's drag was cancelled (#137): the system took the touch, Escape, focus loss,
    /// a surface appearing.
    Cancel,
    /// The primary pointer went up on a link region it went down on, and Rune counted it as a
    /// click or tap on the link (#181): the sequence's release, in place of [`Input::Up`]. Rune
    /// hit-tests the link's glyphs and cancels the click past its own slop.
    Link { region: LinkAt },
    /// A link activated with no pointer sequence (#218): VoiceOver's activation of a text link
    /// or an image link (and a keyboard's, if links ever take focus). Not a tap: rule 4 doesn't
    /// apply, so it follows whatever is selected (a VoiceOver user selects through the rotor),
    /// and never waits. It fires a held tap first, as any other input does, and, as an assistive
    /// turn, follows nothing while a surface holds the keyboard. The adapter tells it from a
    /// tap's [`Input::Link`] by the press having no point (`Tx::press_point`, which a text link's
    /// `on_link` has for a click or a tap since anomalyco/rune#6859).
    Activate { region: LinkAt },
    /// The window's content is at this origin on screen (its top-left, in global points), as
    /// the system reports it. A change from the last report is a window move; the first report
    /// isn't. The system reports a position only once it has moved by its own threshold, so any
    /// change is a real move.
    WindowAt([f32; 2]),
    /// A page-turn key: a page forward (1) or back (-1).
    TurnKey(isize),
    /// An assistive turn (#220): a page forward (1) or back (-1) from the page's "Next page" and
    /// "Previous page" accessibility actions, or a turn button's. Rule 6 as a turn key: it fires a
    /// held tap first, turns unless a surface holds the keyboard, and is no tap (no wait, no
    /// selection rule). The adapter tells it from a key's turn only after the verdict: it moves
    /// the focus to the new page.
    A11yTurn(isize),
    /// A wheel or trackpad delta (macOS, #138), in points, positive moving the content right and
    /// down (the fingers' direction). A trackpad gives phases (`Began`, `Moved`, `Ended`, then
    /// `momentum` events for the coast); a mouse wheel gives only `Moved`, with no `Began` first.
    /// Shift + wheel arrives with its vertical delta already in `dx`.
    Wheel {
        dx: f32,
        dy: f32,
        phase: Phase,
        momentum: bool,
        t: f64,
    },
    /// The frame's clock at `t` (the view's `poll`, while a turn is [`Held`]): a held turn whose
    /// deadline has come fires; one a surface now covers is dropped.
    Tick { t: f64 },
}

/// Where a trackpad gesture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Began,
    Moved,
    /// The fingers lifted.
    Ended,
    /// The system took the gesture away (Rune's `Ended` with `WheelEvent::cancelled`): it ends
    /// as `Ended` does, but a swipe under way springs back and never turns (rule 2).
    Cancelled,
}

/// What the page looks like as the input arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scene {
    /// The page's rect, `[x, y, width, height]` in window points (the safe area's).
    pub page: [f32; 4],
    /// Whether text on the page was selected as the input arrived. A `Down` keeps it for its
    /// sequence: rule 4 (a) for every tap (#217), the link row's (#181) and rule 5's swipe veto
    /// (#137).
    pub selection: bool,
    /// Whether the edit menu was up as the input arrived (#417). A finger's `Down` keeps it: Rune
    /// takes that finger away, so its tap is the [`Input::Lift`]. At the `Lift` it means a menu
    /// that opened since, by the finger's own long press: that one was never a tap.
    pub menu: bool,
    /// Whether a surface over the page (the ToC, the reading settings panel, the scrubber) is open:
    /// it holds the keyboard, and it drops a held turn (#217).
    pub surface_holds_keys: bool,
    /// The folio's button, `[x, y, width, height]` in window points (#362): it's over the page's
    /// bottom gutter, but a press on it is off the page, on another element, as the chrome's.
    pub folio: [f32; 4],
    /// The frame's clock as the input arrives, in seconds: when a press went down or came up,
    /// for Rune's double-press count (Rune gives a press no event time; its count reads its own
    /// clock as the press is dispatched, within the frame).
    pub now: f64,
    /// Rune's double-press interval, in seconds: two presses closer than this, and within its
    /// multi-tap slop, are a double press (`Runtime::double_click_interval`).
    pub double_press: f64,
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
    /// Clear the selection.
    ClearSelection,
    /// Select the word at this point: the second tap of a double tap whose first Rune never
    /// counted ([`Input::Lift`]), so it doesn't select there itself.
    SelectWord([f32; 2]),
    /// Follow a link (#181).
    FollowLink(LinkAt),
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
    /// A wheel the page doesn't take (a vertical one, or one over a surface that holds the
    /// keyboard): Rune lets it go on, and the wheel handler returns `false`. Every other verdict
    /// takes it.
    Declined,
    /// An edge tap's turn is [`Held`] until `t` (the clock's seconds): wake the view then, with
    /// no frame drawn before it, and send an [`Input::Tick`].
    WakeAt(f64),
    /// Turn the held turn's `turn` pages now, then step the same input again: it's judged on its
    /// own, after the turn (#217). `land`: the input can drag the strip (a finger's swipe
    /// starting, a trackpad or a wheel), so the turn lands at once rather than sliding, and the
    /// drag moves the new page from its rest instead of catching the slide and finishing it.
    Fire {
        turn: isize,
        land: bool,
    },
}

/// A press Rune counts towards a double press (#217), whatever it meant to the page: an edge
/// tap, a centre tap, a tap that cleared a selection, the second or third of a run. Rune pairs the
/// next press with it when it comes within its interval and multi-tap slop, and then selects the
/// word (or, from the third, the paragraph) under it: rule 3, a selection, never a tap. Rune counts
/// by pointer:
///
/// - **A mouse** press to press, as each goes down (`press_run::follows`, `pointer/press.rs`, and
///   the selection's own count in `selection_down`): `at` and `t` are the press's, and the next
///   press's `Down` decides it, within [`MOUSE_SLOP`] along each axis.
/// - **A finger** lift to lift: Rune counts a touch tap as it lifts (`commit_touch_tap`), so `at`
///   and `t` are the release's, and the next tap's release decides it, within
///   [`TOUCH_MULTI_TAP_SLOP`].
///
/// A press off the page (the chrome, a surface) is on another element, which Rune doesn't pair a
/// page press with: it forgets the run. Rune also pairs only presses on the same element, which
/// the arbiter can't see (a word, then the margin beside it): there it may take a pair Rune
/// doesn't make.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    at: [f32; 2],
    pointer: Pointer,
    t: f64,
    /// The element of the link the press was on, once the arbiter has heard it ([`Input::Link`]):
    /// Rune pairs only presses on the same element, so links on different elements tapped quickly
    /// are no double press (#236's review). A mouse's press is stamped at its `Down`, before the
    /// link is known, and gets it at its `Link`.
    link: Option<Element>,
    /// Rune didn't count it: it was an [`Input::Lift`]. The arbiter pairs the next tap with it.
    uncounted: bool,
}

impl Press {
    /// Whether a press of `pointer` at `at`, at `now`, carries on Rune's run from this one, with
    /// Rune's double-press `interval`.
    fn paired_by(&self, pointer: Pointer, [x, y]: [f32; 2], now: f64, interval: f64) -> bool {
        let (dx, dy) = (x - self.at[0], y - self.at[1]);
        let near = match pointer {
            Pointer::Mouse => dx.abs() <= MOUSE_SLOP && dy.abs() <= MOUSE_SLOP,
            Pointer::Touch => dx.hypot(dy) <= TOUCH_MULTI_TAP_SLOP,
        };
        pointer == self.pointer && now - self.t <= interval && near
    }
}

/// An edge tap's turn, waiting out Rune's double-press window from its [`Press`] (#217), so a
/// double tap is a selection and never also a turn. A press that pairs with it drops it. Before it
/// fires, a press on the page that doesn't pair (a mouse's at its `Down`, a finger's at its
/// release), a swipe starting, a link tapped, a turn key, or a sideways wheel fires it first
/// ([`Verdict::Fire`]), then is judged on its own. A surface opening, or Close, drops it. A mouse
/// press off the page (the chrome) leaves it to those, and a window move leaves it alone: the tap
/// was whole before the window moved (rule 2 is about the sequence under way).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    turn: isize,
    /// The end of Rune's window.
    deadline: f64,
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
    /// The trackpad swipe under way, or coasting (#138).
    trackpad: Option<Trackpad>,
    /// The plain wheel's sum and quiet window (#138).
    wheel: Wheel,
    /// An edge tap's turn waiting for Rune's double-press window (#217).
    held: Option<Held>,
    /// The last press Rune counts towards a double press (#217).
    last: Option<Press>,
}

/// A trackpad swipe (#138): from `Began` to `Ended`, then its coast.
#[derive(Debug)]
struct Trackpad {
    /// The fingers' travel so far, in points.
    travel: [f32; 2],
    /// What it is once it's gone [`TOUCH_SLOP`]: decided once and never revisited.
    axis: Option<Axis>,
    /// Where the strip drew the page on screen, and how far the fingers had travelled along x,
    /// when it was decided: the strip follows from there, as a finger's swipe does, so a swipe
    /// whose first deltas are small never jumps the page.
    caught: f32,
    origin: f32,
    /// The travel along x at the events' times, for the release velocity.
    tracker: VelocityTracker<f32>,
    /// The fingers have lifted: what still arrives is momentum.
    lifted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    /// Mostly sideways: it drags the strip.
    Horizontal,
    /// Mostly vertical: nothing, the whole gesture and its coast.
    Vertical,
}

impl Trackpad {
    /// Where the strip draws the page on screen with the fingers having travelled `x`.
    fn offset(&self, x: f32, scene: &Scene) -> f32 {
        banded(self.caught + (x - self.origin), scene)
    }
}

/// The plain wheel's state: what its deltas have added up to, and when it last spoke.
#[derive(Debug, Default)]
struct Wheel {
    sum: f32,
    last: Option<f64>,
    /// A turn fired and the wheel hasn't been quiet since.
    spent: bool,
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

/// The way a tap at `x` turns the page: back (-1), forward (1), or not (0, the centre).
fn edge(x: f32, scene: &Scene) -> isize {
    let [left, _, width, _] = scene.page;
    if x < left + width * EDGE_ZONE {
        -1
    } else if x > left + width * (1.0 - EDGE_ZONE) {
        1
    } else {
        0
    }
}

/// A sequence still within its slop, so still a tap if it lifts now.
#[derive(Debug)]
struct Pending {
    from: [f32; 2],
    pointer: Pointer,
    /// When it went down (the frame's clock): a mouse's double-press window runs from here.
    down: f64,
    /// Whether text was selected when the sequence started, for rule 4 (a): Rune clears the
    /// selection on the mouse's press, before the release asks what the tap means.
    selection: bool,
    /// A mouse press that carries on Rune's run from the last ([`Press`]): Rune decides it as it
    /// goes down. A finger's is decided at its release.
    paired: bool,
    /// The element of the link the run's last press was on, as this press went down: a mouse's `paired` is
    /// decided at its `Down`, before it knows its own link, and holds only on that same link.
    run_link: Option<Element>,
    /// The edit menu was up as this finger went down ([`Scene::menu`]).
    menu: bool,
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
        let verdict = self.judge(input, scene);
        // The page under the run changed (a turn, a jump): the next press is on another element,
        // which Rune doesn't pair with the last (`Press`). A followed link moves the page only if
        // it jumps, which the adapter reports ([`Arbiter::page_moved`], #227).
        let moved = match verdict {
            Verdict::Turn(_) | Verdict::Fire { .. } => true,
            Verdict::Settle { turn, .. } => turn != 0,
            _ => false,
        };
        if moved {
            self.last = None;
        }
        verdict
    }

    /// A followed link jumped: the page under Rune's double-press run changed, so the next press
    /// pairs with nothing. A link that opens outside the book leaves the page, and the run, in
    /// place: Rune pairs the second tap of a double tap there (#227).
    pub(crate) fn page_moved(&mut self) {
        self.last = None;
    }

    /// [`Arbiter::step`]'s verdict, before it forgets Rune's run.
    fn judge(&mut self, input: Input, scene: &Scene) -> Verdict {
        // A surface opened over the page (the ToC, the panel): the reader went on to it, and the
        // tap that was waiting is let go, whatever comes next (#217).
        if scene.surface_holds_keys {
            self.held = None;
        }
        match input {
            Input::Down { at, pointer, .. } => {
                let inside = |[left, top, width, height]: [f32; 4]| {
                    width > 0.0 && at[0] >= left && at[0] <= left + width && at[1] >= top && at[1] <= top + height
                };
                // The folio's button is over the page's bottom gutter (#362), but it's another
                // element: a click on it never fires a held turn, which its scrubber then drops.
                let on_page = inside(scene.page) && !inside(scene.folio);
                let mut paired = false;
                let run_link = self.last.and_then(|last| last.link);
                if !on_page {
                    // Another element (the chrome, a surface): Rune pairs nothing with it, and a held
                    // turn is left to the surface's drop, Close's or its deadline.
                    self.last = None;
                } else if pointer == Pointer::Mouse {
                    // Rune decides a double click as its second press goes down (`Press`): this
                    // one either pairs with the last, as a selection (rule 3), or fires a held turn
                    // first. A finger's is decided at its release, so a swipe or a long press can
                    // still start.
                    paired = self
                        .last
                        .is_some_and(|last| last.paired_by(pointer, at, scene.now, scene.double_press));
                    if let Some(held) = self.held.take()
                        && !paired
                    {
                        return Verdict::Fire {
                            turn: held.turn,
                            land: false,
                        };
                    }
                    self.last = Some(Press {
                        at,
                        pointer,
                        t: scene.now,
                        link: None,
                        uncounted: false,
                    });
                }
                self.pending = Some(Pending {
                    from: at,
                    pointer,
                    down: scene.now,
                    selection: scene.selection,
                    paired,
                    run_link,
                    menu: scene.menu && pointer == Pointer::Touch,
                });
                self.finger = (pointer == Pointer::Touch).then_some(Finger {
                    from: at,
                    selected: scene.selection,
                });
                // A swipe whose end never arrived lets go of the strip.
                match self.swipe.take() {
                    Some(_) => Verdict::Settle { turn: 0, velocity: 0.0 },
                    None => Verdict::Nothing,
                }
            }
            // Rune never hears a button that joins a sequence under way, so none is.
            Input::OtherButton => {
                self.held = None;
                self.last = None;
                Verdict::Nothing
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
                    if let Some(t) = t {
                        swipe.tracker.add(t, at[0]);
                    }
                    let velocity = swipe.tracker.velocity();
                    let (dx, dy) = (at[0] - swipe.from[0], at[1] - swipe.from[1]);
                    return release(dx, dy, velocity, swipe.offset(at[0], scene), scene);
                }
                let uncounted = self.last.is_some_and(|last| last.uncounted);
                match self.pending.take() {
                    Some(p) if p.within_slop(at) => match self.counted(&p, at, None, scene) {
                        Ok(true) if uncounted => Verdict::SelectWord(at),
                        Ok(paired) => self.tap(at, &p, paired, scene),
                        Err(fire) => {
                            // Judged again once the held turn has fired: still this tap.
                            self.pending = Some(p);
                            fire
                        }
                    },
                    _ => Verdict::Nothing,
                }
            }
            // Rule 4 (a) for a finger Rune took away: it clears the selection wherever it is, and
            // does nothing else. In the page's centre it can still be the first of a double tap; in
            // an edge zone the next tap is one of its own.
            Input::Lift { at } => {
                let tap = |p: &mut Pending| p.menu && !scene.menu && p.within_slop(at);
                if self.pending.take_if(tap).is_none() {
                    return Verdict::Nothing;
                }
                self.finger = None;
                self.last = (edge(at[0], scene) == 0).then_some(Press {
                    at,
                    pointer: Pointer::Touch,
                    t: scene.now,
                    link: None,
                    uncounted: true,
                });
                Verdict::ClearSelection
            }
            Input::Drag { at, t } => {
                if let Some(finger) = self.finger.take_if(|f| {
                    let (dx, dy) = (at[0] - f.from[0], at[1] - f.from[1]);
                    dx.hypot(dy) > TOUCH_SLOP
                }) {
                    let (dx, dy) = (at[0] - finger.from[0], at[1] - finger.from[1]);
                    if !finger.selected && dx.abs() > dy.abs() {
                        // A swipe starting while a tap waits: the tap's turn first, landed, and
                        // this drag again, which then moves the new page from its rest (#217).
                        if let Some(held) = self.held.take() {
                            self.finger = Some(finger);
                            return Verdict::Fire {
                                turn: held.turn,
                                land: true,
                            };
                        }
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
            // Rule 4 (a) then (b): a tap on a link clears a selection that was there when it went
            // down, else follows the link. A sequence that's no longer a tap (cancelled, the window
            // moved, a swipe) follows nothing.
            Input::Link { region } => {
                let Some(p) = self.pending.take() else {
                    self.finger = None;
                    return Verdict::Nothing;
                };
                // A link's tap pairs with no tap Rune didn't count (#417): it follows.
                self.last = self.last.filter(|last| !last.uncounted);
                // A link's tap is a tap too: Rune counts it, and the second of a double press
                // selects there rather than follows; one that doesn't pair fires a held turn first.
                let paired = match self.counted(&p, p.from, Some(region.element), scene) {
                    Ok(paired) => paired,
                    Err(fire) => {
                        self.pending = Some(p);
                        return fire;
                    }
                };
                self.finger = None;
                if p.selection {
                    Verdict::ClearSelection
                } else if paired {
                    Verdict::Nothing
                } else {
                    Verdict::FollowLink(region)
                }
            }
            Input::Cancel => {
                (self.pending, self.finger) = (None, None);
                match self.swipe.take() {
                    Some(_) => Verdict::Settle { turn: 0, velocity: 0.0 },
                    None => Verdict::Nothing,
                }
            }
            // Not a tap (#218): it follows whatever is selected, and never waits. A held tap's turn
            // goes first, as for a tap on a link that doesn't pair; under a surface, nothing, as
            // for an assistive turn (the surface holds the keys).
            Input::Activate { .. } if let Some(held) = self.held.take() => Verdict::Fire {
                turn: held.turn,
                land: false,
            },
            Input::Activate { region } if !scene.surface_holds_keys => Verdict::FollowLink(region),
            Input::Activate { .. } => Verdict::Nothing,
            Input::WindowAt(origin) => {
                if self.window.replace(origin).is_some_and(|was| was != origin) {
                    self.pending = None;
                }
                Verdict::Nothing
            }
            // A turn key or an assistive turn while a tap waits: the tap's turn first (a surface
            // open has dropped it).
            Input::TurnKey(_) | Input::A11yTurn(_) if let Some(held) = self.held.take() => Verdict::Fire {
                turn: held.turn,
                land: false,
            },
            Input::TurnKey(delta) | Input::A11yTurn(delta) if !scene.surface_holds_keys => Verdict::Turn(delta),
            Input::TurnKey(_) | Input::A11yTurn(_) => Verdict::Nothing,
            // A sideways wheel or trackpad while a tap waits: the tap's turn first, landed, as the
            // swipe may drag the strip (a vertical one or a coast isn't a turn, and leaves it).
            Input::Wheel { dx, dy, momentum, .. } if !momentum && dx.abs() > dy.abs() && self.held.is_some() => {
                let held = self.held.take().expect("held");
                Verdict::Fire {
                    turn: held.turn,
                    land: true,
                }
            }
            Input::Wheel {
                dx,
                dy,
                phase,
                momentum,
                t,
            } => self.wheel(dx, dy, phase, momentum, t, scene),
            Input::Tick { t } => match self.held.take_if(|held| t >= held.deadline) {
                Some(held) => Verdict::Turn(held.turn),
                None => Verdict::Nothing,
            },
        }
    }

    /// Whether a turn is [`Held`], waiting for Rune's double-press window.
    pub(crate) fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// A tap `p` released at `at`, as Rune counts it (`Press`): whether it pairs with the last
    /// press (a mouse's was decided at its `Down`; a finger's is decided here, and its release is
    /// the run's last press from now). A held turn it doesn't pair with fires first: `Err`, and the
    /// tap is stepped again. One it pairs with is dropped.
    fn counted(&mut self, p: &Pending, at: [f32; 2], link: Option<Element>, scene: &Scene) -> Result<bool, Verdict> {
        let paired = match p.pointer {
            Pointer::Mouse => p.paired && same_element(p.run_link, link),
            Pointer::Touch => self.last.is_some_and(|last| {
                same_element(last.link, link) && last.paired_by(Pointer::Touch, at, scene.now, scene.double_press)
            }),
        };
        if let Some(held) = self.held.take()
            && !paired
        {
            return Err(Verdict::Fire {
                turn: held.turn,
                land: false,
            });
        }
        if p.pointer == Pointer::Touch {
            self.last = Some(Press {
                at,
                pointer: Pointer::Touch,
                t: scene.now,
                link,
                uncounted: false,
            });
        } else if let Some(last) = &mut self.last {
            // The mouse's press, stamped at its `Down`, is on this link.
            last.link = link;
        }
        Ok(paired)
    }

    /// Rule 4: what a tap `p`, released at `at`, means, with no turn held. `paired`: it carries on
    /// Rune's run from the last press, so Rune selects under it (rule 3): it never turns.
    fn tap(&mut self, released: [f32; 2], p: &Pending, paired: bool, scene: &Scene) -> Verdict {
        if p.selection {
            return Verdict::ClearSelection;
        }
        // The centre (#198): the header is always shown, so there's nothing to toggle.
        let turn = edge(released[0], scene);
        if paired || turn == 0 {
            return Verdict::Nothing;
        }
        // Rule 4 (c): the turn waits out Rune's window, from where Rune counts it (`Held`).
        let deadline = match p.pointer {
            Pointer::Mouse => p.down + scene.double_press,
            Pointer::Touch => scene.now + scene.double_press,
        };
        // A click held down past the window can't pair with a second one: no wait.
        if !EDGE_TAPS_WAIT || deadline <= scene.now {
            return Verdict::Turn(turn);
        }
        self.held = Some(Held { turn, deadline });
        Verdict::WakeAt(deadline)
    }
    /// Rule 6, wheel and trackpad. `Declined` is a delta that isn't the page's; every other
    /// verdict takes it (the adapter returns `true`, which also keeps a phased gesture's coast).
    fn wheel(&mut self, dx: f32, dy: f32, phase: Phase, momentum: bool, t: f64, scene: &Scene) -> Verdict {
        let swiping = self.trackpad.as_ref().is_some_and(|pad| !pad.lifted);
        // A surface that holds the keyboard (the ToC) takes the wheel too, unless a swipe is
        // already under way: that one's release must still come.
        if scene.surface_holds_keys && !swiping {
            // A plain wheel's roll a surface took (the scrubber's scrim hides on it, #362): the
            // roll is spent, so what's left of it once the surface has gone turns nothing until
            // the wheel's been quiet, as after a turn.
            if phase == Phase::Moved && !momentum {
                self.wheel = Wheel {
                    sum: 0.0,
                    last: Some(t),
                    spent: true,
                };
            }
            return Verdict::Declined;
        }
        // The coast after the fingers lifted is nothing, whatever it carries. Whether it's ours
        // (a horizontal swipe's) says whether Rune keeps it from scrolling. So is the coast of a
        // swipe the page never heard (a surface took it, then went as it ended: the scrubber's
        // scrim, #362): never a plain wheel's roll.
        if momentum {
            let vertical = match &self.trackpad {
                Some(pad) => pad.axis == Some(Axis::Vertical),
                None => dx.abs() <= dy.abs(),
            };
            return if vertical { Verdict::Declined } else { Verdict::Nothing };
        }
        if phase == Phase::Began {
            let unfinished = self
                .trackpad
                .take()
                .filter(|pad| !pad.lifted && pad.axis == Some(Axis::Horizontal));
            self.trackpad = Some(Trackpad {
                travel: [0.0; 2],
                axis: None,
                caught: 0.0,
                origin: 0.0,
                tracker: VelocityTracker::new(),
                lifted: false,
            });
            // A swipe whose `Ended` never came (Rune sends none when the pointer left the window)
            // lets go of the strip where it is; this `Began` is that release.
            if unfinished.is_some() {
                return Verdict::Settle { turn: 0, velocity: 0.0 };
            }
        }
        // A delta with a swipe under way (its `Began` is how a trackpad's is told from a wheel).
        let Some(pad) = self.trackpad.as_mut().filter(|pad| !pad.lifted) else {
            return self.plain_wheel(dx, dy, t);
        };
        pad.travel[0] += dx;
        pad.travel[1] += dy;
        let [x, y] = pad.travel;
        if pad.axis.is_none() && x.hypot(y) >= TOUCH_SLOP {
            pad.axis = Some(if x.abs() > y.abs() {
                Axis::Horizontal
            } else {
                Axis::Vertical
            });
            (pad.caught, pad.origin) = (scene.strip_offset, x);
        }
        let ended = matches!(phase, Phase::Ended | Phase::Cancelled);
        match pad.axis {
            Some(Axis::Vertical) => {
                pad.lifted = ended;
                Verdict::Declined
            }
            None => {
                // Still under the slop: ours until it says what it is, but nothing yet. A swipe
                // that lifts here is too short to be anything, and its coast is nothing too.
                pad.lifted = ended;
                Verdict::Nothing
            }
            Some(Axis::Horizontal) => {
                pad.tracker.add(t, x);
                let offset = pad.offset(x, scene);
                if !ended {
                    return Verdict::Strip { offset };
                }
                pad.lifted = true;
                // The system took it away: it springs back from where it is, as a cancelled
                // finger does (rule 2).
                if phase == Phase::Cancelled {
                    return Verdict::Settle { turn: 0, velocity: 0.0 };
                }
                release(x, y, pad.tracker.velocity(), offset, scene)
            }
        }
    }

    /// An unphased wheel: its horizontal deltas add up to [`WHEEL_TURN`] for one turn, and then
    /// the wheel has to be quiet for [`WHEEL_QUIET`], measured between events' times (no timer),
    /// before the next. Any event inside the window restarts it and adds nothing.
    fn plain_wheel(&mut self, dx: f32, dy: f32, t: f64) -> Verdict {
        // A wheel after a swipe's coast is the wheel's own.
        self.trackpad = None;
        if dx.abs() <= dy.abs() {
            return Verdict::Declined;
        }
        let wheel = &mut self.wheel;
        if wheel.last.is_none_or(|last| t - last >= WHEEL_QUIET) {
            *wheel = Wheel::default();
        }
        wheel.last = Some(t);
        if wheel.spent {
            return Verdict::Nothing;
        }
        wheel.sum += dx;
        if wheel.sum.abs() < WHEEL_TURN {
            return Verdict::Nothing;
        }
        wheel.spent = true;
        // Content moving left (negative) is forward, as for a swipe.
        Verdict::Turn(if wheel.sum < 0.0 { 1 } else { -1 })
    }
}

/// What letting go of a swipe means, after the fingers travelled `dx`, `dy` and left the strip at
/// `offset`, moving at `velocity`: [`commit`], less a turn the book or the strip can't take.
fn release(dx: f32, dy: f32, velocity: f32, offset: f32, scene: &Scene) -> Verdict {
    // Whether the strip can slide a turn of `turn` from where the fingers left it without the
    // one-page clamp.
    let width = scene.page[2];
    let slides = |turn: isize| (offset + turn as f32 * width).abs() <= width;
    let turn = match commit(dx, dy, velocity) {
        1 if scene.at_end => 0,
        -1 if scene.at_start => 0,
        // A turn the strip can't take without jumping: fingers that caught a page sliding in and
        // pushed it on the same way. It finishes the turn it caught (iOS pages decide from where
        // the page is), not a second one the one-page clamp would jump into.
        turn if !slides(turn) => 0,
        turn => turn,
    };
    Verdict::Settle { turn, velocity }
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
    use super::{Arbiter, Input, LinkAt, Phase, Pointer, Scene, Verdict, commit};
    use ook_core::Spot;

    /// An 800 × 600 page at the window's origin: the edge zones are its outer 160 pt. At clock 0,
    /// with Rune's default double-press interval, 0.5 s.
    fn scene() -> Scene {
        Scene {
            page: [0.0, 0.0, 800.0, 600.0],
            double_press: 0.5,
            ..Scene::default()
        }
    }

    /// The verdict of the last of `inputs`, after the others. Every other one gives nothing. A
    /// held edge tap's is the turn at its deadline (`edge_tap_waits_for_the_double_tap_window`).
    fn verdict(inputs: &[Input], scene: &Scene) -> Verdict {
        let mut arbiter = Arbiter::default();
        let (last, before) = inputs.split_last().expect("an input");
        for &input in before {
            assert_eq!(arbiter.step(input, scene), Verdict::Nothing, "{input:?}");
        }
        match arbiter.step(*last, scene) {
            Verdict::WakeAt(t) => arbiter.step(Input::Tick { t }, scene),
            verdict => verdict,
        }
    }

    /// Every verdict `input` gives at `now`, a held turn [`Verdict::Fire`]d first and the input
    /// stepped again, as the page's adapter does.
    fn at(arbiter: &mut Arbiter, input: Input, now: f64, scene: &Scene) -> Vec<Verdict> {
        let scene = Scene { now, ..*scene };
        let mut got = vec![arbiter.step(input, &scene)];
        if let Some(Verdict::Fire { .. }) = got.last() {
            got.push(arbiter.step(input, &scene));
        }
        got
    }

    fn tap(pointer: Pointer, x: f32, y: f32) -> [Input; 2] {
        [down(pointer, x, y), up(x, y)]
    }

    fn down(pointer: Pointer, x: f32, y: f32) -> Input {
        Input::Down { at: [x, y], pointer }
    }

    fn to(x: f32, y: f32) -> Input {
        Input::Move { at: [x, y] }
    }

    fn up(x: f32, y: f32) -> Input {
        Input::Up { at: [x, y], t: None }
    }

    fn wheel(dx: f32, dy: f32, phase: Phase, momentum: bool, t: f64) -> Input {
        Input::Wheel {
            dx,
            dy,
            phase,
            momentum,
            t,
        }
    }

    /// A plain wheel's roll that a surface took (the scrubber's scrim hides on it, #362) is spent:
    /// what's left of it once the surface has gone turns nothing until 160 ms of quiet, and then
    /// the wheel turns again.
    #[test]
    fn a_roll_a_surface_took_is_spent() {
        let m = |dx: f32, t: f64| wheel(dx, 0.0, Phase::Moved, false, t);
        let shown = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        let mut arbiter = Arbiter::default();
        assert_eq!(arbiter.step(m(-30.0, 0.0), &shown), Verdict::Declined);
        let got: Vec<Verdict> = [m(-30.0, 0.05), m(-30.0, 0.1), m(-60.0, 0.2), m(-50.0, 0.4)]
            .into_iter()
            .map(|input| arbiter.step(input, &scene()))
            .collect();
        assert_eq!(
            got,
            [Verdict::Nothing, Verdict::Nothing, Verdict::Nothing, Verdict::Turn(1)]
        );
    }

    /// The coast of a trackpad swipe the page never heard (a surface took it and went as it ended:
    /// the scrubber's scrim, #362) is nothing, never a plain wheel's roll.
    #[test]
    fn a_coast_with_no_swipe_heard_is_nothing() {
        let coast = |t: f64| wheel(-60.0, 0.0, Phase::Moved, true, t);
        let got = verdicts(&[coast(0.0), coast(0.01), coast(0.02)], &scene());
        assert_eq!(got, [Verdict::Nothing; 3]);
        let up = verdicts(&[wheel(0.0, -60.0, Phase::Moved, true, 0.0)], &scene());
        assert_eq!(up, [Verdict::Declined], "a vertical coast goes on");
    }

    /// An unphased wheel: 40 pt of sideways travel in several deltas is one turn (left is
    /// forward, as for a swipe); what comes within 160 ms of the last event adds nothing and
    /// restarts the window, however long it goes on; after 160 ms of quiet the next 40 pt turns.
    #[test]
    fn wheel_accumulates_and_debounces() {
        let m = |dx: f32, t: f64| wheel(dx, 0.0, Phase::Moved, false, t);
        let got = verdicts(
            &[
                m(-15.0, 0.0),
                m(-15.0, 0.01),
                m(-15.0, 0.02), // 45: turn forward
                m(-60.0, 0.05), // inside the window: nothing, and restarts it
                m(-60.0, 0.15), // 130 ms after the last: still inside
                m(-60.0, 0.29), // 140 ms after the last
                m(-60.0, 0.40), // 110 ms after the last: nothing, still the same window
                m(-30.0, 0.57), // 170 ms of quiet: the window is over, but 30 pt isn't 40
                m(-10.0, 0.58), // 40: forward again
                m(25.0, 0.85),  // quiet again, then the other way: 25
                m(20.0, 0.86),  // 45: back
            ],
            &scene(),
        );
        let nothing = Verdict::Nothing;
        let turn = Verdict::Turn;
        assert_eq!(
            got,
            [
                nothing,
                nothing,
                turn(1),
                nothing,
                nothing,
                nothing,
                nothing,
                nothing,
                turn(1),
                nothing,
                turn(-1)
            ]
        );
        // The quiet is measured between events, not from the turn: 159 ms isn't enough (and
        // restarts the window), 161 ms is.
        let edge = verdicts(&[m(-40.0, 1.0), m(-40.0, 1.159), m(-40.0, 1.320)], &scene());
        assert_eq!(edge, [turn(1), nothing, turn(1)]);
    }

    /// A trackpad's coast after the fingers lift is nothing, however far or long it goes: one
    /// swipe is one turn. The page still takes it (the coast stays ours).
    #[test]
    fn trackpad_momentum_ignored() {
        let mut inputs = vec![
            wheel(-5.0, 0.0, Phase::Began, false, 0.0),
            wheel(-20.0, 0.0, Phase::Moved, false, 0.016),
            wheel(-20.0, 0.0, Phase::Moved, false, 0.032),
            wheel(0.0, 0.0, Phase::Ended, false, 0.033),
            wheel(-80.0, 0.0, Phase::Began, true, 0.05),
        ];
        for k in 0..30 {
            inputs.push(wheel(-60.0, 0.0, Phase::Moved, true, 0.06 + 0.016 * k as f64));
        }
        inputs.push(wheel(0.0, 0.0, Phase::Ended, true, 1.0));
        let got = verdicts(&inputs, &scene());
        assert_eq!(got[0], Verdict::Nothing, "under the slop");
        // It follows from where it decided (the first 25 pt were under the slop and count for
        // the release only).
        assert_eq!(got[1], Verdict::Strip { offset: 0.0 });
        assert_eq!(got[2], Verdict::Strip { offset: -20.0 });
        assert!(matches!(got[3], Verdict::Settle { turn: 1, .. }), "{:?}", got[3]);
        assert!(got[4..].iter().all(|v| *v == Verdict::Nothing), "{got:?}");
        // A wheel after a coast is the wheel's own again.
        let mut arbiter = Arbiter::default();
        for input in &inputs {
            arbiter.step(*input, &scene());
        }
        let after = wheel(-50.0, 0.0, Phase::Moved, false, 2.0);
        assert_eq!(arbiter.step(after, &scene()), Verdict::Turn(1));
    }

    /// A vertical wheel (or a diagonal one that's mostly vertical) is nothing and isn't taken, and
    /// doesn't restart a sideways wheel's quiet window or add to its sum.
    #[test]
    fn vertical_wheel_ignored() {
        let m = |dx: f32, dy: f32, t: f64| wheel(dx, dy, Phase::Moved, false, t);
        let got = verdicts(
            &[
                m(0.0, -50.0, 0.0),
                m(-30.0, 40.0, 0.01),
                m(-30.0, 0.0, 0.02),
                m(0.0, -50.0, 0.1),
                m(-10.0, 0.0, 0.11),
            ],
            &scene(),
        );
        let (no, nothing) = (Verdict::Declined, Verdict::Nothing);
        assert_eq!(got, [no, no, nothing, no, Verdict::Turn(1)]);
    }

    /// A trackpad swipe that's mostly vertical over its first 8 pt is nothing for the rest of the
    /// gesture, however sideways it turns later, and its coast: all of it declined.
    #[test]
    fn trackpad_vertical_gesture_ignored() {
        let got = verdicts(
            &[
                wheel(1.0, -6.0, Phase::Began, false, 0.0),
                wheel(2.0, -6.0, Phase::Moved, false, 0.016), // 12 pt travelled, 3 sideways
                wheel(-90.0, -1.0, Phase::Moved, false, 0.032),
                wheel(0.0, 0.0, Phase::Ended, false, 0.033),
                wheel(-50.0, 0.0, Phase::Moved, true, 0.05),
            ],
            &scene(),
        );
        assert_eq!(got[0], Verdict::Nothing, "under the slop");
        assert!(got[1..].iter().all(|v| *v == Verdict::Declined), "{got:?}");
    }

    /// A phased swipe that's under 40 pt and slow springs back (the commit rule's `commit_on_40pt`,
    /// through the trackpad), and one that's let go moving back does too, however far.
    #[test]
    fn trackpad_short_slow_swipe_cancels() {
        let ended = |dx| {
            verdicts(
                &[
                    wheel(dx, 0.0, Phase::Began, false, 0.0),
                    wheel(dx, 0.0, Phase::Moved, false, 0.05),
                    wheel(0.0, 0.0, Phase::Ended, false, 0.3),
                ],
                &scene(),
            )[2]
        };
        assert_eq!(ended(-15.0), Verdict::Settle { turn: 0, velocity: 0.0 });
        assert_eq!(ended(-21.0), Verdict::Settle { turn: 1, velocity: 0.0 }, "42 pt, slow");
        // Dragged left, then back right fast, then let go: cancelled.
        let back = verdicts(
            &[
                wheel(-60.0, 0.0, Phase::Began, false, 0.0),
                wheel(30.0, 0.0, Phase::Moved, false, 0.016),
                wheel(30.0, 0.0, Phase::Moved, false, 0.032),
                wheel(0.0, 0.0, Phase::Ended, false, 0.033),
            ],
            &scene(),
        );
        assert!(
            matches!(back[3], Verdict::Settle { turn: 0, velocity } if velocity > 0.0),
            "{back:?}"
        );
    }

    /// A swipe the system takes away (Rune's `Ended` with `cancelled`) springs back from where it
    /// is and turns nothing, however far and fast it went (rule 2); its coast is nothing too.
    #[test]
    fn cancelled_trackpad_swipe_springs_back() {
        let got = verdicts(
            &[
                wheel(-60.0, 0.0, Phase::Began, false, 0.0),
                wheel(-60.0, 0.0, Phase::Moved, false, 0.016),
                wheel(0.0, 0.0, Phase::Cancelled, false, 0.017),
                wheel(-40.0, 0.0, Phase::Moved, true, 0.03),
            ],
            &scene(),
        );
        assert_eq!(got[2], Verdict::Settle { turn: 0, velocity: 0.0 }, "{got:?}");
        assert_eq!(got[3], Verdict::Nothing, "{got:?}");
    }

    /// A fast flick that's short turns, and carries its speed into the spring.
    #[test]
    fn trackpad_flick_turns() {
        let got = verdicts(
            &[
                wheel(-6.0, 0.0, Phase::Began, false, 0.0),
                wheel(-6.0, 0.0, Phase::Moved, false, 0.016),
                wheel(-6.0, 0.0, Phase::Moved, false, 0.032),
                wheel(0.0, 0.0, Phase::Ended, false, 0.033),
            ],
            &scene(),
        );
        assert!(
            matches!(got[3], Verdict::Settle { turn: 1, velocity } if velocity < -300.0),
            "{got:?}"
        );
    }

    /// At the book's last page a swipe left, and at its first one right, follows the fingers
    /// through the rubber band and always settles back, flicked or not; the other way it moves
    /// 1:1 and turns.
    #[test]
    fn trackpad_at_book_end_rubber_bands() {
        let swipe = |dx: f32, scene: &Scene| {
            verdicts(
                &[
                    wheel(dx, 0.0, Phase::Began, false, 0.0),
                    wheel(dx, 0.0, Phase::Moved, false, 0.016),
                    wheel(dx, 0.0, Phase::Moved, false, 0.032),
                    wheel(0.0, 0.0, Phase::Ended, false, 0.033),
                ],
                scene,
            )
        };
        let last = Scene {
            at_end: true,
            ..scene()
        };
        let got = swipe(-100.0, &last);
        let Verdict::Strip { offset } = got[2] else {
            panic!("{got:?}")
        };
        assert!(
            offset < 0.0 && offset > -300.0 * 0.55,
            "stretched with resistance: {offset} of -300"
        );
        assert!(offset > -300.0, "{offset}");
        assert!(matches!(got[3], Verdict::Settle { turn: 0, .. }), "{got:?}");
        let first = Scene {
            at_start: true,
            ..scene()
        };
        assert!(matches!(swipe(100.0, &first)[3], Verdict::Settle { turn: 0, .. }));
        // Toward the page the book has, at its end: 1:1, and it turns.
        assert_eq!(swipe(100.0, &last)[2], Verdict::Strip { offset: 200.0 });
        assert!(matches!(swipe(100.0, &last)[3], Verdict::Settle { turn: -1, .. }));
        assert!(matches!(swipe(-100.0, &first)[3], Verdict::Settle { turn: 1, .. }));
    }

    /// A trackpad swipe starts with small deltas. The strip follows from where it decided (the
    /// fingers' travel since the slop, from where the strip was), not by the whole travel so far:
    /// no jump of up to 8 pt when it leaves the slop. The release still counts the whole travel.
    #[test]
    fn trackpad_follows_from_where_it_decided() {
        let caught = Scene {
            strip_offset: 120.0,
            ..scene()
        };
        let m = |dx: f32, t: f64| wheel(dx, 0.0, if t == 0.0 { Phase::Began } else { Phase::Moved }, false, t);
        let got = verdicts(
            &[m(-3.0, 0.0), m(-3.0, 0.01), m(-3.0, 0.02), m(-3.0, 0.03), m(-3.0, 0.04)],
            &caught,
        );
        let nothing = Verdict::Nothing;
        // 9 pt decides it: the strip is where it was, then moves with the fingers.
        let at = |offset| Verdict::Strip { offset };
        assert_eq!(got, [nothing, nothing, at(120.0), at(117.0), at(114.0)]);
        // The release counts all of it: 3 × 14 pt = 42 pt, slow, is a turn.
        let mut arbiter = Arbiter::default();
        let mut last = Verdict::Nothing;
        for k in 0..14 {
            last = arbiter.step(m(-3.0, k as f64 * 0.01), &scene());
        }
        let end = wheel(0.0, 0.0, Phase::Ended, false, 1.0);
        assert!(
            matches!(arbiter.step(end, &scene()), Verdict::Settle { turn: 1, .. }),
            "{last:?}"
        );
    }

    /// The strip never follows more than the band's reach past a page: a 3-page delta is
    /// stretched, not drawn 3 pages out (only pages ±2 are mounted).
    #[test]
    fn trackpad_drag_is_clamped_to_a_page() {
        let got = verdicts(
            &[
                wheel(-10.0, 0.0, Phase::Began, false, 0.0),
                wheel(-2400.0, 0.0, Phase::Moved, false, 0.01),
            ],
            &scene(),
        );
        let Verdict::Strip { offset } = got[1] else {
            panic!("{got:?}")
        };
        assert!(offset < -800.0 && offset > -1600.0, "{offset}");
    }

    /// A swipe whose `Ended` never came (Rune sends none when the pointer left the window) lets
    /// go of the strip at the next `Began`, rather than holding it for good.
    #[test]
    fn trackpad_swipe_without_an_end_is_released_by_the_next() {
        let got = verdicts(
            &[
                wheel(-30.0, 0.0, Phase::Began, false, 0.0),
                wheel(-30.0, 0.0, Phase::Moved, false, 0.01),
                wheel(-3.0, 0.0, Phase::Began, false, 5.0),
            ],
            &scene(),
        );
        assert_eq!(got[2], Verdict::Settle { turn: 0, velocity: 0.0 });
    }

    /// A surface that holds the keyboard (the ToC) takes the wheel: it turns nothing under it,
    /// but a swipe that began before it opened still gets its release.
    #[test]
    fn wheel_ignored_while_surface_holds_keys() {
        let toc = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        assert_eq!(
            verdicts(&[wheel(-90.0, 0.0, Phase::Moved, false, 0.0)], &toc),
            [Verdict::Declined]
        );
        let mut arbiter = Arbiter::default();
        arbiter.step(wheel(-45.0, 0.0, Phase::Began, false, 0.0), &scene());
        assert!(matches!(
            arbiter.step(wheel(0.0, 0.0, Phase::Ended, false, 0.01), &toc),
            Verdict::Settle { turn: 1, .. }
        ));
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
            ..scene()
        };
        assert_eq!(verdict(&tap(Pointer::Touch, 105.0, 300.0), &inset), Verdict::Turn(-1));
        assert_eq!(verdict(&tap(Pointer::Touch, 115.0, 300.0), &inset), Verdict::Nothing);
        assert_eq!(verdict(&tap(Pointer::Touch, 285.0, 300.0), &inset), Verdict::Nothing);
        assert_eq!(verdict(&tap(Pointer::Touch, 295.0, 300.0), &inset), Verdict::Turn(1));
    }

    /// Rule 4 (d), #198: the header is always shown, so a tap or click in the centre asks for
    /// nothing (with text selected it still clears it: `selection_clears_before_turn`).
    #[test]
    fn tap_in_centre_does_nothing() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            for x in [170.0, 400.0, 630.0] {
                assert_eq!(verdict(&tap(pointer, x, 300.0), &scene()), Verdict::Nothing, "{x}");
            }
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
        let [down, up] = tap(Pointer::Mouse, 790.0, 12.0);
        let (here, there) = (Input::WindowAt([400.0, 200.0]), Input::WindowAt([700.0, 360.0]));
        assert_eq!(verdict(&[here, down, there, up], &scene()), Verdict::Nothing);
        // A second later: the click after isn't Rune's double click of the cancelled one.
        let mut arbiter = Arbiter::default();
        for input in [here, down, there, up] {
            assert_eq!(arbiter.step(input, &scene()), Verdict::Nothing);
        }
        assert_eq!(at(&mut arbiter, down, 1.0, &scene()), [Verdict::Nothing]);
        assert_eq!(at(&mut arbiter, up, 1.1, &scene()), [Verdict::WakeAt(1.5)]);
        assert_eq!(verdict(&[here, there, down, up], &scene()), Verdict::Turn(1));
        assert_eq!(verdict(&[down, here, up], &scene()), Verdict::Turn(1), "first report");
        assert_eq!(
            verdict(&[here, down, here, up], &scene()),
            Verdict::Turn(1),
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
        assert_eq!(arbiter.step(up, &scene()), Verdict::WakeAt(0.5));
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

    /// Rule 4 (a), fed for every tap since #217: with text selected as the sequence went down, a
    /// tap or click anywhere on the page (an edge zone, the centre) clears it at once and does
    /// nothing else: no turn, and no wait for one. The selection is gone by the release (Rune
    /// clears it on the mouse's press); the `Down` is what counts.
    #[test]
    fn selection_clears_before_turn() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            for (x, y) in [(10.0, 300.0), (790.0, 300.0), (400.0, 300.0)] {
                let [down, up] = tap(pointer, x, y);
                let mut arbiter = Arbiter::default();
                assert_eq!(arbiter.step(down, &selected), Verdict::Nothing);
                let got = arbiter.step(up, &scene());
                assert_eq!(got, Verdict::ClearSelection, "{pointer:?} at x = {x}");
                assert!(!arbiter.holding(), "{pointer:?} at x = {x}: a turn waits");
            }
        }
    }

    /// The first tap of `pointer` at (`x`, 300), down at 0 and up at `up`: what it said, and the
    /// arbiter holding it.
    fn first_tap(pointer: Pointer, x: f32, up: f64) -> (Verdict, Arbiter) {
        let mut arbiter = Arbiter::default();
        let [d, u] = tap(pointer, x, 300.0);
        assert_eq!(at(&mut arbiter, d, 0.0, &scene()), [Verdict::Nothing]);
        let [got] = at(&mut arbiter, u, up, &scene())[..] else {
            panic!()
        };
        (got, arbiter)
    }

    /// Rule 4 (c) since #217: an edge tap's turn waits for Rune's double-press window, then fires
    /// on the `Tick` at its deadline, and not a moment before. The window runs from where Rune
    /// counts a double press: a finger's release, a mouse's press. A click held down past the
    /// window can't be the first of a double click: it turns at once.
    #[test]
    fn edge_tap_waits_for_the_double_tap_window() {
        for (pointer, deadline) in [(Pointer::Touch, 0.6), (Pointer::Mouse, 0.5)] {
            let (got, mut arbiter) = first_tap(pointer, 790.0, 0.1);
            assert_eq!(got, Verdict::WakeAt(deadline), "{pointer:?}");
            let tick = |t| Input::Tick { t };
            assert_eq!(arbiter.step(tick(deadline - 0.001), &scene()), Verdict::Nothing);
            assert_eq!(arbiter.step(tick(deadline), &scene()), Verdict::Turn(1), "{pointer:?}");
            assert_eq!(
                arbiter.step(tick(deadline + 1.0), &scene()),
                Verdict::Nothing,
                "fired once"
            );
        }
        // The window is the scene's, Rune's.
        let mut arbiter = Arbiter::default();
        let long = Scene {
            double_press: 0.8,
            ..scene()
        };
        let [d, u] = tap(Pointer::Touch, 10.0, 300.0);
        arbiter.step(d, &long);
        assert_eq!(arbiter.step(u, &long), Verdict::WakeAt(0.8));
        let (got, _) = first_tap(Pointer::Mouse, 790.0, 0.5);
        assert_eq!(got, Verdict::Turn(1), "a click held 0.5 s");
    }

    /// Rule 3 since #217: a second tap within Rune's window and multi-tap slop of the held one is
    /// a double tap: the held turn is dropped and the second tap means nothing (Rune selects the
    /// word under it). A finger's slop is 40 pt between the lifts, and the second lift decides
    /// it; a mouse's is 4 pt along each axis between the presses, and the second press decides it.
    #[test]
    fn second_tap_in_window_drops_held_turn() {
        // A finger: 0.5 s after the first lift, 39 pt away, the second lift pairs.
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        assert_eq!(
            at(&mut arbiter, down(Pointer::Touch, 762.0, 326.0), 0.45, &scene()),
            [Verdict::Nothing]
        );
        assert_eq!(at(&mut arbiter, up(762.0, 326.0), 0.6, &scene()), [Verdict::Nothing]);
        assert!(!arbiter.holding());
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);
        // Rune measures from where the first finger lifted, not where it went down: a first tap
        // that drifted 8 pt left pairs with a second 37 pt from its lift (45 from its press).
        let mut arbiter = Arbiter::default();
        arbiter.step(down(Pointer::Touch, 790.0, 300.0), &scene());
        assert_eq!(
            at(&mut arbiter, up(782.0, 300.0), 0.1, &scene()),
            [Verdict::WakeAt(0.6)]
        );
        arbiter.step(down(Pointer::Touch, 745.0, 300.0), &scene());
        assert_eq!(at(&mut arbiter, up(745.0, 300.0), 0.3, &scene()), [Verdict::Nothing]);
        // A mouse: the second press 0.5 s after the first, 4 pt off along each axis, pairs.
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        let second = at(&mut arbiter, down(Pointer::Mouse, 786.0, 304.0), 0.5, &scene());
        assert_eq!(second, [Verdict::Nothing]);
        assert!(!arbiter.holding());
        // Its release is no tap: a selection (Rune's word), not a second turn.
        assert_eq!(at(&mut arbiter, up(786.0, 304.0), 0.55, &scene()), [Verdict::Nothing]);
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);
    }

    /// A second tap outside Rune's slop, or after its window, isn't a double tap: the held turn
    /// fires first, and the second tap is judged on its own (an edge tap waits in turn).
    #[test]
    fn second_tap_outside_slop_fires_held_turn() {
        let fire = Verdict::Fire { turn: 1, land: false };
        // A finger 41 pt away, and one in the same place lifting just after the window.
        for (x, lift) in [(749.0, 0.3), (790.0, 0.61)] {
            let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
            assert_eq!(
                at(&mut arbiter, down(Pointer::Touch, x, 300.0), 0.2, &scene()),
                [Verdict::Nothing]
            );
            let got = at(&mut arbiter, up(x, 300.0), lift, &scene());
            assert_eq!(got, [fire, Verdict::WakeAt(lift + 0.5)], "{x} at {lift}");
        }
        // A mouse 4.5 pt away, and one in the same place just after the window.
        for (x, press) in [(785.5, 0.2), (790.0, 0.51)] {
            let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
            let got = at(&mut arbiter, down(Pointer::Mouse, x, 300.0), press, &scene());
            assert_eq!(got, [fire, Verdict::Nothing], "{x} at {press}");
            let release = at(&mut arbiter, up(x, 300.0), press + 0.05, &scene());
            assert_eq!(release, [Verdict::WakeAt(press + 0.5)], "{x} at {press}");
        }
        // A tap in the centre fires it too, and is nothing itself; one at the other edge turns back.
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        arbiter.step(down(Pointer::Touch, 400.0, 300.0), &scene());
        assert_eq!(
            at(&mut arbiter, up(400.0, 300.0), 0.2, &scene()),
            [fire, Verdict::Nothing]
        );
    }

    /// Rule 4 (b): a link tap follows at once, never waiting, and holds nothing.
    #[test]
    fn link_tap_does_not_wait() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            let mut arbiter = Arbiter::default();
            arbiter.step(down(pointer, 790.0, 300.0), &scene());
            assert_eq!(arbiter.step(on_link(), &scene()), Verdict::FollowLink(LINK));
            assert!(!arbiter.holding(), "{pointer:?}");
        }
        // A link tapped while an edge tap waits fires the edge tap's turn first, then follows.
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        arbiter.step(down(Pointer::Touch, 400.0, 100.0), &scene());
        let got = at(&mut arbiter, on_link(), 0.2, &scene());
        assert_eq!(got, [Verdict::Fire { turn: 1, land: false }, Verdict::FollowLink(LINK)]);
        // A finger's second tap of a double tap, landing on a link near the first, is the double
        // tap's (Rune selects there): nothing follows, nothing turns.
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        arbiter.step(down(Pointer::Touch, 780.0, 310.0), &scene());
        assert_eq!(at(&mut arbiter, on_link(), 0.3, &scene()), [Verdict::Nothing]);
        assert!(!arbiter.holding());
    }

    /// Rule 4 (d): a centre tap means nothing, at once: it holds nothing, and nothing fires later.
    #[test]
    fn centre_tap_does_not_wait() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            let (got, mut arbiter) = first_tap(pointer, 400.0, 0.1);
            assert_eq!(got, Verdict::Nothing);
            assert!(!arbiter.holding(), "{pointer:?}");
            assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);
        }
    }

    /// A turn key while a tap waits: the tap's turn fires first, sliding (a key never drags the
    /// strip), then the key turns. A sideways wheel the same, but landed: it may drag the strip.
    /// A vertical wheel leaves the tap waiting.
    #[test]
    fn turn_key_fires_held_tap_first() {
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 10.0, 0.1);
        let got = at(&mut arbiter, Input::TurnKey(1), 0.2, &scene());
        assert_eq!(got, [Verdict::Fire { turn: -1, land: false }, Verdict::Turn(1)]);
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);

        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        let vertical = wheel(0.0, -50.0, Phase::Moved, false, 0.2);
        assert_eq!(at(&mut arbiter, vertical, 0.2, &scene()), [Verdict::Declined]);
        assert!(arbiter.holding());
        let sideways = wheel(-50.0, 0.0, Phase::Moved, false, 0.3);
        let got = at(&mut arbiter, sideways, 0.3, &scene());
        assert_eq!(got, [Verdict::Fire { turn: 1, land: true }, Verdict::Turn(1)]);
    }

    /// An assistive turn (#220: a page's "Next page" action, a turn button) is rule 6's, as a turn
    /// key is: it fires a held tap first, then turns at once (it's no tap: no wait), and does
    /// nothing while a surface holds the keyboard. Text selected doesn't stop it (rule 4 (a) is a
    /// tap's; the turn clears the selection).
    #[test]
    fn assistive_turn_is_rule_six() {
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        let got = at(&mut arbiter, Input::A11yTurn(-1), 0.2, &scene());
        assert_eq!(got, [Verdict::Fire { turn: 1, land: false }, Verdict::Turn(-1)]);
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);

        let toc = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        assert_eq!(verdict(&[Input::A11yTurn(1)], &toc), Verdict::Nothing);
        let selected = Scene {
            selection: true,
            ..scene()
        };
        assert_eq!(verdict(&[Input::A11yTurn(1)], &selected), Verdict::Turn(1));
        assert_eq!(verdict(&[Input::A11yTurn(-1)], &scene()), Verdict::Turn(-1));
    }

    /// A finger swipe starting while a tap waits: the tap's turn first, landed, then the swipe
    /// moves the new page from its rest (`swipe_during_wait_turns_twice`).
    #[test]
    fn swipe_fires_held_tap_landed() {
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        arbiter.step(down(Pointer::Touch, 600.0, 300.0), &scene());
        assert!(arbiter.holding(), "a finger's press decides nothing yet");
        let got = at(&mut arbiter, drag(590.0, 300.0, 0.2), 0.2, &scene());
        assert_eq!(
            got,
            [Verdict::Fire { turn: 1, land: true }, Verdict::Strip { offset: 0.0 }]
        );
    }

    /// A tap of `pointer` at (`x`, 300): pressed at `t`, released 0.05 s later. Every verdict.
    fn tap_at(arbiter: &mut Arbiter, pointer: Pointer, x: f32, t: f64, scene: &Scene) -> Vec<Verdict> {
        let mut got = at(arbiter, down(pointer, x, 300.0), t, scene);
        got.extend(at(arbiter, up(x, 300.0), t + 0.05, scene));
        got
    }

    /// Rune counts every press towards a double press, not only an edge tap's (#226's review): a
    /// centre tap then an edge tap across the zone's line within the slop is Rune's double press
    /// (it selects the word), so the edge tap never turns.
    #[test]
    fn centre_then_edge_tap_is_a_double_tap() {
        // The centre ends at x = 640. A finger 30 pt apart; a mouse 4 pt.
        for (pointer, from, to) in [(Pointer::Touch, 625.0, 655.0), (Pointer::Mouse, 638.0, 642.0)] {
            let mut arbiter = Arbiter::default();
            assert_eq!(
                tap_at(&mut arbiter, pointer, from, 0.0, &scene()),
                [Verdict::Nothing, Verdict::Nothing]
            );
            let second = tap_at(&mut arbiter, pointer, to, 0.2, &scene());
            assert_eq!(second, [Verdict::Nothing, Verdict::Nothing], "{pointer:?}");
            assert!(!arbiter.holding(), "{pointer:?}");
            // After the window, the same edge tap is a first press again, and waits.
            let later = tap_at(&mut arbiter, pointer, to, 2.0, &scene());
            assert!(
                matches!(later[..], [Verdict::Nothing, Verdict::WakeAt(_)]),
                "{pointer:?}: {later:?}"
            );
        }
    }

    /// With text selected, a quick pair of taps on an edge word: the first clears the selection,
    /// and the second pairs with it, as Rune counts it (it selects the word): no turn, now or later.
    #[test]
    fn tap_that_cleared_counts_for_a_double_tap() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        for pointer in [Pointer::Touch, Pointer::Mouse] {
            let mut arbiter = Arbiter::default();
            let first = tap_at(&mut arbiter, pointer, 790.0, 0.0, &selected);
            assert_eq!(first[1], Verdict::ClearSelection, "{pointer:?}");
            assert_eq!(tap_at(&mut arbiter, pointer, 790.0, 0.2, &scene())[1], Verdict::Nothing);
            assert!(!arbiter.holding(), "{pointer:?}");
            assert_eq!(arbiter.step(Input::Tick { t: 2.0 }, &scene()), Verdict::Nothing);
        }
    }

    /// Four quick taps on an edge word, as Rune runs them: the first waits, the second pairs (the
    /// word), the third clears it (rule 4 (a), the word was selected as it went down; Rune selects
    /// the paragraph under it, which the clear takes), the fourth carries on the run (Rune's
    /// paragraph again): never a turn.
    #[test]
    fn four_quick_taps_never_turn() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        for pointer in [Pointer::Touch, Pointer::Mouse] {
            let mut arbiter = Arbiter::default();
            let got: Vec<Verdict> = [(0.0, scene()), (0.15, scene()), (0.3, selected), (0.45, scene())]
                .into_iter()
                .flat_map(|(t, sc)| tap_at(&mut arbiter, pointer, 790.0, t, &sc))
                .collect();
            let wait = Verdict::WakeAt(if pointer == Pointer::Touch { 0.55 } else { 0.5 });
            let nothing = Verdict::Nothing;
            assert_eq!(
                got,
                [
                    nothing,
                    wait,
                    nothing,
                    nothing,
                    nothing,
                    Verdict::ClearSelection,
                    nothing,
                    nothing
                ],
                "{pointer:?}"
            );
            assert!(!arbiter.holding(), "{pointer:?}");
        }
    }

    /// A mouse press off the page (the chrome's Close, the ToC button) can't be Rune's second
    /// click of a page click, and it doesn't fire a held turn either (#226's review: Close would
    /// close the book a page on). It leaves the turn to the surface's drop, Close's, or its
    /// deadline; and the next page click isn't paired with the click before it.
    #[test]
    fn press_off_the_page_leaves_held_turn() {
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        assert_eq!(
            at(&mut arbiter, down(Pointer::Mouse, 790.0, -20.0), 0.2, &scene()),
            [Verdict::Nothing]
        );
        assert!(arbiter.holding());
        assert_eq!(arbiter.step(Input::Tick { t: 0.5 }, &scene()), Verdict::Turn(1));
        // A click back on the same edge spot right after a press off the page isn't Rune's double
        // click (the press between ended the run): the held turn fires, and this one waits.
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        at(&mut arbiter, down(Pointer::Mouse, 790.0, -20.0), 0.15, &scene());
        let fire = Verdict::Fire { turn: 1, land: false };
        let got = tap_at(&mut arbiter, Pointer::Mouse, 790.0, 0.2, &scene());
        assert_eq!(got, [fire, Verdict::Nothing, Verdict::WakeAt(0.7)]);
    }

    /// The folio's button (#362) is over the page's bottom gutter but is another element: a click
    /// on it fires no held turn (the scrubber it shows drops it) and ends Rune's run, as a press on
    /// the chrome does; a click beside it, still in the gutter, is on the page and fires it.
    #[test]
    fn press_on_the_folio_is_off_the_page() {
        let folio = Scene {
            folio: [340.0, 576.0, 120.0, 24.0],
            ..scene()
        };
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        assert_eq!(
            at(&mut arbiter, down(Pointer::Mouse, 400.0, 590.0), 0.2, &folio),
            [Verdict::Nothing]
        );
        assert!(arbiter.holding());
        let shown = Scene {
            surface_holds_keys: true,
            ..folio
        };
        assert_eq!(arbiter.step(Input::Tick { t: 0.25 }, &shown), Verdict::Nothing);
        assert!(!arbiter.holding(), "the scrubber's showing drops it");
        // Beside the folio, in the same gutter: the page's.
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        let got = at(&mut arbiter, down(Pointer::Mouse, 300.0, 590.0), 0.2, &folio);
        assert_eq!(got[0], Verdict::Fire { turn: 1, land: false });
    }

    /// A surface opening over the page (the ToC, the panel) drops a held turn: the next input or
    /// tick, with the surface open, lets it go, and it never fires, even once the surface closes.
    #[test]
    fn surface_drops_held_tap() {
        let toc = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        assert_eq!(arbiter.step(Input::Tick { t: 0.2 }, &toc), Verdict::Nothing);
        assert!(!arbiter.holding());
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);
        // A window move doesn't: the tap was whole before it.
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        arbiter.step(Input::WindowAt([0.0, 0.0]), &scene());
        arbiter.step(Input::WindowAt([300.0, 100.0]), &scene());
        assert_eq!(arbiter.step(Input::Tick { t: 0.5 }, &scene()), Verdict::Turn(1));
    }

    /// A right-click (any button but the primary) after an edge click drops its held turn, as the
    /// selection menu it opens is a surface (#238's review): the turn never fires, and the next
    /// click isn't paired with the one before the right-click.
    #[test]
    fn other_button_drops_held_tap() {
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        assert_eq!(at(&mut arbiter, Input::OtherButton, 0.15, &scene()), [Verdict::Nothing]);
        assert!(!arbiter.holding());
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);
        // A click at the edge spot just after: a first tap of its own, held, not a double click.
        let (_, mut arbiter) = first_tap(Pointer::Mouse, 790.0, 0.1);
        at(&mut arbiter, Input::OtherButton, 0.15, &scene());
        let got = tap_at(&mut arbiter, Pointer::Mouse, 790.0, 0.2, &scene());
        assert_eq!(got, [Verdict::Nothing, Verdict::WakeAt(0.7)]);
    }

    /// Link region 2 of the first page of spine item 1.
    const SPOT: Spot = Spot {
        spine_index: 1,
        page: 0,
    };
    const LINK: LinkAt = LinkAt {
        spot: SPOT,
        region: 2,
        element: super::Element::Text { spot: SPOT, block: 0 },
    };

    /// Rune's tap on link region [`LINK`]: a link's release.
    fn on_link() -> Input {
        Input::Link { region: LINK }
    }

    /// A followed link keeps Rune's double-press run unless it moved the page (#227): a link that
    /// opens outside the book leaves the page, so the second press of a double tap on it pairs
    /// (Rune selects the word, runs no link) and follows nothing. A jump moves the page: its
    /// adapter says so ([`Arbiter::page_moved`]), and the second press is a fresh tap.
    #[test]
    fn double_tap_on_a_link_follows_once_unless_it_jumped() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            for jumped in [false, true] {
                let mut arbiter = Arbiter::default();
                arbiter.step(down(pointer, 790.0, 300.0), &scene());
                let first = at(&mut arbiter, on_link(), 0.05, &scene());
                assert_eq!(first, [Verdict::FollowLink(LINK)]);
                if jumped {
                    arbiter.page_moved();
                }
                at(&mut arbiter, down(pointer, 790.0, 300.0), 0.2, &scene());
                let second = at(&mut arbiter, on_link(), 0.25, &scene());
                let want = if jumped {
                    Verdict::FollowLink(LINK)
                } else {
                    Verdict::Nothing
                };
                assert_eq!(second, [want], "{pointer:?}, jumped {jumped}");
            }
        }
    }

    /// Rune pairs presses only on the same element (#236's review): a quick tap on a link whose
    /// press lands on another element than the last link's is no double press, and follows. On the
    /// same element (a paragraph's other link) it pairs; a press that was on no link might be on
    /// the link's paragraph, so it pairs by position as before.
    #[test]
    fn links_on_different_elements_do_not_pair() {
        let other = LinkAt {
            region: 3,
            element: super::Element::Text { spot: SPOT, block: 1 },
            ..LINK
        };
        let sibling = LinkAt { region: 4, ..LINK };
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            for (second, want) in [(other, Verdict::FollowLink(other)), (sibling, Verdict::Nothing)] {
                let mut arbiter = Arbiter::default();
                arbiter.step(down(pointer, 400.0, 300.0), &scene());
                at(&mut arbiter, on_link(), 0.05, &scene());
                at(&mut arbiter, down(pointer, 400.0, 300.0), 0.2, &scene());
                let got = at(&mut arbiter, Input::Link { region: second }, 0.25, &scene());
                assert_eq!(got, [want], "{pointer:?}, region {}", second.region);
            }
        }
        // A tap on no link, then a link's: by position, as before.
        let mut arbiter = Arbiter::default();
        tap_at(&mut arbiter, Pointer::Touch, 400.0, 0.0, &scene());
        at(&mut arbiter, down(Pointer::Touch, 400.0, 300.0), 0.2, &scene());
        assert_eq!(at(&mut arbiter, on_link(), 0.25, &scene()), [Verdict::Nothing]);
    }

    /// VoiceOver's activation is no press (#218), so it leaves Rune's run as it was (#236's
    /// review): a tap that cleared a selection, an activation of a web link, then another tap
    /// there within the window is still the first tap's double press, and turns nothing.
    #[test]
    fn activation_between_taps_leaves_the_run() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        let mut arbiter = Arbiter::default();
        let first = tap_at(&mut arbiter, Pointer::Touch, 790.0, 0.0, &selected);
        assert_eq!(first[1], Verdict::ClearSelection);
        assert_eq!(
            at(&mut arbiter, Input::Activate { region: LINK }, 0.1, &scene()),
            [Verdict::FollowLink(LINK)]
        );
        assert_eq!(
            tap_at(&mut arbiter, Pointer::Touch, 790.0, 0.2, &scene())[1],
            Verdict::Nothing
        );
        assert!(!arbiter.holding());
    }

    /// Rule 4 (b): a click or tap on a link follows it, wherever it is on the page (Rune hit-tested
    /// its glyphs: an edge zone's turn loses). Not after the window moved
    /// during the press (rule 2), or a mouse travelled past the slop (rule 3: Rune cancels its
    /// click there too).
    #[test]
    fn link_tap_follows() {
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            for x in [10.0, 400.0, 790.0] {
                let got = verdict(&[down(pointer, x, 300.0), on_link()], &scene());
                assert_eq!(got, Verdict::FollowLink(LINK), "{pointer:?} at x = {x}");
            }
        }
        let (here, there) = (Input::WindowAt([400.0, 200.0]), Input::WindowAt([700.0, 360.0]));
        let moved = [here, down(Pointer::Mouse, 10.0, 12.0), there, on_link()];
        assert_eq!(verdict(&moved, &scene()), Verdict::Nothing);
        let travelled = [down(Pointer::Mouse, 400.0, 300.0), to(406.0, 300.0), on_link()];
        assert_eq!(verdict(&travelled, &scene()), Verdict::Nothing);
    }

    /// Rule 4 (a) for the link row: with text selected as the sequence went down, a tap on a link
    /// clears it and doesn't follow, though Rune has cleared it by the release; with none, the
    /// next tap follows.
    #[test]
    fn link_tap_with_selection_clears() {
        let selected = Scene {
            selection: true,
            ..scene()
        };
        for pointer in [Pointer::Mouse, Pointer::Touch] {
            let mut arbiter = Arbiter::default();
            assert_eq!(arbiter.step(down(pointer, 400.0, 300.0), &selected), Verdict::Nothing);
            assert_eq!(
                arbiter.step(on_link(), &scene()),
                Verdict::ClearSelection,
                "{pointer:?}"
            );
            // A second later, so it isn't the second press of a double press.
            assert_eq!(
                at(&mut arbiter, down(pointer, 400.0, 300.0), 1.0, &scene()),
                [Verdict::Nothing]
            );
            assert_eq!(
                at(&mut arbiter, on_link(), 1.1, &scene()),
                [Verdict::FollowLink(LINK)],
                "{pointer:?}"
            );
        }
    }

    /// VoiceOver activating [`LINK`] (#218).
    fn activate() -> Input {
        Input::Activate { region: LINK }
    }

    /// An assistive link activation (#218) is no tap: it follows the link with and without text
    /// selected (rule 4 (a) is a tap's), at once, wherever the last tap was; it fires a held tap
    /// first, as any other input does, and never waits itself. Under a surface that holds the
    /// keys, it follows nothing, as an assistive turn.
    #[test]
    fn activate_follows_and_never_waits() {
        let follow = Verdict::FollowLink(LINK);
        let selected = Scene {
            selection: true,
            ..scene()
        };
        let mut arbiter = Arbiter::default();
        assert_eq!(arbiter.step(activate(), &scene()), follow);
        assert_eq!(arbiter.step(activate(), &selected), follow, "with text selected");
        assert!(!arbiter.holding());
        // Right after a tap that cleared a selection, as Rune would pair a second tap there: not
        // a press, so no pair.
        let mut arbiter = Arbiter::default();
        tap_at(&mut arbiter, Pointer::Touch, 400.0, 0.0, &selected);
        assert_eq!(at(&mut arbiter, activate(), 0.1, &selected), [follow]);

        let (_, mut arbiter) = first_tap(Pointer::Touch, 790.0, 0.1);
        let got = at(&mut arbiter, activate(), 0.2, &scene());
        assert_eq!(got, [Verdict::Fire { turn: 1, land: false }, follow]);
        assert_eq!(arbiter.step(Input::Tick { t: 1.0 }, &scene()), Verdict::Nothing);

        let toc = Scene {
            surface_holds_keys: true,
            ..scene()
        };
        assert_eq!(verdict(&[activate()], &toc), Verdict::Nothing);
    }

    /// Rule 5: a finger swipe that went down on a link is a swipe: it moves the strip and its
    /// release turns, and nothing after it follows the link.
    #[test]
    fn swipe_from_link_turns() {
        let mut arbiter = Arbiter::default();
        let mut got = Vec::new();
        for input in swipe(400.0, &[390.0, 340.0, 280.0, 220.0], 0.0) {
            got.push(arbiter.step(input, &scene()));
        }
        assert!(matches!(got[2], Verdict::Strip { .. }), "{got:?}");
        assert!(matches!(got.last(), Some(Verdict::Settle { turn: 1, .. })), "{got:?}");
        assert_eq!(arbiter.step(on_link(), &scene()), Verdict::Nothing);
    }

    /// A finger at `x`, `y` on the strip's drag, at `t`.
    fn drag(x: f32, y: f32, t: f64) -> Input {
        Input::Drag { at: [x, y], t }
    }

    fn lift(x: f32, y: f32, t: f64) -> Input {
        Input::Up { at: [x, y], t: Some(t) }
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
            selection: true,
            ..scene()
        };
        let mut arbiter = Arbiter::default();
        let inputs = swipe(400.0, &[380.0, 300.0, 200.0], 0.0);
        arbiter.step(inputs[0], &selected);
        for &input in &inputs[1..] {
            assert_eq!(arbiter.step(input, &scene()), Verdict::Nothing, "{input:?}");
        }
    }

    /// Rule 4 (d) mid-slide: a centre tap means nothing, and leaves the slide alone (it gives
    /// no strip verdict); an edge tap turns.
    #[test]
    fn centre_tap_mid_slide_does_nothing() {
        let sliding = Scene {
            strip_offset: 200.0,
            ..scene()
        };
        assert_eq!(verdict(&tap(Pointer::Touch, 400.0, 300.0), &sliding), Verdict::Nothing);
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
