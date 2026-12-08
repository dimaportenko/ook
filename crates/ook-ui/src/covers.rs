//! The library's decoded covers (#110): each book's art, decoded on the library worker
//! (`import`) to fill its cell at the display's scale, and kept in memory for the library screen.
//!
//! **Keyed on the cover's file name**, never the book's id (#118's review): re-importing a book
//! writes its cover under a new name, so new art is decoded for it, and a name is never reused.
//!
//! **Which covers are decoded.** Each cover reports where it's laid out (window points, after the
//! grid's scroll) and the grid reports its viewport; a cover is *near* when it's within one
//! viewport's height of the viewport, above or below. Only near covers are asked for, so a big
//! library costs only what's on screen and around it, and a scroll finds the next covers decoded.
//!
//! **Sizes.** A cover is decoded to the cell's size in device pixels (points × scale). A decoded
//! cover serves its cell while it's at least the cell's size and at most a quarter bigger: a
//! bigger cell (a wider window, a 3× display) is decoded again, since growing a raster blurs it,
//! but a cell up to a fifth smaller (the iPhone turning to landscape: 171 to 162 pt) shrinks the
//! one it has. A window resized by dragging asks for many sizes; the worker decodes only the
//! latest of each cover (`import`).
//!
//! **Memory.** The decoded covers are bounded by [`BUDGET`]. Only the covers on screen (in the
//! grid's viewport) are kept whatever it costs, so a window showing more art than the budget goes
//! over it by what's on screen and no more (#126's review: the near ring was kept too, three
//! viewports of art). Past the budget the other covers go, least recently near first, and a near
//! cover off screen is asked for only while the art kept, the decodes out and its own fit the
//! budget, so the ring isn't decoded only to be dropped. A memory warning drops every cover
//! that isn't on screen: with a book open, every one (#102), and they're decoded again when the
//! library shows.

use std::collections::{HashMap, HashSet};

use ook_layout::{ImageBox, Raster};
use rune::Pixels;

use crate::import::Decoded;

/// The most decoded cover pixels kept, in bytes: about 40 of the iPhone's 3× covers (513×770 px,
/// 1.6 MB each) or 100 of a Mac's at 2× (321×482 px, 0.6 MB).
pub(crate) const BUDGET: usize = 64 << 20;

/// One cover's art, decoded for a cell of `size`.
struct Entry {
    pixels: Pixels,
    size: ImageBox,
    bytes: usize,
    /// When it was last near, in [`Covers::tick`]s.
    used: u64,
}

pub(crate) struct Covers {
    entries: HashMap<String, Entry>,
    /// Decodes asked for and not answered: the latest size asked for each cover.
    asked: HashMap<String, ImageBox>,
    /// Covers that can't be had (gone, corrupt, too large): the placeholder, and not asked again.
    failed: HashSet<String>,
    /// Where each cover was last laid out, and its cell in device pixels.
    laid_out: HashMap<String, ([f32; 4], ImageBox)>,
    /// The grid's viewport, in window points.
    viewport: Option<[f32; 4]>,
    bytes: usize,
    /// The most bytes kept: [`BUDGET`].
    budget: usize,
    tick: u64,
}

impl Default for Covers {
    fn default() -> Covers {
        Covers::with_budget(BUDGET)
    }
}

impl Covers {
    pub(crate) fn with_budget(budget: usize) -> Covers {
        Covers {
            entries: HashMap::new(),
            asked: HashMap::new(),
            failed: HashSet::new(),
            laid_out: HashMap::new(),
            viewport: None,
            bytes: 0,
            budget,
            tick: 0,
        }
    }

    /// The art to draw for the cover `name`, if it's decoded (for any size: a cell being
    /// decoded again shows the art it had meanwhile).
    pub(crate) fn pixels(&self, name: &str) -> Option<&Pixels> {
        self.entries.get(name).map(|e| &e.pixels)
    }

    /// The cover `name` is laid out at `rect` (window points), `scale` device pixels a point.
    /// Returns whether it's near the viewport and its art needs decoding: the size to ask for.
    pub(crate) fn laid_out(&mut self, name: &str, rect: [f32; 4], scale: f32) -> Option<ImageBox> {
        let size = ImageBox::new(
            (rect[2] * scale).round().max(1.0) as u32,
            (rect[3] * scale).round().max(1.0) as u32,
        );
        self.laid_out.insert(name.to_owned(), (rect, size));
        self.tick += 1;
        self.want(name)
    }

