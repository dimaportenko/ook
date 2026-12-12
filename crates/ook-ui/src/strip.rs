//! The page strip's motion on screen (#135): the [`Slide`] model, applied to one Rune `Live`
//! offset on the strip element that holds the mounted pages. The chrome, the ToC and the folio are
//! the strip's siblings, so they never move with it.
//!
//! The mounted pages sit in the strip element at `base + k · width` (the page on screen at `k` 0),
//! and the element is drawn at its live offset, so the page on screen is at `base + live`: the
//! model's offset. A turn moves `base` by a page (less what the clamp took) and retargets the
//! `Live` to `−base`: Rune's binding springs on from wherever it's drawn, at the velocity the
//! model hands it, the same curve as the model's [`Slide::rebase`]. So a turn never lands the
//! binding and springs it in the same frame, which Rune can't do (its binding reads only the last
//! value set in a frame), and a clamp is the same one-frame move. At rest `base` goes back to 0,
//! with the `Live`, in one commit.
//!
//! Rune settles the binding once it stays within half a device pixel of its target
//! ([`Strip::binding`]'s `rest_within`), and the model lands the strip at its own rest
//! ([`Slide::settle`]), which comes no later than that. Rune draws every frame until it settles,
//! so the model lands in a frame Rune draws anyway, with no wake of its own. That holds because
//! Rune's spring is never ahead of the model: on a host, `FrameClock::split` gives a motion at
//! most `RESUME_STEP` of the frame that starts it ([`RUNE_STEP`] below), less on a gap under it,
//! so the model lands in Rune's settle frame or before it. Headless `Runtime::frame(dt)` doesn't
//! split: a slide's first frame stepped more than 1/120 s puts Rune ahead, Rune goes still while
//! the model still slides (`sliding()`), and nothing lands it. Tests step a slide's first frame
//! 1/120 s or less.

use ook_core::Spot;
use rune::{Live, Tx};

use crate::slide::{REST_PIXELS, SPRING, Slide};

/// How far along Rune draws a spring in the frame that starts it: its `RESUME_STEP` (1/120 s,
/// `frame/clock.rs` at `f178aae`: `split` steps it `gap.clamp(0, RESUME_STEP)`, so less on hosts
/// above 120 Hz). Rune latches a `Live` before it steps the frame's motion, and a
/// motion started in a frame gets at most this much of the frame's step, however long the window
/// was idle. So the spring a turn starts in `poll` at `clock` starts at `clock − RUNE_STEP`, and
/// the model starts its own there to agree with every drawn frame (`model_tracks_the_drawn_strip`).
/// Exact on hosts at 120 Hz or slower, and headless when tests step 1/120 s; a frame stepped 0 s
/// (`testing::settle`'s) draws the start where the model says one step on. Change it with Rune's.
const RUNE_STEP: f64 = 1.0 / 120.0;

pub(crate) struct Strip {
    /// The strip element's offset, `[x, 0]`, which Rune springs with [`SPRING`].
    live: Live<[f32; 2]>,
    slide: Slide,
    /// Where the page on screen sits in the strip element, in points.
    base: f32,
    /// The page on screen the offset is measured from.
    shown: Option<Spot>,
    /// The turns accepted since the last [`Strip::follow`], in pages.
    turned: isize,
    /// They land at once rather than slide ([`Strip::land_next`]).
    land: bool,
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            live: Live::new([0.0; 2]),
            slide: Slide::new(0.0, 1.0),
            base: 0.0,
            shown: None,
            turned: 0,
            land: false,
        }
    }
}

impl Strip {
    /// What the strip element's `live_offset` is bound to: [`SPRING`], settled within half a
    /// device pixel of its target. Unsettled, a smoothed `Live` runs to its property class's
    /// epsilon (1/128 px for an offset), ~0.2 s past the last frame drawn half a pixel from rest,
    /// with `animating` true all the while (#135, reading B in #147).
    pub(crate) fn binding(&self) -> rune::live::Binding<[f32; 2]> {
        let (_, scale) = self.slide.size();
        self.live.smooth(SPRING).rest_within(REST_PIXELS / scale)
    }

    /// Whether the strip is moving, or about to: not at rest.
    #[cfg(feature = "testing")]
    pub(crate) fn sliding(&self) -> bool {
        !self.slide.at_rest()
    }

    /// The model's offset of the page on screen at `now`: where Rune draws it
    /// (`model_tracks_the_drawn_strip`), so a finger catches it there (#137).
    pub(crate) fn offset(&self, now: f64) -> f32 {
        self.slide.sample(now).0
    }

    /// Where the page on screen sits in the strip element.
    pub(crate) fn base(&self) -> f32 {
        self.base
    }

