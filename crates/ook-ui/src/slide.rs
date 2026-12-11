//! The slide (#135): the page strip's motion, as a pure model on a clock it's handed. It never
//! imports `rune` (only `rune-motion`'s maths, ADR-0005's addendum), so every timing rule here is a
//! unit test on a fake clock.
//!
//! The model holds the strip's **offset**: where the page on screen is drawn, in points from where
//! it rests (positive is to the right). A turn that's accepted puts a neighbour on screen, so the
//! offset [rebases](Slide::rebase) by a page width to keep the pixels still, and springs to 0 from
//! there with the velocity it had. Rune's `Live` binding runs the same spring from the same start
//! (`strip.rs`), so the model knows where Rune draws it, and rests when Rune settles it: once it
//! stays within half a device pixel of 0 ([`Slide::rest_at`]).

use rune_motion::Spring;

/// The slide's spring: critically damped, about 300 ms (#12's starting point; the feel is the
/// walk's question, #135).
pub(crate) const SPRING: Spring = Spring::new(0.3, 0.0);

/// How close to its rest the offset has to stay, in device pixels: half of one, so the page's
/// drawn edge, rounded to the pixel grid, has stopped moving. Rune's binding settles there too
/// (`Strip::binding`).
pub(crate) const REST_PIXELS: f32 = 0.5;

/// How finely the rest time is searched for: the last moment the offset was out of its band.
const REST_STEP: f32 = 0.001;

/// What the strip is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    /// Still at `offset`: at rest at 0, or held there by a finger (#137).
    Held { offset: f32 },
    /// Springing to 0, from `from` at `velocity` at `since`, within half a device pixel of 0 for
    /// good from `rest` on.
    Springing {
        from: f32,
        velocity: f32,
        since: f64,
        rest: f64,
    },
}

/// What a [`Slide::rebase`] did at its start time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rebased {
    /// How far the page on screen jumped, in points: 0 unless the clamp took some of the turn.
    pub jump: f32,
    /// The velocity the spring carries on at, in points per second.
    pub velocity: f32,
}

/// The page strip's motion, for pages `width` points wide on a screen of `scale` device pixels per
/// point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slide {
    width: f32,
    scale: f32,
    motion: Motion,
}

impl Slide {
    /// At rest, for pages `width` points wide at `scale`.
    pub(crate) fn new(width: f32, scale: f32) -> Slide {
        Slide {
            width,
            scale,
            motion: Motion::Held { offset: 0.0 },
        }
    }

    /// The page width and scale it's for.
    pub(crate) fn size(&self) -> (f32, f32) {
        (self.width, self.scale)
    }

    /// The offset and its velocity (points per second) at `now`.
    pub(crate) fn sample(&self, now: f64) -> (f32, f32) {
        match self.motion {
            Motion::Held { offset } => (offset, 0.0),
            Motion::Springing {
                from, velocity, since, ..
            } => SPRING.sample(from, velocity, 0.0, (now - since).max(0.0) as f32),
        }
    }

    /// Holds the strip at `offset`: a finger dragging it (#137).
    pub(crate) fn drag_to(&mut self, offset: f32) {
        self.motion = Motion::Held { offset };
    }

    /// Lets go of the strip where it is at `start`, springing to 0 from there at `velocity` (#137).
    pub(crate) fn release(&mut self, velocity: f32, start: f64) {
        let (from, _) = self.sample(start);
        self.spring(from, velocity, start);
    }

    /// A turn of `pages` was accepted, and the spring takes it from `start`: the page on screen
    /// moved that many pages along the strip, so the offset shifts by as many page widths to keep
    /// the pixels still, and springs to 0 from there, keeping its velocity.
    ///
    /// The offset is clamped to one page either side (#135's decision 4: the strip trails the
    /// page on screen by at most one page, so it never shows one that isn't mounted). A second
    /// quick turn the same way always reaches the clamp: the page jumps by what's left of the
    /// last slide, then slides the last page, at the speed it had.
    pub(crate) fn rebase(&mut self, pages: isize, start: f64) -> Rebased {
        let (at, velocity) = self.sample(start);
        let shifted = at + pages as f32 * self.width;
        let from = shifted.clamp(-self.width, self.width);
        self.spring(from, velocity, start);
        Rebased {
            jump: from - shifted,
            velocity,
        }
    }

    fn spring(&mut self, from: f32, velocity: f32, since: f64) {
        let rest = since + f64::from(rest_after(from, velocity, REST_PIXELS / self.scale));
        self.motion = Motion::Springing {
            from,
            velocity,
            since,
            rest,
        };
    }