    /// The grid's viewport is `rect`: returns the near covers whose art needs decoding.
    pub(crate) fn viewport(&mut self, rect: [f32; 4]) -> Vec<(String, ImageBox)> {
        self.viewport = Some(rect);
        self.tick += 1;
        self.wants()
    }

    /// Every near cover whose art needs decoding, and the size to ask for.
    pub(crate) fn wants(&mut self) -> Vec<(String, ImageBox)> {
        let names: Vec<String> = self.laid_out.keys().cloned().collect();
        names
            .into_iter()
            .filter_map(|name| self.want(&name).map(|size| (name, size)))
            .collect()
    }

    /// Whether the cover `name` is near and needs decoding: the size to ask for. Marks a near
    /// one used, and the size asked.
    fn want(&mut self, name: &str) -> Option<ImageBox> {
        let &(rect, size) = self.laid_out.get(name)?;
        if !self.near(rect) || self.failed.contains(name) {
            return None;
        }
        if let Some(entry) = self.entries.get_mut(name) {
            entry.used = self.tick;
            if serves(entry.size, size) {
                return None;
            }
        }
        if self.asked.get(name).is_some_and(|&asked| serves(asked, size)) {
            return None;
        }
        // Off screen, it's asked for only if it fits the budget beside what's kept and asked.
        if !self.on_screen(rect) {
            let asked: usize = self.asked.values().map(|&s| bytes_of(s)).sum();
            let replaced = self.entries.get(name).map_or(0, |e| e.bytes);
            if self.bytes - replaced + asked + bytes_of(size) > self.budget {
                return None;
            }
        }
        self.asked.insert(name.to_owned(), size);
        Some(size)
    }

    /// Whether a cover laid out at `rect` shows in the grid's viewport.
    fn on_screen(&self, [_, y, _, h]: [f32; 4]) -> bool {
        let Some([_, top, _, height]) = self.viewport else {
            return false;
        };
        y + h > top && y < top + height
    }

    fn is_on_screen(&self, name: &str) -> bool {
        self.laid_out.get(name).is_some_and(|&(rect, _)| self.on_screen(rect))
    }

    /// Whether a cover laid out at `rect` is within a viewport's height of the viewport.
    fn near(&self, [_, y, _, h]: [f32; 4]) -> bool {
        let Some([_, top, _, height]) = self.viewport else {
            return false;
        };
        y + h >= top - height && y <= top + 2.0 * height
    }

    /// Takes in what the worker decoded. True when a cover's art changed.
    pub(crate) fn took(&mut self, decoded: Vec<Decoded>) -> bool {
        let mut changed = false;
        for Decoded { name, size, raster } in decoded {
            // Superseded: the later decode is still asked for.
            let Some(raster) = raster else { continue };
            // Asked for no more (a memory warning, the book removed): dropped.
            let Some(&asked) = self.asked.get(&name) else { continue };
            if asked == size {
                self.asked.remove(&name);
            }
            match raster {
                Ok(_) if self.outdated(&name, size) => {}
                Ok(raster) => {
                    self.insert(name, size, raster);
                    changed = true;
                }
                Err(e) => {
                    log::warn!("the cover {name} can't be shown: {e}");
                    self.asked.remove(&name);
                    changed |= self.remove(&name);
                    self.failed.insert(name);
                }
            }
        }
        if changed {
            self.evict();
        }
        changed
    }

    /// Whether art decoded for `size` is for a cell the cover `name` has left, while the art it
    /// has serves the one it's in (a window resized back before the decode landed): then the
    /// art it has stays.
    fn outdated(&self, name: &str, size: ImageBox) -> bool {
        let Some(&(_, cell)) = self.laid_out.get(name) else {
            return false;
        };
        !serves(size, cell) && self.entries.get(name).is_some_and(|e| serves(e.size, cell))
    }