    /// A turn of `pages` was accepted: the next [`Strip::follow`] slides it.
    pub(crate) fn turned(&mut self, pages: isize) {
        self.turned += pages;
    }

    /// The next [`Strip::follow`] lands this frame's turns at once (#217): a held tap's turn
    /// fired by a swipe starting, which then drags the new page from its rest. Sliding, the
    /// swipe would catch the slide and only finish it (`release`'s one-page rule).
    pub(crate) fn land_next(&mut self) {
        self.land = true;
    }

    /// Once a frame, after its input and the book's updates (`poll`): follows the page on screen,
    /// `spot`, whose pages are `size`: their width in points, and the scale. A turn accepted this
    /// frame slides by its pages, and a turn that waited for its chapter (`landed_turn`) slides in
    /// from one page away. Anything else that changed the page on screen (a jump, a book opening)
    /// or its size (a re-pagination) lands at once, and so does every turn under Reduce Motion
    /// (`reduced`), where Rune would jump the spring anyway. Then it lands a slide at its rest.
    /// True when the view has to run again: the pages moved in the strip element.
    pub(crate) fn follow(
        &mut self,
        spot: Option<Spot>,
        size: Option<(f32, f32)>,
        landed_turn: bool,
        reduced: bool,
        tx: &mut Tx,
    ) -> bool {
        let turned = std::mem::take(&mut self.turned);
        let land = std::mem::take(&mut self.land);
        // A book still loading (or none) keeps the size it had.
        let size = size.unwrap_or(self.slide.size());
        let now = tx.clock();
        if spot != self.shown || size != self.slide.size() {
            let pages = match (self.shown, spot) {
                // A turn accepted in the frame a re-layout lands snaps too: its pages were the old
                // size's. Rune polls twice in a frame with input, before and after it, so this is
                // a re-layout the worker sent between those two polls: a thread race no headless
                // test can time. A re-pagination in any other frame lands in the first poll and is
                // `resize_mid_slide_lands_at_once`.
                _ if size != self.slide.size() => 0,
                _ if reduced || land => 0,
                _ if turned != 0 => turned,
                (Some(from), Some(to)) if landed_turn => along(from, to),
                _ => 0,
            };
            self.shown = spot;
            if pages == 0 {
                self.slide = Slide::new(size.0, size.1);
                return self.land();
            }
            return self.slide_by(pages, now - RUNE_STEP);
        }
        if self.slide.settle(now) {
            return self.land();
        }
        false
    }

    /// A finger holds the page on screen at `offset` points from its rest (#137): the strip
    /// follows it 1:1, with no spring, under Reduce Motion too (Rune never reduces a snap).
    pub(crate) fn drag_to(&mut self, offset: f32) {
        self.slide.drag_to(offset);
        self.live.snap([offset - self.base, 0.0]);
    }

    /// The finger let go of the strip, moving at `velocity` points per second (#137): it springs
    /// to rest from where it's held, at that speed, or lands at once under Reduce Motion
    /// (`reduced`). A turn accepted with the release rebases this spring in this frame's
    /// [`Strip::follow`], keeping the speed. True when the view has to run again.
    pub(crate) fn release(&mut self, velocity: f32, reduced: bool, tx: &mut Tx) -> bool {
        if reduced {
            return self.land();
        }
        self.slide.release(velocity, tx.clock() - RUNE_STEP);
        self.live.set_with_velocity([-self.base, 0.0], [velocity, 0.0]);
        false
    }

    /// The page on screen moved `pages` along the strip, and the spring takes it from `start`.
    fn slide_by(&mut self, pages: isize, start: f64) -> bool {
        let rebased = self.slide.rebase(pages, start);
        // The page on screen is at `base + live`: the pages move in the element by the turn, less
        // what the clamp took, and the `Live` carries on from where it's drawn.
        let (width, _) = self.slide.size();
        self.base += pages as f32 * width + rebased.jump;
        self.live.set_with_velocity([-self.base, 0.0], [rebased.velocity, 0.0]);
        // The pages remount around the new page on screen in this commit, at their new place
        // in the strip element.
        true
    }

    /// Lands the strip at rest, the page on screen at the element's origin. True when the pages
    /// moved in the element.
    fn land(&mut self) -> bool {
        self.slide.snap();
        self.live.snap([0.0; 2]);
        std::mem::replace(&mut self.base, 0.0) != 0.0
    }
}

/// Which way `to` lies along the strip from `from`: 1 forward, -1 back, 0 the same page.
fn along(from: Spot, to: Spot) -> isize {
    match (to.spine_index, to.page).cmp(&(from.spine_index, from.page)) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    }
}