    /// When the spring is within half a device pixel of 0 for good, while it springs: the moment
    /// Rune's binding settles under `rest_within(0.5 / scale)` (its remaining position envelope,
    /// since rune#5483), or up to [`REST_STEP`] before it, never after. So the model never waits
    /// for a frame Rune doesn't draw.
    pub(crate) fn rest_at(&self) -> Option<f64> {
        match self.motion {
            Motion::Springing { rest, .. } => Some(rest),
            Motion::Held { .. } => None,
        }
    }

    /// Lands the strip at rest if it's springing and `now` is at or past [`Slide::rest_at`]. True
    /// when it landed.
    pub(crate) fn settle(&mut self, now: f64) -> bool {
        if self.rest_at().is_some_and(|due| now >= due) {
            self.snap();
            return true;
        }
        false
    }

    /// Whether it's at rest at 0.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn at_rest(&self) -> bool {
        self.motion == Motion::Held { offset: 0.0 }
    }

    /// Lands the strip at rest at once: a jump, a new layout, or the end of a slide.
    pub(crate) fn snap(&mut self) {
        self.motion = Motion::Held { offset: 0.0 };
    }
}

/// Seconds until a spring from `from` at `velocity` stays within `band` of 0 for good: the last
/// moment it's out of the band, found to within [`REST_STEP`] and never after it, so never after
/// Rune's `rest_within(band)` settles. `Spring::settling_duration_from` also waits for the
/// velocity to drop below 10 × `band` per second, frames later, so it's only the bound this
/// searches back from. Once per spring, not per frame.
fn rest_after(from: f32, velocity: f32, band: f32) -> f32 {
    let end = SPRING.settling_duration_from(from, velocity, 0.0, band);
    let out = |t: f32| SPRING.sample(from, velocity, 0.0, t).0.abs() > band;
    let mut t = end;
    while t > 0.0 && !out(t) {
        t -= REST_STEP;
    }
    t.max(0.0)
}

#[cfg(test)]
mod tests {
    use rune_motion::{AnimExt, Animated};

    use super::{REST_PIXELS, REST_STEP, Rebased, SPRING, Slide};

    /// An iPhone's page in portrait.
    const WIDTH: f32 = 390.0;
    const FRAME: f64 = 1.0 / 120.0;

    /// The offset at each 120 Hz frame from `from` (seconds) up to `to`.
    fn frames(slide: &Slide, from: f64, to: f64) -> Vec<(f64, f32)> {
        let n = ((to - from) / FRAME).round() as usize;
        (0..=n)
            .map(|k| {
                let t = from + k as f64 * FRAME;
                (t, slide.sample(t).0)
            })
            .collect()
    }

    /// The model's rest is within two 120 Hz frames of the last frame the page moved by half a
    /// device pixel or more (#135's "stops animating"), within half a device pixel of 0 for good
    /// from [`REST_STEP`] after it, and within 600 ms of the turn, at 1×, 2× and 3×, from rest
    /// and from a slide under way. And it comes no later than Rune's binding settles under
    /// `rest_within(0.5 / scale)` (`Strip::binding`), and at most [`REST_STEP`] before: the strip
    /// lands in the poll of a frame Rune draws anyway, so it needs no wake of its own.
    #[test]
    fn rest_within_half_a_device_pixel() {
        for scale in [1.0, 2.0, 3.0] {
            for already in [0.0, 0.08] {
                let band = REST_PIXELS / scale;
                let anim = SPRING.rest_within(band);
                let mut slide = Slide::new(WIDTH, scale);
                // Rune's binding, as `Strip` drives it: the page on screen is at `base + live`.
                let mut rune = Animated::new(0.0_f32);
                slide.rebase(1, 0.0);
                rune.animate_to(-WIDTH, anim, 0.0);
                let turned = already;
                if already > 0.0 {
                    // Back, mid-flight: it springs on from the other side, at the speed it had.
                    slide.rebase(-1, turned);
                    rune.animate_to(0.0, anim, turned);
                }
                let rest = slide.rest_at().expect("it springs");
                let settles = rune.settle_time();
                assert!(
                    rest <= settles && settles - rest <= f64::from(REST_STEP),
                    "{scale}×: the model rests at {rest}, Rune settles at {settles}"
                );
                let after: Vec<(f64, f32)> = frames(&slide, rest + f64::from(REST_STEP), rest + 0.5);
                assert!(
                    after.iter().all(|(_, x)| x.abs() <= band),
                    "{scale}×: out of the band after rest: {after:?}"
                );
                // The drawn edge on the device-pixel grid, frame by frame.
                let edges: Vec<(f64, f32)> = frames(&slide, turned, turned + 1.0)
                    .into_iter()
                    .map(|(t, x)| (t, (x * scale).round()))
                    .collect();
                let last_move = edges
                    .windows(2)
                    .rfind(|w| (w[1].1 - w[0].1).abs() >= 0.5)
                    .map(|w| w[1].0)
                    .expect("it moved");
                let first_still = edges.iter().find(|(t, _)| *t >= rest).expect("a frame at rest").0;
                let gap = ((first_still - last_move) / FRAME).round();
                assert!(gap <= 2.0, "{scale}×: at rest {gap} frames after the last move");
                assert!(first_still - turned <= 0.6, "{scale}×: {} s", first_still - turned);
            }
        }
    }