    fn insert(&mut self, name: String, size: ImageBox, raster: Raster) {
        let Raster { width, height, rgba } = raster;
        let bytes = rgba.len();
        self.remove(&name);
        self.bytes += bytes;
        let entry = Entry {
            pixels: Pixels::from_rgba(width, height, rgba),
            size,
            bytes,
            used: self.tick,
        };
        self.entries.insert(name, entry);
    }

    fn remove(&mut self, name: &str) -> bool {
        let Some(entry) = self.entries.remove(name) else {
            return false;
        };
        self.bytes -= entry.bytes;
        true
    }

    /// Drops the covers least recently near until the rest fit [`BUDGET`]; those on screen stay.
    fn evict(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        let mut far: Vec<(u64, String)> = (self.entries.iter())
            .filter(|(name, _)| !self.is_on_screen(name))
            .map(|(name, e)| (e.used, name.clone()))
            .collect();
        far.sort();
        for (_, name) in far {
            if self.bytes <= self.budget {
                break;
            }
            self.remove(&name);
        }
    }

    /// The library screen went (a book opened): no cover is laid out or near until it shows
    /// again and its covers report where they are.
    pub(crate) fn hide(&mut self) {
        self.laid_out.clear();
        self.viewport = None;
    }

    /// Keeps only the covers named in `names` (the books listed now): a removed book's art, or a
    /// re-imported book's old art, goes.
    pub(crate) fn keep(&mut self, names: &HashSet<&str>) {
        let gone: Vec<String> = (self.entries.keys())
            .filter(|n| !names.contains(n.as_str()))
            .cloned()
            .collect();
        for name in gone {
            self.remove(&name);
        }
        self.laid_out.retain(|n, _| names.contains(n.as_str()));
        self.asked.retain(|n, _| names.contains(n.as_str()));
    }

    /// A memory warning: drops every cover that isn't on screen, and forgets the decodes asked
    /// for them, so what they bring back isn't kept. True when it dropped art.
    pub(crate) fn trim(&mut self) -> bool {
        let off: Vec<String> = (self.entries.keys())
            .filter(|n| !self.is_on_screen(n))
            .cloned()
            .collect();
        let dropped = !off.is_empty();
        for name in off {
            self.remove(&name);
        }
        let asked: Vec<String> = self.asked.keys().filter(|n| !self.is_on_screen(n)).cloned().collect();
        for name in asked {
            self.asked.remove(&name);
        }
        dropped
    }

    /// The decoded covers' bytes, and those of the covers on screen (the tests' memory bound).
    #[cfg(feature = "testing")]
    pub(crate) fn footprint(&self) -> (usize, usize) {
        let on_screen = (self.entries.iter())
            .filter(|(name, _)| self.is_on_screen(name))
            .map(|(_, e)| e.bytes)
            .sum();
        (self.bytes, on_screen)
    }

    /// The worker died with decodes owed: forgets them (the near covers are then asked for
    /// again by [`Covers::wants`]).
    pub(crate) fn lost(&mut self) {
        self.asked.clear();
    }

    /// Whether any decode is asked for and unanswered (`--snap --settle` waits for them).
    pub(crate) fn decoding(&self) -> bool {
        !self.asked.is_empty()
    }
}

/// The bytes of a cover decoded for `size` (RGBA).
fn bytes_of(size: ImageBox) -> usize {
    size.width as usize * size.height as usize * 4
}

/// Whether art decoded for a cell of `have` serves a cell of `want`: at least as big, and at most
/// a quarter bigger.
fn serves(have: ImageBox, want: ImageBox) -> bool {
    have.width >= want.width && have.width * 4 <= want.width * 5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid's viewport 100 pt high at the top of the window, and a 10×15 pt cell at 2×.
    const VIEWPORT: [f32; 4] = [0.0, 0.0, 100.0, 100.0];
    const CELL: ImageBox = ImageBox::new(20, 30);

    fn cell_at(y: f32) -> [f32; 4] {
        [0.0, y, 10.0, 15.0]
    }

    /// A raster of `size`, as the worker decodes it.
    fn decoded(name: &str, size: ImageBox) -> Decoded {
        Decoded {
            name: name.into(),
            size,
            raster: Some(Ok(Raster {
                width: size.width,
                height: size.height,
                rgba: vec![0; (size.width * size.height * 4) as usize],
            })),
        }
    }

    /// Only covers within a viewport's height of the viewport are asked for (the memory bound
    /// costs what's on screen and around it), and a cover asked for isn't asked again while its
    /// decode is out.
    #[test]
    fn only_covers_near_the_viewport_are_asked_for() {
        let mut covers = Covers::default();
        assert_eq!(
            covers.laid_out("on-screen", cell_at(50.0), 2.0),
            None,
            "no viewport yet"
        );
        // Near reaches a viewport's height below the viewport's bottom (100 + 100).
        covers.laid_out("just-below", cell_at(190.0), 2.0);
        covers.laid_out("far-below", cell_at(210.0), 2.0);
        covers.laid_out("far-above", cell_at(-120.0), 2.0);
        let mut asked = covers.viewport(VIEWPORT);
        asked.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(asked, [("just-below".to_owned(), CELL), ("on-screen".to_owned(), CELL)]);
        assert_eq!(covers.laid_out("on-screen", cell_at(40.0), 2.0), None, "asked twice");
        // Scrolled up by 200 pt: the one below comes near.
        assert_eq!(covers.laid_out("far-below", cell_at(110.0), 2.0), Some(CELL));
    }

    /// Art decoded for a cell serves it while the cell is no bigger and at most a fifth smaller
    /// (the iPhone turning to landscape keeps its art); a bigger cell or a scale up asks again.
    #[test]
    fn a_bigger_cell_is_decoded_again_and_a_slightly_smaller_one_is_not() {
        let mut covers = Covers::default();
        covers.viewport(VIEWPORT);
        assert_eq!(
            covers.laid_out("art", [0.0, 0.0, 171.0, 256.5], 3.0),
            Some(ImageBox::new(513, 770))
        );
        assert!(covers.took(vec![decoded("art", ImageBox::new(513, 770))]));
        assert_eq!(covers.laid_out("art", [0.0, 0.0, 161.5, 242.0], 3.0), None, "landscape");
        assert_eq!(
            covers.laid_out("art", [0.0, 0.0, 171.0, 256.5], 3.0),
            None,
            "portrait again"
        );
        assert_eq!(
            covers.laid_out("art", [0.0, 0.0, 120.0, 180.0], 3.0),
            Some(ImageBox::new(360, 540)),
            "a third smaller"
        );
        // Back to the size it has art for while the smaller decode is out: that art serves, and
        // the smaller one is dropped when it lands.
        assert_eq!(covers.laid_out("art", [0.0, 0.0, 171.0, 256.5], 3.0), None);
        assert!(
            !covers.took(vec![decoded("art", ImageBox::new(360, 540))]),
            "smaller art replaced it"
        );
        assert_eq!(covers.entries["art"].size, ImageBox::new(513, 770));
        assert_eq!(
            covers.laid_out("art", [0.0, 0.0, 172.0, 258.0], 3.0),
            Some(ImageBox::new(516, 774)),
            "a point wider"
        );
    }

    /// A cover that can't be had (gone, corrupt, too large) keeps the placeholder and isn't
    /// asked for again as the grid moves; a re-import gives it a new name, which is.
    #[test]
    fn a_cover_that_cant_be_had_isnt_asked_for_again() {
        let mut covers = Covers::default();
        covers.viewport(VIEWPORT);
        assert_eq!(covers.laid_out("broken", cell_at(0.0), 2.0), Some(CELL));
        let failed = Decoded {
            name: "broken".into(),
            size: CELL,
            raster: Some(Err("the image can't be read".into())),
        };
        covers.took(vec![failed]);
        assert_eq!(covers.laid_out("broken", cell_at(30.0), 2.0), None);
        assert_eq!(covers.laid_out("broken", cell_at(30.0), 3.0), None, "asked again at 3×");
        assert!(!covers.decoding());
    }

    /// Past the budget the covers least recently near go first, and near ones are never dropped.
    #[test]
    fn past_the_budget_the_covers_least_recently_near_go() {
        let size = CELL.width as usize * CELL.height as usize * 4;
        let mut covers = Covers::with_budget(2 * size);
        covers.viewport(VIEWPORT);
        for (name, y) in [("a", 0.0), ("b", 20.0), ("c", 40.0)] {
            covers.laid_out(name, cell_at(y), 2.0);
        }
        // Scrolled: "a" goes far first, then "b".
        covers.laid_out("a", cell_at(500.0), 2.0);
        covers.laid_out("b", cell_at(520.0), 2.0);
        covers.took(vec![decoded("a", CELL), decoded("b", CELL), decoded("c", CELL)]);
        assert!(covers.pixels("a").is_none(), "the least recently near stayed");
        assert!(covers.pixels("b").is_some() && covers.pixels("c").is_some());
        // Every cover near and over the budget: none goes.
        covers.laid_out("b", cell_at(20.0), 2.0);
        covers.laid_out("a", cell_at(0.0), 2.0);
        covers.took(vec![decoded("a", CELL)]);
        assert!(
            ["a", "b", "c"].iter().all(|n| covers.pixels(n).is_some()),
            "a near cover was dropped"
        );
    }

    /// The 64 MiB is a bound on all but what's on screen (#126's review): a cover near the
    /// viewport but off screen is asked for only while it fits the budget beside the art kept and
    /// the decodes out, and it's dropped before anything on screen; a cover on screen is asked for
    /// and kept whatever it costs.
    #[test]
    fn off_screen_covers_are_asked_for_only_within_the_budget() {
        let size = CELL.width as usize * CELL.height as usize * 4;
        let mut covers = Covers::with_budget(2 * size);
        covers.viewport(VIEWPORT);
        assert_eq!(covers.laid_out("a", cell_at(0.0), 2.0), Some(CELL), "on screen");
        assert_eq!(
            covers.laid_out("ring-1", cell_at(150.0), 2.0),
            Some(CELL),
            "fits beside a"
        );
        assert_eq!(
            covers.laid_out("ring-2", cell_at(170.0), 2.0),
            None,
            "a third would pass the budget"
        );
        covers.took(vec![decoded("a", CELL), decoded("ring-1", CELL)]);
        assert_eq!(
            covers.laid_out("b", cell_at(20.0), 2.0),
            Some(CELL),
            "on screen, over the budget"
        );
        covers.took(vec![decoded("b", CELL)]);
        assert!(covers.pixels("ring-1").is_none(), "the ring was kept over the budget");
        assert!(covers.pixels("a").is_some() && covers.pixels("b").is_some());
        assert_eq!(covers.footprint(), (2 * size, 2 * size));
    }

    /// A memory warning keeps only the near covers' art, and a decode still out for a far one
    /// is dropped when it lands; with the library hidden (a book open) none is near.
    #[test]
    fn a_memory_warning_keeps_only_near_art() {
        let mut covers = Covers::default();
        covers.viewport(VIEWPORT);
        covers.laid_out("near", cell_at(0.0), 2.0);
        covers.laid_out("far", cell_at(50.0), 2.0);
        covers.laid_out("late", cell_at(60.0), 2.0);
        covers.took(vec![decoded("near", CELL), decoded("far", CELL)]);
        covers.laid_out("far", cell_at(900.0), 2.0);
        covers.laid_out("late", cell_at(900.0), 2.0);
        covers.trim();
        assert!(covers.pixels("near").is_some() && covers.pixels("far").is_none());
        assert!(!covers.took(vec![decoded("late", CELL)]), "a dropped decode was kept");
        assert!(!covers.decoding());
        covers.hide();
        covers.trim();
        assert!(covers.pixels("near").is_none(), "a hidden library kept its art");
    }

    /// A book removed, or re-imported (its cover under a new name), takes its old art with it.
    #[test]
    fn art_of_covers_no_longer_listed_goes() {
        let mut covers = Covers::default();
        covers.viewport(VIEWPORT);
        covers.laid_out("old", cell_at(0.0), 2.0);
        covers.laid_out("kept", cell_at(20.0), 2.0);
        covers.took(vec![decoded("old", CELL), decoded("kept", CELL)]);
        covers.keep(&HashSet::from(["kept"]));
        assert!(covers.pixels("old").is_none() && covers.pixels("kept").is_some());
        assert_eq!(covers.bytes, CELL.width as usize * CELL.height as usize * 4);
    }
}