    /// A rebase keeps the pixels where they are: the new page on screen is drawn where it was as
    /// the old one's neighbour, at the same speed, whichever way and wherever the slide was.
    #[test]
    fn rebase_keeps_pixels_still() {
        let mut slide = Slide::new(WIDTH, 2.0);
        assert_eq!(
            slide.rebase(1, 1.0),
            Rebased {
                jump: 0.0,
                velocity: 0.0
            }
        );
        assert_eq!(slide.sample(1.0), (WIDTH, 0.0), "the next page sat a page to the right");
        let (at, v) = slide.sample(1.1);
        assert!(at > 0.0 && at < WIDTH && v < 0.0, "it springs to 0: {at} at {v}");
        // Back the other way, mid-flight: the old page comes back from the left, still moving.
        let before = slide.sample(1.1);
        assert_eq!(
            slide.rebase(-1, 1.1),
            Rebased {
                jump: 0.0,
                velocity: before.1
            }
        );
        let after = slide.sample(1.1);
        assert!((after.0 - (before.0 - WIDTH)).abs() < 1e-3, "{after:?} vs {before:?}");
        assert!((after.1 - before.1).abs() < 1e-3, "{after:?} vs {before:?}");
    }

    /// A turn mid-flight retargets from where the strip is, at its velocity, and the slide still
    /// comes to rest on the latest page, never more than a page out on the way: no turn waits for
    /// the last one's slide to end.
    #[test]
    fn retarget_mid_flight() {
        let mut slide = Slide::new(WIDTH, 3.0);
        slide.rebase(1, 0.0);
        let first_rest = slide.rest_at().unwrap();
        let (at, v) = slide.sample(0.1);
        assert!(v < 0.0, "under way: {v}");
        assert_eq!(slide.rebase(-1, 0.1), Rebased { jump: 0.0, velocity: v });
        let (now_at, now_v) = slide.sample(0.1);
        assert!((now_at - (at - WIDTH)).abs() < 1e-3 && (now_v - v).abs() < 1e-3);
        let rest = slide.rest_at().unwrap();
        assert!(rest > first_rest, "the second turn rests later: {rest} vs {first_rest}");
        let path = frames(&slide, 0.1, rest);
        assert!(path.iter().all(|(_, x)| x.abs() <= WIDTH), "{path:?}");
        assert!(!slide.settle(rest - FRAME));
        assert!(slide.settle(rest));
        assert_eq!(slide.sample(rest + 1.0), (0.0, 0.0));
        assert_eq!(slide.rest_at(), None, "at rest it asks for nothing");
    }

    /// The offset never goes past one page either side (#135's decision 4): a second quick turn
    /// the same way jumps by what was left of the last slide, and springs on from a page away at
    /// the speed it had, in the same step.
    #[test]
    fn offset_clamped_to_one_page() {
        let mut slide = Slide::new(WIDTH, 2.0);
        slide.rebase(1, 0.0);
        let (at, v) = slide.sample(0.03);
        assert_eq!(
            slide.rebase(1, 0.03),
            Rebased {
                jump: WIDTH - (at + WIDTH),
                velocity: v
            }
        );
        let (from, launched) = slide.sample(0.03);
        assert!(
            from == WIDTH && (launched - v).abs() < 1e-2,
            "{from} at {launched}, not {v}"
        );
        assert!(slide.rest_at().is_some());
        // And the other way.
        let mut slide = Slide::new(WIDTH, 2.0);
        slide.rebase(-1, 0.0);
        assert_eq!(slide.rebase(-1, 0.0).jump, WIDTH);
        assert_eq!(slide.sample(0.0).0, -WIDTH);
    }
}
