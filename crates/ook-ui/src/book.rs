//! The book view's model: the page strip (#12). The current chapter and its two neighbours are
//! laid out on a worker thread (ADR-0001), handed back through a channel and Rune's `Waker`,
//! with the pages around the current one rasterized there too and shown as `Pixels`.
//!
//! Each page also gets one glyph-less text layer per block it shows ([`BlockText`]), for
//! selection, copy and accessibility (#23), and an [`ImageLayer`] per image a screen reader
//! reads or a press follows (#184), among them in document order ([`PageLayers`]).
//!
//! The worker owns the publication, the book engine and the [`ChapterCache`]. The UI thread only
//! sends it the viewport, the chapter to centre on and the pages it wants drawn, and receives
//! finished chapters and rasters, so it never waits on layout or rasterizing.
//!
//! Turns go through the [`Navigator`] over spots `(spine index, page)`. A turn into a chapter
//! that isn't laid out yet is accepted and awaited: the old page stays until the chapter lands.
//!
//! The reading position is a spine index and a text anchor held here (ADR-0003). Only
//! navigation sets it: opening the book (on a library book's stored position, #108), page turns
//! and jumps (the ToC). A new layout lands on `page_of(anchor)` and leaves it alone, so any number
//! of resizes or typography changes can't drift it.
//!
//! A typography change (#204) is a new layout key, as a resize is: the worker lays out only
//! under the newest, the current chapter first, by restyling each window chapter's kept,
//! settings-free blocks (ADR-0002) rather than parsing it again. The page on screen keeps its
//! pixels until its page under the new key is drawn.

use std::collections::{HashMap, VecDeque};
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;
#[cfg(feature = "testing")]
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use ook_core::{
    BookPage, Move, Navigator, Position, Publication, ReadingSettings, Spot, Target, TextAnchor, Theme, TocEntry,
    Typography, chapter_label, toc::entry_index_for_spine,
};
use ook_layout::{
    BookFonts, Chapter, ChapterCache, ContentDocument, Count, LayoutKey, PackedRaster, Page, Raster, RasterContext,
    ReaderEngine, StyledDocument, StylesheetCache, Viewport, raster,
};
use rune::{Pixels, PositionedText, TextSelection, Waker};

use crate::Source;
use crate::counter::{Counted, Counter};
use crate::gate::Gate;

/// What to open and where: a loose book from the command line, or a library book's managed
/// copy with its stored reading position (#108).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub source: Source,
    /// The spine index to open, or `None` for the first spine document: a book opens on its cover
    /// now that a cover page draws (#182, the user's decision 6 on #180).
    pub spine: Option<usize>,
    /// The stored reading position to land on, which wins over `spine`. Its anchor is committed
    /// unchanged once it lands (no ratchet); one that names nothing in its chapter lands on the
    /// chapter's start, and a spine index past the book's end opens as if there were none
    /// (ADR-0003, #58). That book-start landing differs from what's stored, so its first save
    /// overwrites the stale row; an anchor naming nothing is committed as it is, and stays.
    pub position: Option<Position>,
}

/// How many pages either side of the current one stay mounted, and rasterized (#25), counted
/// along the strip: on a chapter's last page, the next chapter's first two.
const MOUNTED: usize = 2;

/// How long a resize has to pause before the chapters are laid out again (#13): until then the
/// old pages stay.
const RESIZE_DEBOUNCE: f64 = 0.150;

/// How long a book may load before the view says "Opening…" (#130), in seconds on the app's
/// clock: a quick open never flashes it.
pub(crate) const OPENING_AFTER: f64 = 0.3;

/// What [`Book::watch_opening`] asks of the app.
#[derive(Debug, PartialEq)]
pub(crate) enum OpeningWatch {
    Nothing,
    /// Wake the app at this time.
    Arm(f64),
    /// The time has come: run the view.
    Show,
    /// The book isn't loading any more: drop the wake.
    Cancel,
}

/// What the book view knows about its publication.
#[derive(Clone, Debug)]
pub enum Status {
    /// Opening the publication or laying out the first chapter.
    Loading,
    Ready,
    /// The publication couldn't be opened, or the layout worker died (#129). The book view
    /// shows the message and the way back. (A chapter that fails to parse is a page saying so,
    /// in the strip, and the worker goes on.)
    Failed(String),
}

/// What following a link did ([`Book::follow_link`]).
#[derive(Debug, PartialEq)]
pub enum Followed {
    /// It jumped to a place in the book.
    Jumped,
    /// It's not the book's: an `href` for the platform to open, or refuse.
    Open(String),
    /// Nothing to follow.
    Nothing,
}

/// When each step of a book's first open happened (#182), on the wall clock: the reader waits
/// from [`Book::open`] to the first frame that draws the landed page with its pixels (#180's
/// first-open budget), and each sub-span is either the worker's own work or a wait between its
/// steps. Recorded in test builds only (the `testing` feature); `just perf`'s `first_open_*` rows
/// read it. Each step keeps its first instant.
#[cfg(feature = "testing")]
#[derive(Clone, Debug, Default)]
pub struct FirstOpen {
    /// `Book::open` (UI thread).
    pub open: Option<std::time::Instant>,
    /// The worker has the publication open and knows where to land.
    pub publication_opened: Option<std::time::Instant>,
    /// The book's embedded fonts registered (#183): after `Opened` is sent, before the first
    /// layout.
    pub fonts_registered: Option<std::time::Instant>,
    /// The view took `Opened` in.
    pub opened_taken: Option<std::time::Instant>,
    /// The worker got the view's first `Job::Layout`.
    pub layout_received: Option<std::time::Instant>,
    /// `paginate` done for the chapter opened at.
    pub paginated: Option<std::time::Instant>,
    /// Its text layers built and `Laid` sent.
    pub laid_sent: Option<std::time::Instant>,
    /// The view took `Laid` in and landed: "Opening…" clears here (`Book::go`, #130).
    pub landed: Option<std::time::Instant>,
    /// The worker got the first `Job::Raster` (the landed page's: the nearest is asked first).
    pub raster_received: Option<std::time::Instant>,
    /// That raster done, its images decoded.
    pub rastered: Option<std::time::Instant>,
    /// The view took the landed page's `Drawn` in.
    pub drawn_taken: Option<std::time::Instant>,
    /// The first view run that put the landed page's pixels on it: the frame that draws it.
    pub frame: Option<std::time::Instant>,
}

/// When each step of a theme change happened (#203), on the wall clock: the reader waits from the
/// Theme option's release to the first frame that draws the page on screen in the new theme
/// (with the chrome, by the atomic swap). The app records the release, the save and the kit;
/// the book and its worker the rest. Test builds only (the `testing` feature), for #207's
/// device reading; each step keeps its first instant, and a new change starts it again.
#[cfg(feature = "testing")]
#[derive(Clone, Debug, Default)]
pub struct ThemeChange {
    /// The theme changed to.
    pub theme: Theme,
    /// The option's release: the change's handler ran (UI thread).
    pub release: Option<std::time::Instant>,
    /// The settings saved.
    pub saved: Option<std::time::Instant>,
    /// The new theme's kit built.
    pub kit: Option<std::time::Instant>,
    /// The worker got the first `Job::Raster` in the new theme (the page on screen's: it's asked
    /// first).
    pub raster_received: Option<std::time::Instant>,
    /// That raster done.
    pub rastered: Option<std::time::Instant>,
    /// The view took the page on screen's `Drawn` in the new theme: the swap.
    pub drawn_taken: Option<std::time::Instant>,
    /// The first view run that put the page's new pixels on it: the frame that draws the swap.
    pub frame: Option<std::time::Instant>,
}

/// When each step of a typography change happened (#204), on the wall clock: the reader waits
/// from the stepper's release to the first frame that draws the page on screen re-laid out and
/// landed on the reading position, its new pixels included. The app records the release and the
/// save; the book and its worker the rest, for the change's layout (`generation`) and the chapter
/// on screen. Test builds only (the `testing` feature), for #207's device reading; each step
/// keeps its first instant, and a new change starts it again.
#[cfg(feature = "testing")]
#[derive(Clone, Debug, Default)]
pub struct TypographyChange {
    /// The layout the change asked for.
    pub generation: u64,
    /// The stepper's release: the change's handler ran (UI thread).
    pub release: Option<std::time::Instant>,
    /// The settings saved.
    pub saved: Option<std::time::Instant>,
    /// The worker got the change's `Job::Layout`.
    pub layout_received: Option<std::time::Instant>,
    /// The settings written into the chapter's kept blocks (`apply`, the restyle's first step).
    pub applied: Option<std::time::Instant>,
    /// The chapter typeset and paginated.
    pub paginated: Option<std::time::Instant>,
    /// Its text layers built and `Laid` sent.
    pub laid_sent: Option<std::time::Instant>,
    /// The view took `Laid` in and landed on `page_of(anchor)`.
    pub landed: Option<std::time::Instant>,
    /// The worker got the landed page's `Job::Raster`.
    pub raster_received: Option<std::time::Instant>,
    /// That raster done.
    pub rastered: Option<std::time::Instant>,
    /// The view took its `Drawn` in.
    pub drawn_taken: Option<std::time::Instant>,
    /// The first view run that put the landed page's new pixels on it.
    pub frame: Option<std::time::Instant>,
}

/// Records the instant of a typography change's step under layout `generation`, once (test
/// builds): a step of an older layout records nothing.
#[cfg(feature = "testing")]
fn mark_typography(
    timings: &std::sync::Mutex<TypographyChange>,
    generation: u64,
    step: impl FnOnce(&mut TypographyChange) -> &mut Option<std::time::Instant>,
) {
    let now = std::time::Instant::now();
    let mut t = timings.lock().unwrap_or_else(|e| e.into_inner());
    if t.generation == generation {
        step(&mut t).get_or_insert(now);
    }
}

/// Records the instant of a theme change's step for `theme`, once (test builds): a step of an
/// older change (a raster the worker was already making) records nothing.
#[cfg(feature = "testing")]
fn mark_theme(
    timings: &std::sync::Mutex<ThemeChange>,
    theme: Theme,
    step: impl FnOnce(&mut ThemeChange) -> &mut Option<std::time::Instant>,
) {
    let now = std::time::Instant::now();
    let mut t = timings.lock().unwrap_or_else(|e| e.into_inner());
    if t.theme == theme {
        step(&mut t).get_or_insert(now);
    }
}

/// Records the instant of a first-open step, once (test builds).
#[cfg(feature = "testing")]
fn mark(timings: &std::sync::Mutex<FirstOpen>, step: impl FnOnce(&mut FirstOpen) -> &mut Option<std::time::Instant>) {
    let now = std::time::Instant::now();
    let mut t = timings.lock().unwrap_or_else(|e| e.into_inner());
    step(&mut t).get_or_insert(now);
}

/// A publication as one page strip: up to three laid-out chapters, from a worker.
pub struct Book {
    jobs: Sender<Job>,
    updates: Receiver<Update>,
    status: Status,
    /// The tests' hold on neighbour layouts (never set in production).
    gate: Option<Gate>,
    /// The tests' hold on rasters (never set in production): while closed the worker draws
    /// nothing, and none is owed.
    raster_hold: Option<Gate>,
    /// The theme the pages are asked for in: the reader's, set at once on a change (#203).
    theme: Theme,
    /// The typography the chapters are laid out under (#204): the reader's, set at once on a
    /// change, which lays out the window again under a new key.
    typography: Typography,
    /// The theme the book view draws in: the old one after a change, until the page on screen's
    /// raster in the new one arrives, then the new one for the page, the paper and the chrome in
    /// one frame (the atomic swap). A page whose raster isn't in it counts as not drawn yet.
    shown: Theme,
    /// Where turns land, once the publication is open.
    nav: Option<Navigator>,
    /// The spine index the book opened at.
    opened_at: usize,
    /// The spine's content documents' zip paths: its length, and for resolving a link's `href`
    /// (#181).
    spine: Vec<String>,
    /// The publication's ToC, from the worker, which owns the publication.
    toc: Vec<TocEntry>,
    /// The publication's title and first author (`Publication::byline`): a loose book's
    /// `{title}` and `{author}` for Ask AI (#268). Empty until it's open.
    byline: (String, Option<String>),
    /// The publication's first `dc:language` (`Publication::language`): the last language Speak's
    /// voice falls back to (slice 16, #387). `None` until it's open, or when the book has none.
    language: Option<String>,
    /// Each spine item's share of the scrubber's track before the book is counted (#362): by its
    /// content document's uncompressed size (`ook_core::scrub::shares`). Empty until it's open.
    shares: Vec<f64>,
    /// The chapter the worker's cache centres on: the awaited landing's, else the current
    /// spot's. Its window (it and its neighbours) is what's laid out.
    focus: usize,
    /// The chapters held: the focus window's, and the current spot's even outside it (the page
    /// left on screen while a far landing is awaited). The navigator knows exactly these
    /// chapters' page counts.
    chapters: HashMap<usize, Held>,
    /// The reading position: set by opening the book, by turns and by jumps, never by a layout.
    position: Option<Position>,
    /// The mounted pages' rasters. A page asked of the worker and not drawn yet is here too, so
    /// it's asked for once.
    rasters: HashMap<Spot, Slot>,
    /// The viewport and scale the book view was last laid out at, and how many layouts were
    /// asked for (each chapter records the one it was laid out under).
    viewport: Option<(Viewport, f32)>,
    generation: u64,
    /// A size the view took since, waiting for the resize to pause: it's laid out at the
    /// deadline (on the app's clock) unless it changes again first.
    resizing: Option<(Viewport, f32, f64)>,
    /// Whether the awaited landing is a turn's (not a jump's or the opening's): it slides when it
    /// lands (#135).
    turn_awaited: bool,
    /// Whether an awaited turn has landed since [`Book::take_landed_turn`] last asked.
    landed_turn: bool,
    /// When the book has been loading long enough to say so (the app's clock), set by the first
    /// poll that finds it loading; and whether that time has come (#130).
    opening_due: Option<f64>,
    opening_slow: bool,
    /// Each layout the worker sent, in order: its chapter and how many content documents the
    /// engine parsed for it (#174).
    #[cfg(feature = "testing")]
    parses: Vec<(usize, u64)>,
    /// The first open's steps (#182), shared with the worker.
    #[cfg(feature = "testing")]
    first_open: Arc<std::sync::Mutex<FirstOpen>>,
    /// The latest theme change's steps (#203), shared with the worker.
    #[cfg(feature = "testing")]
    theme_change: Arc<std::sync::Mutex<ThemeChange>>,
    /// The latest typography change's steps (#204), shared with the worker.
    #[cfg(feature = "testing")]
    typography_change: Arc<std::sync::Mutex<TypographyChange>>,
    /// The book's source, for the counter's own handle on it (#360). `None` for a failed book.
    source: Option<Source>,
    /// What wakes the app: the counter's, once its count is in.
    wake: Option<Waker>,
    /// The tests' hold on the counter (#360, never set in the apps): while closed no count starts.
    count_hold: Option<Gate>,
    /// The tests' hold between the counter's chapters (never set in the apps).
    count_between: Option<Gate>,
    /// The book's page count under layout `generation`, once it's in: each spine item's pages, and
    /// each ToC entry's page in its chapter (#375). Only the current layout's is ever used: a new
    /// key drops it, and takes it back from `counts` if that has one.
    counted: Option<(u64, Count)>,
    /// Whether the last [`Book::poll`] took in anything from the worker (a chapter, a raster, a
    /// landing), not counting the counter's count: what else that poll's commit may mount (#377).
    took_in: bool,
    /// The counts of the last [`COUNT_KEYS`] layout keys, least recently used first (#361), in
    /// memory only, so rotating back or undoing a font step shows the total at once. Everything
    /// goes when the book closes.
    counts: Vec<(LayoutKey, Count)>,
    /// The count under way, if any.
    counter: Option<Counter>,
    /// When a count may start under layout `generation`, on the app's clock: [`COUNT_QUIET`] after
    /// the first poll that found the page on screen drawn under it.
    count_due: Option<(u64, f64)>,
    /// The layout a count failed under: it isn't counted again until the key changes.
    count_failed: Option<u64>,
    /// Updates a test waited for, left for the next poll to take in ([`Book::wait_for_poll`]).
    #[cfg(feature = "testing")]
    waited: VecDeque<Update>,
    /// The layout worker's wakes, each counted once the app has had it, and the updates taken in:
    /// the worker sends an update and then wakes, so an update can be taken in before its wake
    /// (#431, [`Book::woken`]).
    #[cfg(feature = "testing")]
    layout_wakes: crate::testing::WakeProbe,
    #[cfg(feature = "testing")]
    taken: u64,
    /// The counter's wakes, counted (`testing::land_count` waits on one).
    #[cfg(feature = "testing")]
    count_wakes: crate::testing::WakeProbe,
    /// [`Book::count_wakes`] when the count under way started: its one wake is the next past it.
    #[cfg(feature = "testing")]
    count_wakes_at_start: u64,
    /// The threads of counters a new key dropped, for a test to join.
    #[cfg(feature = "testing")]
    dropped_counters: Vec<std::thread::JoinHandle<()>>,
}

/// How long the page on screen has to be drawn under a layout key, with no further change of key,
/// before the book is counted under it (#359 §1): so a count never competes with the first open,
/// a typography change or a live resize.
pub(crate) const COUNT_QUIET: f64 = 1.0;

/// How many layout keys' counts a book keeps (#359 §3): portrait and landscape under two settings.
const COUNT_KEYS: usize = 4;

/// What [`Book::watch_count`] asks of the app.
#[derive(Debug, PartialEq)]
pub(crate) enum CountWatch {
    Nothing,
    /// Wake the app at this time, to start the count.
    Arm(f64),
    /// No count is due any more: drop the wake.
    Cancel,
}

/// A laid-out chapter the book view holds.
struct Held {
    chapter: Arc<Chapter>,
    /// Each page's layers, by page index.
    layers: Vec<PageLayers>,
    /// The layout it was laid out under.
    generation: u64,
}

/// One block's lines on a page, as a text layer over the raster: the page's chars and rects
/// for that block, without the block's final line end. The layers tile the page in full-width
/// bands, so a press anywhere on it selects from the nearest block's nearest char (#47).
pub struct BlockText {
    /// The heading level (1–6) for an `h1`–`h6`, `None` for any other block.
    pub heading: Option<u32>,
    /// Where the layer sits, in page points: the page's full width, from the midpoint of the gap
    /// to the block above (or the page top) to the midpoint of the gap to the block below (or
    /// the page bottom).
    pub rect: [f32; 4],
    /// Where the layer's text starts in the page's text, in bytes (#219): a byte offset in the
    /// layer is that much further in the page.
    pub start: usize,
    /// The block's text and char boxes, relative to `rect`.
    pub text: PositionedText,
    /// Byte ranges in the layer's text of the soft wraps, which copying drops.
    pub soft_breaks: Vec<Range<usize>>,
    /// The link region pieces on this layer (#181): each one's byte range in the layer's text,
    /// and its region's index in the page's [`Page::links`].
    pub links: Vec<(Range<usize>, usize)>,
}

/// A page's layers over its raster: its block text layers in reading order, and the image
/// layers among them.
pub struct PageLayers {
    pub texts: Vec<BlockText>,
    /// In document order: each one goes before `texts[image.before]`, or after the last.
    pub images: Vec<ImageLayer>,
}

/// An image on a page that a screen reader reads or a press follows (#184): one with an `alt`,
/// or one in a link. An image with neither gets none.
pub struct ImageLayer {
    /// Its box in page points.
    pub rect: [f32; 4],
    /// What a screen reader reads: the image's `alt`.
    pub alt: Option<String>,
    /// For an image in a link, its region's index in the page's [`Page::links`].
    pub link: Option<usize>,
    /// How many of the page's text layers come before it in document order.
    pub before: usize,
}

/// What a raster is drawn from: on iOS its texture and a packed copy, if it's worth packing
/// ([`pack`], #233), else its bytes.
#[derive(Default)]
struct Picture {
    pixels: Pixels,
    /// `pixels` have a callback that unpacks a raster.
    reloads: bool,
}

/// A mounted page's raster.
struct Slot {
    picture: Picture,
    drawn: bool,
    /// The theme `pixels` are in, once drawn.
    theme: Theme,
    /// A raster in the book's theme that came while the view still shows the old one (a
    /// neighbour's, before the page on screen's): it takes `pixels`' place at the swap. It's
    /// always in the book's theme: rasters in any other are dropped as they come, and a change of
    /// theme drops the ones waiting (#211's review), so it needs no theme of its own.
    next: Option<Picture>,
    /// The theme it was last asked for in, so it's asked once per theme.
    asked: Option<Theme>,
    /// `pixels` are the page that was on screen before a re-pagination at the same page size in
    /// points (a typography change, or a change of scale alone, #204), kept over the page it landed on until that page is drawn: the
    /// reader never sees a blank page. It still owes its own raster.
    standin: bool,
}

impl Slot {
    fn asked() -> Slot {
        Slot {
            picture: Picture::default(),
            drawn: false,
            theme: Theme::default(),
            next: None,
            asked: None,
            standin: false,
        }
    }

    /// Whether this page has its raster in `theme` (the book's), on screen or waiting for the
    /// swap. A stand-in is another page's.
    fn has(&self, theme: Theme) -> bool {
        (self.drawn && !self.standin && self.theme == theme) || self.next.is_some()
    }
}

enum Job {
    /// Lay the focus window out at this size: the focus chapter first. It carries no focus:
    /// the worker keeps its own, from where the book opened and each `Focus` since, so the
    /// view's placeholder before `Opened` can't reach it (#125).
    Layout {
        viewport: Viewport,
        scale: f32,
        /// The reading settings that move text (#204): with the size and scale, the layout key.
        typography: Typography,
        generation: u64,
    },
    /// Centre on another chapter: lay out what its window lacks, and evict the rest.
    Focus(usize),
    Raster {
        spot: Spot,
        generation: u64,
        /// The theme to draw it in (#203): the raster's own, never the layout's.
        theme: Theme,
        /// The pages mounted when this was asked: the worker skips asks for pages that have
        /// gone by the time it gets to them.
        mounted: Vec<Spot>,
    },
    /// Drop the glyph cache (a memory warning).
    Trim,
    /// Look at the tests' gate again: it opened.
    #[cfg(feature = "testing")]
    Nudge,
}

enum Update {
    Opened {
        /// The spine's zip paths.
        spine: Vec<String>,
        /// Where opening lands: the stored position, else the start of the chapter opened.
        start: Position,
        toc: Vec<TocEntry>,
        byline: (String, Option<String>),
        language: Option<String>,
        /// Each spine item's uncompressed size, from the zip's central directory (#362).
        sizes: Vec<Option<u64>>,
    },
    Laid {
        spine_index: usize,
        generation: u64,
        chapter: Arc<Chapter>,
        layers: Vec<PageLayers>,
        /// How many content documents the engine parsed for this layout (#174).
        #[cfg(feature = "testing")]
        parses: u64,
    },
    Drawn {
        generation: u64,
        spot: Spot,
        theme: Theme,
        raster: Raster,
        /// Its packed copy, in a book whose pages live only as textures (#233).
        packed: Option<PackedRaster>,
    },
    Failed(String),
}

impl Book {
    /// Opens `opening`'s publication on a new worker thread, which calls `wake` whenever it has
    /// something for the UI. `gate` is the tests' hold on neighbour layouts (`None` in the apps).
    pub fn open(opening: Opening, gate: Option<Gate>, wake: Waker) -> Book {
        Book::open_held(opening, ReadingSettings::default(), false, gate, Holds::default(), wake)
    }

    /// As [`Book::open`], laid out and drawn under `settings`, with the tests' holds (none in the
    /// apps): on the
    /// opening itself, while closed the worker opens nothing and sends nothing, so a test can
    /// keep a book loading for as long as it likes without racing the worker (#130); and on the
    /// rasters (#203). With `gpu_only` (iOS), a page's raster is held as its texture and a packed
    /// copy, not as bytes too (#233, [`show`]).
    #[doc(hidden)]
    pub fn open_held(
        opening: Opening,
        settings: ReadingSettings,
        gpu_only: bool,
        gate: Option<Gate>,
        holds: Holds,
        wake: Waker,
    ) -> Book {
        let ReadingSettings { theme, typography } = settings;
        let Holds {
            opening: hold,
            rasters,
            count: count_hold,
            count_between,
        } = holds;
        #[cfg(feature = "testing")]
        let first_open = Arc::new(std::sync::Mutex::new(FirstOpen {
            open: Some(std::time::Instant::now()),
            ..FirstOpen::default()
        }));
        let (jobs, job_rx) = channel();
        let (update_tx, updates) = channel();
        let worker_gate = gate.clone();
        #[cfg(feature = "testing")]
        let theme_change = Arc::new(std::sync::Mutex::new(ThemeChange {
            theme,
            ..ThemeChange::default()
        }));
        #[cfg(feature = "testing")]
        let typography_change = Arc::new(std::sync::Mutex::new(TypographyChange::default()));
        let source = opening.source.clone();
        let counter_wake = wake.clone();
        #[cfg(feature = "testing")]
        let layout_wakes = crate::testing::WakeProbe::default();
        #[cfg(feature = "testing")]
        let wake = layout_wakes.wrap_after(wake);
        let worker_opening = WorkerOpening {
            opening,
            gpu_only,
            gate: worker_gate,
            hold,
            raster_hold: rasters.clone(),
            #[cfg(feature = "testing")]
            first_open: first_open.clone(),
            #[cfg(feature = "testing")]
            theme_change: theme_change.clone(),
            #[cfg(feature = "testing")]
            typography_change: typography_change.clone(),
        };
        std::thread::Builder::new()
            .name("ook-layout".into())
            .spawn(move || worker(worker_opening, job_rx, update_tx, wake))
            .expect("spawn the layout worker");
        let mut book = Book::with(jobs, updates, Status::Loading, gate);
        (book.theme, book.shown, book.raster_hold, book.typography) = (theme, theme, rasters, typography);
        #[cfg(feature = "testing")]
        let counter_wake = book.count_wakes.wrap(counter_wake);
        (book.source, book.wake, book.count_hold) = (Some(source), Some(counter_wake), count_hold);
        book.count_between = count_between;
        #[cfg(feature = "testing")]
        {
            book.layout_wakes = layout_wakes;
            book.first_open = first_open;
            book.theme_change = theme_change;
            book.typography_change = typography_change;
        }
        book
    }

    /// A book that failed before anything could be opened (a library row naming a file that
    /// can't be reached): no worker, just the message.
    pub(crate) fn failed(message: String, theme: Theme) -> Book {
        let (jobs, _) = channel();
        let (_, updates) = channel();
        let mut book = Book::with(jobs, updates, Status::Failed(message), None);
        (book.theme, book.shown) = (theme, theme);
        book
    }

    fn with(jobs: Sender<Job>, updates: Receiver<Update>, status: Status, gate: Option<Gate>) -> Book {
        Book {
            jobs,
            updates,
            status,
            gate,
            raster_hold: None,
            theme: Theme::default(),
            typography: Typography::default(),
            shown: Theme::default(),
            nav: None,
            opened_at: 0,
            spine: Vec::new(),
            toc: Vec::new(),
            byline: (String::new(), None),
            language: None,
            shares: Vec::new(),
            focus: 0,
            chapters: HashMap::new(),
            position: None,
            rasters: HashMap::new(),
            viewport: None,
            generation: 0,
            resizing: None,
            turn_awaited: false,
            landed_turn: false,
            opening_due: None,
            opening_slow: false,
            #[cfg(feature = "testing")]
            parses: Vec::new(),
            #[cfg(feature = "testing")]
            first_open: Arc::default(),
            #[cfg(feature = "testing")]
            theme_change: Arc::default(),
            #[cfg(feature = "testing")]
            typography_change: Arc::default(),
            source: None,
            wake: None,
            count_hold: None,
            count_between: None,
            counted: None,
            took_in: false,
            counts: Vec::new(),
            counter: None,
            count_due: None,
            count_failed: None,
            #[cfg(feature = "testing")]
            waited: VecDeque::new(),
            #[cfg(feature = "testing")]
            layout_wakes: crate::testing::WakeProbe::default(),
            #[cfg(feature = "testing")]
            taken: 0,
            #[cfg(feature = "testing")]
            count_wakes: crate::testing::WakeProbe::default(),
            #[cfg(feature = "testing")]
            count_wakes_at_start: 0,
            #[cfg(feature = "testing")]
            dropped_counters: Vec::new(),
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether the book has been loading for [`OPENING_AFTER`]. (The view matches the status
    /// first, so a failed or ready book never shows "Opening…" whatever this says.)
    pub fn slow_to_open(&self) -> bool {
        self.opening_slow
    }

    /// Runs the "Opening…" timer on the app's `clock`, once a poll (#130). It starts at the
    /// first poll that finds the book loading, and is cancelled once it isn't.
    pub(crate) fn watch_opening(&mut self, clock: f64) -> OpeningWatch {
        if !matches!(self.status, Status::Loading) {
            // Ready or failed: nothing is left to say, and the wake isn't left to fire a frame.
            return if self.opening_due.take().is_some() {
                OpeningWatch::Cancel
            } else {
                OpeningWatch::Nothing
            };
        }
        match self.opening_due {
            None => {
                let due = clock + OPENING_AFTER;
                self.opening_due = Some(due);
                OpeningWatch::Arm(due)
            }
            Some(due) if clock >= due && !self.opening_slow => {
                self.opening_slow = true;
                OpeningWatch::Show
            }
            Some(_) => OpeningWatch::Nothing,
        }
    }

    /// Runs the count's start on the app's `clock`, once a poll (#360): once the page on screen
    /// is drawn under the latest layout key, a wake [`COUNT_QUIET`] later; at that wake, if the
    /// key hasn't changed meanwhile (a change starts the wait again), the counter starts. Nothing
    /// is armed while the book is counted under this key, counting, failed to count under it, or
    /// held by the tests. (A live resize's own rule, no count until the window has been still for
    /// a second, is #361's.)
    pub(crate) fn watch_count(&mut self, clock: f64) -> CountWatch {
        if !self.count_wanted() {
            return if self.count_due.take().is_some() {
                CountWatch::Cancel
            } else {
                CountWatch::Nothing
            };
        }
        match self.count_due {
            Some((generation, due)) if generation == self.generation => {
                if clock >= due {
                    self.count_due = None;
                    self.start_count();
                }
                CountWatch::Nothing
            }
            _ => {
                let due = clock + COUNT_QUIET;
                self.count_due = Some((self.generation, due));
                CountWatch::Arm(due)
            }
        }
    }

    /// Whether a count under the latest layout key is wanted now: none is in, under way or failed
    /// under it, the tests don't hold it, and the page on screen is drawn under it with its own
    /// pixels (not a stand-in's, #204).
    fn count_wanted(&self) -> bool {
        let Some(spot) = self.spot() else { return false };
        let drawn = self
            .chapters
            .get(&spot.spine_index)
            .is_some_and(|h| h.generation == self.generation)
            && self.rasters.get(&spot).is_some_and(|r| r.drawn && !r.standin);
        matches!(self.status, Status::Ready)
            && drawn
            && self.counted.is_none()
            && self.counter.is_none()
            && self.count_failed != Some(self.generation)
            && self.count_hold.as_ref().is_none_or(Gate::is_open)
    }

    /// The latest layout's key: what the counter counts under and the cache is kept by.
    fn layout_key(&self) -> Option<LayoutKey> {
        let (viewport, scale) = self.viewport?;
        Some(LayoutKey {
            typography: self.typography,
            viewport,
            scale,
            font_set: 0,
        })
    }

    /// Takes the count the cache has for the latest key (the most recently used from now on), or
    /// leaves the book uncounted.
    fn recall_count(&mut self) {
        let Some(key) = self.layout_key() else { return };
        self.counted = self.counts.iter().position(|(k, _)| *k == key).map(|at| {
            let kept = self.counts.remove(at);
            let counts = kept.1.clone();
            self.counts.push(kept);
            (self.generation, counts)
        });
    }

    /// Keeps a count landed under the latest key (a cached key is never counted again), dropping
    /// the least recently used beyond [`COUNT_KEYS`].
    fn keep_count(&mut self, counts: Count) {
        let Some(key) = self.layout_key() else { return };
        self.counts.push((key, counts));
        if self.counts.len() > COUNT_KEYS {
            self.counts.remove(0);
        }
    }

    /// A memory warning (#361): a count under way stops, after its chapter, and starts again a
    /// quiet second later; the kept counts stay (16 KB for the longest book, its ToC's pages
    /// included). A count that had
    /// finished and not yet been taken in is taken in first, not thrown away. True when a counter
    /// was there, so the app runs a frame that arms the restart (the next poll waits the quiet
    /// second from itself: nothing is armed meanwhile).
    pub(crate) fn count_trimmed(&mut self) -> bool {
        let Some(mut counter) = self.counter.take() else {
            return false;
        };
        if let Counted::Done(counts) = counter.take()
            && counter.generation == self.generation
        {
            self.land(counter.generation, counts);
        }
        // Dropping the counter cancels it, after its chapter.
        #[cfg(feature = "testing")]
        self.dropped_counters.extend(counter.thread.take());
        true
    }

    /// A count landed under layout `generation` (the latest): kept for its key, checked against
    /// the chapters already laid out under it (debug builds), and the book's count.
    fn land(&mut self, generation: u64, counts: Count) {
        self.keep_count(counts.clone());
        self.check_held_chapters(&counts);
        self.counted = Some((generation, counts));
    }

    /// Debug builds: the chapters already laid out under the latest key agree with a count that
    /// just landed for it ([`cross_check`]).
    fn check_held_chapters(&self, counts: &Count) {
        if cfg!(debug_assertions) {
            for (spine_index, held) in self.chapters.iter().filter(|(_, h)| h.generation == self.generation) {
                cross_check(counts, &self.toc, *spine_index, &held.chapter);
            }
        }
    }

    /// Starts the counter under the latest layout key.
    fn start_count(&mut self) {
        let (Some(source), Some(wake)) = (&self.source, &self.wake) else {
            return;
        };
        let Some(key) = self.layout_key() else { return };
        let between = self.count_between.clone();
        // Read before the thread starts: a small book counts in a few ms, and its wake may land
        // before a test gets to wait for it (#371's CI).
        #[cfg(feature = "testing")]
        {
            self.count_wakes_at_start = self.count_wakes.count();
        }
        // The ToC's targets from the book's own ToC (the worker's), so entry indices are the
        // panel's rows by construction (#374 §1).
        let toc = self.toc.iter().map(|e| e.target.clone()).collect();
        self.counter = Some(Counter::start(
            source.clone(),
            key,
            toc,
            self.generation,
            wake.clone(),
            between,
        ));
    }

    /// Takes in the counter's count, if it's come. True when the folio changes: a count landed
    /// under the latest key. A failed count changes nothing on screen.
    fn take_count(&mut self) -> bool {
        let Some(counter) = &mut self.counter else { return false };
        let taken = counter.take();
        self.counted_as(taken)
    }

    fn counted_as(&mut self, taken: Counted) -> bool {
        let Some(counter) = self.counter.take_if(|_| !matches!(taken, Counted::Not)) else {
            return false;
        };
        match taken {
            // A count under a key the book has left (a new key drops the counter, so this is the
            // second line of defence): dropped, and the current key is counted in its turn.
            Counted::Done(_) if counter.generation != self.generation => false,
            Counted::Done(counts) => {
                self.land(counter.generation, counts);
                true
            }
            Counted::Failed => {
                self.count_failed = Some(counter.generation);
                false
            }
            Counted::Not => false,
        }
    }

    /// Where the page on screen is in the whole book, once it's counted under the layout the page
    /// on screen's chapter is laid out under (#360): a new layout drops the count at once
    /// (`lay_out`), and a chapter still held from another layout gets no number, so it's never a
    /// total from another size or setting.
    pub fn book_page(&self) -> Option<BookPage> {
        let spot = self.spot()?;
        let (generation, counts) = self.counted.as_ref()?;
        if self.chapters.get(&spot.spine_index)?.generation != *generation {
            return None;
        }
        BookPage::of(&counts.pages, spot.spine_index, spot.page)
    }

    /// What the scrubber's track measures (#362): the book's pages once it's counted under the
    /// layout on screen ([`Book::page_counts_on_screen`]), else, or `by_chapter`, its chapters by
    /// their sizes.
    pub(crate) fn track(&self, by_chapter: bool) -> ook_core::scrub::Track<'_> {
        match self.page_counts_on_screen() {
            Some(counts) if !by_chapter => ook_core::scrub::Track::Pages(counts),
            _ => ook_core::scrub::Track::Chapters(&self.shares),
        }
    }

    /// The scrubber's preview bubble for `fraction` of the track (#364): its two lines.
    pub(crate) fn preview(&self, fraction: f32, by_chapter: bool) -> Option<[String; 2]> {
        ook_core::scrub::preview(&self.track(by_chapter), fraction, &self.toc, self.spine.len())
    }

    /// The page count the page on screen is numbered by, as [`Book::book_page`] has it: each spine
    /// item's pages under the layout it's laid out under.
    pub(crate) fn page_counts_on_screen(&self) -> Option<&[u32]> {
        self.book_page()?;
        self.counted.as_ref().map(|(_, counts)| counts.pages.as_slice())
    }

    /// Whether the ToC shows its numbers: [`Book::toc_pages`] is `Some`, without working them out.
    pub(crate) fn toc_numbers_shown(&self) -> bool {
        self.page_counts_on_screen().is_some()
    }

    /// Each ToC entry's book-wide page (#375, `ook_core::toc_pages`), behind the folio's gate
    /// ([`Book::page_counts_on_screen`], #374 §3): `None` until the book is counted under the
    /// layout the page on screen is laid out under, so a number from another size or setting is
    /// never shown. Derived each time, never stored (ADR-0008).
    pub fn toc_pages(&self) -> Option<Vec<Option<usize>>> {
        let pages = self.page_counts_on_screen()?;
        let (_, count) = self.counted.as_ref()?;
        Some(ook_core::toc_pages(pages, &self.toc, &count.toc))
    }

    /// How many spine items the book has: the scrubber's chapter steps (#363) and tests.
    pub fn spine_len(&self) -> usize {
        self.spine.len()
    }

    /// The page count under the latest layout, once it's in: each spine item's pages.
    #[cfg(feature = "testing")]
    pub fn page_counts(&self) -> Option<&[u32]> {
        self.counted
            .as_ref()
            .filter(|(g, _)| *g == self.generation)
            .map(|(_, c)| c.pages.as_slice())
    }

    /// Each ToC entry's page in its chapter under the latest layout, as the count has it (#375).
    #[cfg(feature = "testing")]
    pub fn toc_counts(&self) -> Option<&[u32]> {
        self.counted
            .as_ref()
            .filter(|(g, _)| *g == self.generation)
            .map(|(_, c)| c.toc.as_slice())
    }

    /// Lands `counts` under the latest layout as a finished count does ([`Book::land`], with its
    /// cross-check of the held chapters): for a test to feed a deliberately wrong one. `toc`, each
    /// ToC entry's page in its chapter, defaults to where the chapters held under the latest layout
    /// put it (0 in any other), so only what a test means to get wrong is wrong.
    #[cfg(feature = "testing")]
    pub(crate) fn feed_count(&mut self, pages: Vec<u32>, toc: Option<Vec<u32>>) {
        let toc = toc.unwrap_or_else(|| {
            (self.toc.iter())
                .map(|e| {
                    let held = (self.chapters.get(&e.target.spine_index)).filter(|h| h.generation == self.generation);
                    held.map_or(0, |h| h.chapter.target_page(e.target.fragment.as_deref()) as u32)
                })
                .collect()
        });
        self.land(self.generation, Count { pages, toc });
    }

    /// Whether a count is under way.
    #[cfg(feature = "testing")]
    pub(crate) fn counting(&self) -> bool {
        self.counter.is_some()
    }

    /// The counter's wakes so far.
    #[cfg(feature = "testing")]
    pub(crate) fn count_wakes(&self) -> u64 {
        self.count_wakes.count()
    }

    /// Joins the threads of the counters a new key dropped: each has ended, having sent and woken
    /// whatever it was going to.
    #[cfg(feature = "testing")]
    pub(crate) fn join_dropped_counters(&mut self) -> usize {
        let threads = std::mem::take(&mut self.dropped_counters);
        let joined = threads.len();
        for thread in threads {
            thread.join().expect("a dropped counter's thread ended without a panic");
        }
        joined
    }

    /// Waits up to `timeout` for the counter's wake alone, and takes nothing: for a test that lets
    /// the wake land before `testing::land_count` waits (the order #371's CI hit by chance).
    #[cfg(feature = "testing")]
    pub(crate) fn wait_count_wake(&self, timeout: std::time::Duration) -> bool {
        self.count_wakes.wait_past(self.count_wakes_at_start, timeout).is_some()
    }

    /// Waits up to `timeout` for the count under way and for the counter's wake, and leaves the
    /// count for the next poll to take in, as the wake has it do. False on a timeout, or a count
    /// that came with no wake.
    #[cfg(feature = "testing")]
    pub(crate) fn wait_count(&mut self, timeout: std::time::Duration) -> bool {
        let seen = self.count_wakes_at_start;
        self.counter.as_mut().is_some_and(|c| c.wait(timeout)) && self.count_wakes.wait_past(seen, timeout).is_some()
    }

    fn is_failed(&self) -> bool {
        matches!(self.status, Status::Failed(_))
    }

    /// The page the reader is on, once one has landed. While a landing is awaited it's still
    /// the page left on screen.
    pub fn spot(&self) -> Option<Spot> {
        self.nav.as_ref()?.spot()
    }

    /// The spine index of the chapter shown, once a page has landed.
    pub fn spine_index(&self) -> Option<usize> {
        self.spot().map(|s| s.spine_index)
    }

    /// The chrome's label for the chapter shown, once the publication is open: its ToC label,
    /// else "Chapter N of M".
    pub fn chapter_label(&self) -> Option<String> {
        self.spine_index()
            .map(|i| chapter_label(&self.toc, i, self.spine.len()))
    }

    /// The publication's ToC entries, flattened in reading order (empty until it's open).
    pub fn toc(&self) -> &[TocEntry] {
        &self.toc
    }

    /// The ToC's label for the chapter shown, with no "Chapter N of M" fallback: a prompt
    /// template's `{chapter}` (ook-reader's `toc_chapter`), empty on a page the ToC doesn't name.
    pub(crate) fn toc_chapter(&self) -> Option<&str> {
        ook_core::toc::label_for_spine(&self.toc, self.spine_index()?)
    }

    /// The publication's title and first author, once it's open (empty before).
    pub(crate) fn byline(&self) -> (&str, Option<&str>) {
        (&self.byline.0, self.byline.1.as_deref())
    }

    /// The index in [`Book::toc`] of the chapter shown's entry: the first naming its content
    /// document, else the last naming an earlier one (per document, not per page).
    pub fn toc_entry(&self) -> Option<usize> {
        self.spine_index().and_then(|i| entry_index_for_spine(&self.toc, i))
    }

    /// The current chapter's pages, once laid out.
    pub fn pages(&self) -> &[Page] {
        self.spine_index().map_or(&[], |i| self.pages_of(i))
    }

    /// Chapter `spine_index`'s pages, if it's held.
    pub fn pages_of(&self, spine_index: usize) -> &[Page] {
        self.chapters.get(&spine_index).map_or(&[], |h| h.chapter.pages())
    }

    /// The page at `spot`, if its chapter is held.
    pub fn page(&self, spot: Spot) -> Option<&Page> {
        self.pages_of(spot.spine_index).get(spot.page)
    }

    /// The reading position, once a page has landed: the spine index and the text anchor of
    /// the page the reader last turned to (its first char, or the chapter start when the turn
    /// waited for the chapter), or of the place they last jumped to (a fragment's element, or
    /// the chapter start).
    pub fn position(&self) -> Option<&Position> {
        self.position.as_ref()
    }

    /// The text and image layers of the page at `spot`, if it's laid out.
    pub fn layers(&self, spot: Spot) -> Option<&PageLayers> {
        self.chapters
            .get(&spot.spine_index)
            .and_then(|h| h.layers.get(spot.page))
    }

    /// The text layer of the page at `spot` the reading position is in (#230's review): after a
    /// jump to a fragment (a footnote), the layer of the fragment's first text, or of the next text
    /// for an element with none of its own (an empty `<a id>`), as the layout resolves it; after a
    /// turn, the page's first layer. `None` when the position isn't in that chapter, or its text is
    /// on another page.
    pub fn position_layer(&self, spot: Spot) -> Option<usize> {
        let position = self.position.as_ref().filter(|p| p.spine_index == spot.spine_index)?;
        let chapter = &self.chapters.get(&spot.spine_index)?.chapter;
        let (page, at) = chapter
            .line_of(&position.anchor)
            .filter(|&(page, _)| page == spot.page)?;
        // Layers are the page's runs of lines from one text block (`page_layers`).
        let segments = &chapter.pages()[page].segments[..=at];
        Some(segments.windows(2).filter(|w| w[0].block != w[1].block).count())
    }

    /// The text anchors a selection on the page on screen covers (#219): the first selected
    /// char's, and one past the last one's (the end is exclusive, ADR-0003's addendum), read on
    /// demand from what Rune reports, never on every change. A soft wrap, a `<br/>` and the
    /// hyphen drawn at a soft-hyphen break are no chars of the source, so they never count.
    /// `None` when nothing is selected, or when any of the selection isn't on that page: a
    /// selection stays on one page (a turn clears it).
    pub fn selection_range(&self, selection: &TextSelection) -> Option<(Position, Position)> {
        let spot = self.spot()?;
        let (page, layers) = (self.page(spot)?, self.layers(spot)?);
        let prefix = format!("text-{}-", crate::page_id(spot, spot));
        // Each selected text's layer, by the index in its key, with its selected bytes. A text
        // that isn't a layer of this page gives `None`, for the whole selection. A selection
        // wholly on another page is refused here (`selection_does_not_cross_page` selects a
        // neighbour's text, and goes red without the prefix check). A selection with texts on two
        // pages can't be made at Rune `4007e61`, so the `collect`'s refusing it has no test: a
        // selection stays in its page's `selection_group` (a drag off the page, Shift+arrows,
        // Shift+End, Shift+⌘↓ and ⌘A all stay in it, #228's review) and `Tx::select_text` selects
        // one text. It is there for a later Rune that lets a selection span two groups.
        let selected = (selection.texts().iter())
            .map(|t| {
                let layer = t.key()?.strip_prefix(&prefix)?.parse::<usize>().ok()?;
                Some((layers.texts.get(layer)?.start, t.range()))
            })
            .collect::<Option<Vec<_>>>()?;
        let ((first, from), (last, to)) = (selected.first()?.clone(), selected.last()?.clone());
        let (start, end) = page.selection_anchors(first + from.start, last + to.end)?;
        let position = |anchor| Position {
            spine_index: spot.spine_index,
            anchor,
        };
        Some((position(start), position(end)))
    }

    /// The languages the selected passage is in, innermost first (slice 16, #387): the innermost
    /// declared language (`xml:lang`, else `lang`) of an element that holds the whole selection,
    /// then each one out from it, the chapter's own, and the book's `dc:language`. Tags as
    /// written: some may be private-use or malformed, which the voice pick skips. Empty when the
    /// selection isn't on the page on screen and the book names no language.
    pub fn selection_languages(&self, selection: &TextSelection) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        if let Some((from, to)) = self.selection_range(selection)
            && let Some(held) = self.chapters.get(&from.spine_index)
        {
            tags.extend(
                held.chapter
                    .languages_of(&from.anchor, &to.anchor)
                    .into_iter()
                    .map(str::to_owned),
            );
        }
        tags.extend(self.language.clone());
        tags
    }

    /// Whether the page on screen is the book's first page, and whether it's its last: a swipe
    /// past either rubber-bands (#137). The last chapter's page count is known once it's laid
    /// out, which it is while its last page shows.
    pub(crate) fn ends(&self) -> (bool, bool) {
        let Some(spot) = self.spot() else { return (false, false) };
        let first = spot.spine_index == 0 && spot.page == 0;
        let last = spot.spine_index + 1 == self.spine.len() && spot.page + 1 == self.pages().len();
        (first, last)
    }

    /// The page the reader is on, as an index into [`Book::pages`].
    pub fn current(&self) -> usize {
        self.spot().map_or(0, |s| s.page)
    }

    /// The pages kept mounted, in strip order: the current one and up to two either side,
    /// across chapter boundaries where the neighbour is laid out.
    pub fn mounted(&self) -> Vec<Spot> {
        let Some(current) = self.spot() else { return Vec::new() };
        let walk = |forward: bool| {
            std::iter::successors(Some(current), move |&s| self.step(s, forward))
                .skip(1)
                .take(MOUNTED)
        };
        let mut mounted: Vec<Spot> = walk(false).collect();
        mounted.reverse();
        mounted.push(current);
        mounted.extend(walk(true));
        mounted
    }

    /// The spot next to `spot` along the strip, if its chapter is held.
    fn step(&self, spot: Spot, forward: bool) -> Option<Spot> {
        let count = self.pages_of(spot.spine_index).len();
        let (spine_index, page) = match (forward, spot.page) {
            (true, page) if page + 1 < count => (spot.spine_index, page + 1),
            (true, _) => (spot.spine_index + 1, 0),
            (false, 0) => (spot.spine_index.checked_sub(1)?, usize::MAX),
            (false, page) => (spot.spine_index, page - 1),
        };
        let count = self.pages_of(spine_index).len();
        (count > 0).then(|| Spot {
            spine_index,
            page: page.min(count - 1),
        })
    }

    /// The raster of the page at `spot`, once the worker has drawn it in the theme the view
    /// shows ([`Book::shown_theme`]): after the swap, a page still in the old theme isn't drawn
    /// yet.
    pub fn pixels(&self, spot: Spot) -> Option<&Pixels> {
        (self.rasters.get(&spot))
            .filter(|r| r.drawn && r.theme == self.shown)
            .map(|r| &r.picture.pixels)
    }

    /// The theme the book view draws in now (#203): the page, the paper and the chrome. After a
    /// change it's the old theme until the page on screen's raster in the new one arrives.
    pub fn shown_theme(&self) -> Theme {
        self.shown
    }

    /// The reader picked `theme` (#203): every mounted page is asked again in it, the page on
    /// screen first, and nothing is laid out. The view keeps the old theme (the pages' old
    /// rasters, the paper, the chrome) until the page on screen's new raster arrives, then swaps
    /// it all in one frame ([`Book::shown_theme`]). With no page on screen to wait for (loading,
    /// failed, or its raster not drawn yet), the swap is at once.
    pub fn set_theme(&mut self, theme: Theme) {
        if theme == self.theme {
            return;
        }
        self.theme = theme;
        #[cfg(feature = "testing")]
        {
            *self.theme_change.lock().unwrap_or_else(|e| e.into_inner()) = ThemeChange {
                theme,
                ..ThemeChange::default()
            };
        }
        // Asks made in another theme are owed nothing more: their rasters are dropped as they
        // come, so every page without a raster in this one is asked again. A raster waiting for
        // the swap is in the theme just left: it goes too, or it would swap in under this one.
        for slot in self.rasters.values_mut() {
            slot.next = None;
            slot.asked = None;
        }
        let waits = self
            .spot()
            .and_then(|at| self.rasters.get(&at))
            .is_some_and(|r| r.drawn && !r.has(theme));
        if !waits || self.is_failed() {
            self.swap();
        }
        self.ask_rasters();
    }

    /// Swaps to the book's theme if the view still shows another and the page on screen has its
    /// raster in the book's theme: it just arrived, or the reader turned onto a page whose raster
    /// was waiting for the swap (#211's review).
    fn swap_if_ready(&mut self) {
        let ready = self.shown != self.theme
            && self
                .spot()
                .and_then(|at| self.rasters.get(&at))
                .is_some_and(|r| r.has(self.theme));
        if ready {
            self.swap();
            #[cfg(feature = "testing")]
            mark_theme(&self.theme_change, self.theme, |t| &mut t.drawn_taken);
        }
    }

    /// The view draws in the book's theme from now on: the rasters that came in it while it
    /// waited go on screen, and the pages without one count as not drawn yet.
    fn swap(&mut self) {
        self.shown = self.theme;
        for slot in self.rasters.values_mut() {
            if let Some(next) = slot.next.take() {
                (slot.picture, slot.drawn, slot.theme, slot.standin) = (next, true, self.theme, false);
            }
        }
    }

    /// The reader changed the typography (#204): the focus window is laid out again under the
    /// new key, as after a resize but at once (no debounce), the current chapter first. Latest
    /// wins: each change is a new layout, and one that comes back under an older layout is
    /// dropped. The page on screen stays until its chapter is laid out under the new key, then
    /// the view lands on the reading position's page in it, with no slide; its old pixels stay
    /// over it until it's drawn. Before the first layout (loading), it's what that layout uses.
    pub fn set_typography(&mut self, typography: Typography) {
        self.typography = typography;
        if let Some((viewport, scale)) = self.viewport {
            self.lay_out(viewport, scale);
            #[cfg(feature = "testing")]
            {
                *self.typography_change.lock().unwrap_or_else(|e| e.into_inner()) = TypographyChange {
                    generation: self.generation,
                    ..TypographyChange::default()
                };
            }
        }
    }

    /// The typography the chapters are laid out under.
    pub fn typography(&self) -> Typography {
        self.typography
    }

    /// The app's steps of the latest typography change (#204): the release and the save.
    #[cfg(feature = "testing")]
    pub(crate) fn mark_typography_steps(&self, [release, saved]: [std::time::Instant; 2]) {
        let mut t = self.typography_change.lock().unwrap_or_else(|e| e.into_inner());
        if t.generation == self.generation {
            (t.release, t.saved) = (Some(release), Some(saved));
        }
    }

    /// When each step of the latest typography change happened so far (#204).
    #[cfg(feature = "testing")]
    pub fn typography_change_timings(&self) -> TypographyChange {
        self.typography_change.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The layout each chapter held was laid out under (for the tests: which key's chapter is
    /// drawn), and the latest asked for.
    #[cfg(feature = "testing")]
    pub fn layouts(&self) -> (Vec<(usize, u64)>, u64) {
        let mut held: Vec<(usize, u64)> = self.chapters.iter().map(|(i, h)| (*i, h.generation)).collect();
        held.sort_unstable();
        (held, self.generation)
    }

    /// The app's steps of the change to `theme` (#203): the release, the save and the kit.
    #[cfg(feature = "testing")]
    pub(crate) fn mark_app_steps(&self, theme: Theme, [release, saved, kit]: [std::time::Instant; 3]) {
        let mut t = self.theme_change.lock().unwrap_or_else(|e| e.into_inner());
        if t.theme == theme {
            (t.release, t.saved, t.kit) = (Some(release), Some(saved), Some(kit));
        }
    }

    /// The view put the page on screen's pixels on it in `theme`: a theme change's last step, and
    /// a typography change's once they're the page's own under the change's layout.
    #[cfg(feature = "testing")]
    pub(crate) fn drew_page_in(&self, theme: Theme) {
        mark_theme(&self.theme_change, theme, |t| &mut t.frame);
        let Some(spot) = self.spot() else { return };
        let own = self.rasters.get(&spot).is_some_and(|r| !r.standin);
        if let Some(held) = self.chapters.get(&spot.spine_index)
            && own
        {
            mark_typography(&self.typography_change, held.generation, |t| &mut t.frame);
        }
    }

    /// When each step of the latest theme change happened so far (#203).
    #[cfg(feature = "testing")]
    pub fn theme_change_timings(&self) -> ThemeChange {
        self.theme_change.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether the book view is still waiting for anything: the first chapter, a chapter of
    /// the focus window, or a mounted page's raster.
    pub fn busy(&self) -> bool {
        match self.status {
            Status::Loading => true,
            Status::Ready | Status::Failed(_) => self.owed(),
        }
    }

    /// Whether the worker owes the UI an update: the publication opening, a chapter of the
    /// focus window under the latest layout (unless the tests' gate holds it back), or a
    /// mounted page's raster. Not so while loading once the publication is open and before the
    /// view has asked for its first layout (#52): that's the UI's move, on its next frame.
    pub(crate) fn owed(&self) -> bool {
        match self.status {
            Status::Loading => self.nav.is_none() || self.layouts_owed() || self.rasters_owed(),
            Status::Ready => self.layouts_owed() || self.rasters_owed(),
            Status::Failed(_) => false,
        }
    }

    /// What the book view is waiting for, for a test helper's timeout message: the status, the
    /// focus and its window, the latest layout, each held chapter's layout, the undrawn rasters,
    /// the page on screen, the awaited landing and the gate.
    #[cfg(feature = "testing")]
    pub(crate) fn debug_owed(&self) -> String {
        let mut held: Vec<(usize, u64)> = self.chapters.iter().map(|(i, h)| (*i, h.generation)).collect();
        held.sort_unstable();
        let mut undrawn: Vec<Spot> = (self.rasters.iter())
            .filter(|(_, r)| !r.has(self.theme))
            .map(|(s, _)| *s)
            .collect();
        undrawn.sort_unstable_by_key(|s| (s.spine_index, s.page));
        let nav = self.nav.as_ref();
        format!(
            "status {:?}, focus {} window {:?}, layout {}, held (spine, layout) {held:?}, undrawn {undrawn:?}, \
             spot {:?}, awaited {:?}, gate {:?} (opened at {}), theme {:?} shown {:?}, raster hold {:?}",
            self.status,
            self.focus,
            self.window(),
            self.generation,
            nav.and_then(Navigator::spot),
            nav.and_then(Navigator::awaited),
            self.gate,
            self.opened_at,
            self.theme,
            self.shown,
            self.raster_hold,
        )
    }

    fn layouts_owed(&self) -> bool {
        self.generation > 0
            && self
                .window()
                .any(|i| self.gate_lets(i) && self.chapters.get(&i).is_none_or(|h| h.generation != self.generation))
    }

    /// Whether a mounted page's raster in the book's theme is asked for and not here yet (none
    /// while the tests hold the rasters back).
    fn rasters_owed(&self) -> bool {
        self.raster_hold.as_ref().is_none_or(Gate::is_open) && self.rasters.values().any(|r| !r.has(self.theme))
    }

    /// Whether the tests' gate lets chapter `spine_index` be laid out: it holds back every
    /// chapter but the one the book opened at.
    fn gate_lets(&self, spine_index: usize) -> bool {
        Gate::lets(self.gate.as_ref(), self.opened_at, spine_index)
    }

    /// The focus chapter and its neighbours.
    fn window(&self) -> RangeInclusive<usize> {
        window(self.focus, self.spine.len())
    }

    /// A page turn: `delta` pages forward (or back, if negative), across chapters. At the
    /// book's first or last page it does nothing. A turn into a chapter that isn't laid out yet
    /// is awaited (the old page stays) and lands when the chapter does. True when the page
    /// shown changed.
    pub fn turn(&mut self, delta: isize) -> bool {
        // A failed book (the worker died, #129) goes nowhere: a landing would call it Ready again.
        if self.is_failed() {
            return false;
        }
        let Some(nav) = &mut self.nav else { return false };
        let (before, awaiting) = (nav.spot(), nav.awaited().is_some());
        let next = nav.turn(delta);
        // Turns made while a jump is awaited add to the jump: it still lands as one. A turn back
        // onto the page on screen lands at once, and nothing is awaited.
        self.turn_awaited = nav.awaited().is_some() && (self.turn_awaited || !awaiting);
        self.go(next);
        self.spot() != before
    }

    /// Whether a landing is awaited (a turn or a jump into a chapter not laid out yet): the page on
    /// screen is still the one left.
    pub(crate) fn awaits_landing(&self) -> bool {
        self.nav.as_ref().is_some_and(|nav| nav.awaited().is_some())
    }

    /// Whether a turn that waited for its chapter has landed since this was last asked, so the
    /// view slides it in (#135). Any other landing (a jump, the opening, a re-pagination) is a
    /// jump, which doesn't slide.
    pub(crate) fn take_landed_turn(&mut self) -> bool {
        std::mem::take(&mut self.landed_turn)
    }

    /// A jump to content document `spine_index`, at its element with `id` `fragment` or at its
    /// start (a ToC entry; links in slice 7). It's navigation: it sets the reading position. In
    /// a chapter that's laid out it lands at once. Elsewhere it's awaited: the worker lays that
    /// chapter out first, the old page stays until it has, and turns made meanwhile add to it.
    /// A fragment the document doesn't have lands on its start, with a warning.
    pub fn jump(&mut self, spine_index: usize, fragment: Option<&str>) {
        let target = fragment.map_or(Target::Start, |id| Target::Fragment(id.to_owned()));
        self.jump_to(spine_index, target);
    }

    /// A jump to page `page` (0-based) of content document `spine_index`, clamped to its last
    /// page (#362: where the scrubber let go). It lands as a ToC jump does: at once in a chapter
    /// that's laid out, else awaited with the old page left on screen; and it commits the landed
    /// page's anchor.
    pub fn jump_to_page(&mut self, spine_index: usize, page: usize) {
        self.jump_to(spine_index, Target::Page(page));
    }

    fn jump_to(&mut self, spine_index: usize, target: Target) {
        // As `turn`: a landing would call a failed book Ready again.
        if self.is_failed() {
            return;
        }
        let Some(nav) = &mut self.nav else { return };
        self.turn_awaited = false;
        let chapters = &self.chapters;
        let next = nav.jump(spine_index, target, |t| {
            // The navigator resolves a target only in a chapter it knows the page count of, and
            // it knows exactly the held chapters'.
            resolve(&chapters[&spine_index].chapter, t)
        });
        self.go(next);
    }

    /// Follows link region `region` of the page at `spot` (#181): an `href` to a place in the
    /// spine is a jump there, a **landing** as a ToC entry's is; any other is for the platform
    /// to open, or refuse (Rune opens `http`, `https` and `mailto` only). A bare `#` is nothing:
    /// it's a script's handle (a popup's), not a place. No back stack.
    pub fn follow_link(&mut self, spot: Spot, region: usize) -> Followed {
        let Some(href) = self
            .page(spot)
            .and_then(|p| p.links.get(region))
            .map(|r| r.href.clone())
        else {
            return Followed::Nothing;
        };
        if href.trim() == "#" {
            return Followed::Nothing;
        }
        match ook_core::epub::resolve_internal_link(&self.spine, spot.spine_index, &href) {
            Some(target) => {
                self.jump(target.spine_index, target.fragment.as_deref());
                Followed::Jumped
            }
            None => Followed::Open(href),
        }
    }

    /// What a screen reader calls link region `region` of the page at `spot` when it has no words
    /// of its own (an image link with no `alt`, #184): where it goes. See [`target_label`].
    pub fn link_label(&self, spot: Spot, region: usize) -> Option<String> {
        let href = &self.page(spot)?.links.get(region)?.href;
        let internal = ook_core::epub::resolve_internal_link(&self.spine, spot.spine_index, href);
        Some(target_label(href, internal.map(|t| t.spine_index), &self.toc))
    }

    /// Acts on the navigator's answer: commits the reading position for a landing, re-centres
    /// the worker, and mounts the pages around the current one.
    fn go(&mut self, next: Move) {
        if let Move::Land { spot, target } = next {
            let chapter = &self.chapters[&spot.spine_index].chapter;
            let anchor = match target {
                // An awaited landing on a chapter's first page commits its start (#58).
                Some(Target::Start) => TextAnchor::default(),
                Some(Target::Anchor(anchor)) => anchor,
                // A jump that lands on its fragment commits the fragment's anchor, resolved again
                // in the chapter it landed in (#58).
                // A fragment the document doesn't have lands on its start (#17), logged once,
                // here, where the spine item is known.
                Some(Target::Fragment(id)) => chapter.fragment_anchor(&id).unwrap_or_else(|| {
                    log::warn!(
                        "spine item {}: no element #{id}: landing at its start",
                        spot.spine_index
                    );
                    TextAnchor::default()
                }),
                // The scrubber's jump (#362) commits the landed page's anchor, as a turn does.
                Some(Target::End | Target::Page(_)) | None => chapter.anchor_of(spot.page),
            };
            self.position = Some(Position {
                spine_index: spot.spine_index,
                anchor,
            });
            #[cfg(feature = "testing")]
            mark(&self.first_open, |t| &mut t.landed);
            self.status = Status::Ready;
        }
        self.release_stale();
        self.refocus();
        self.mount();
        // A turn onto a page whose raster in the new theme was waiting for the swap.
        self.swap_if_ready();
    }

    /// Once the page on screen is at the latest layout, lets go of every other chapter still at
    /// an older one: their page counts no longer hold, so a turn into one waits for it to come
    /// back at the new size. Until then they stay, for the page on screen and its neighbours.
    fn release_stale(&mut self) {
        let Some(spot) = self.spot() else { return };
        if self
            .chapters
            .get(&spot.spine_index)
            .is_none_or(|h| h.generation != self.generation)
        {
            return;
        }
        let stale: Vec<usize> = (self.chapters.iter())
            .filter(|(_, h)| h.generation != self.generation)
            .map(|(i, _)| *i)
            .collect();
        for i in stale {
            self.let_go(i);
        }
    }

    /// Centres the worker on the awaited landing's chapter, else the current spot's, letting
    /// go of the chapters outside the new window (but not the page on screen).
    fn refocus(&mut self) {
        let Some(nav) = &self.nav else { return };
        let spot = nav.spot().map(|s| s.spine_index);
        let Some(focus) = nav.awaited().map(|a| a.spine_index).or(spot) else {
            return;
        };
        let moved = focus != self.focus;
        self.focus = focus;
        // Also once a far landing lands: the page it left was held outside the window.
        let window = self.window();
        let gone: Vec<usize> = (self.chapters.keys().copied())
            .filter(|i| !window.contains(i) && Some(*i) != spot)
            .collect();
        for i in gone {
            self.let_go(i);
        }
        // The worker evicts the page on screen's chapter when the window leaves it, so its
        // undrawn rasters are no longer owed; the drawn ones stay on screen.
        if let Some(spot) = spot.filter(|s| !window.contains(s))
            && moved
        {
            self.rasters.retain(|s, r| r.drawn || s.spine_index != spot);
        }
        if moved {
            let _ = self.jobs.send(Job::Focus(focus));
        }
    }

    /// Lets chapter `spine_index` go: the navigator awaits it again if a turn reaches it.
    fn let_go(&mut self, spine_index: usize) {
        self.chapters.remove(&spine_index);
        self.rasters.retain(|s, _| s.spine_index != spine_index);
        if let Some(nav) = &mut self.nav {
            nav.forget(spine_index);
        }
    }

    /// The book view now has this size (points) at this scale, at `now` on the app's clock. The
    /// first size is laid out at once. A later one waits for the resize to pause: the deadline
    /// it returns is when to call [`Book::settle_resize`], and the old pages stay until then.
    pub fn resize(&mut self, viewport: Viewport, scale: f32, now: f64) -> Option<f64> {
        if self.viewport.is_none() {
            self.lay_out(viewport, scale);
            return None;
        }
        if self.viewport == Some((viewport, scale)) {
            // Back to the size it's laid out at.
            self.resizing = None;
            return None;
        }
        let due = now + RESIZE_DEBOUNCE;
        self.resizing = Some((viewport, scale, due));
        Some(due)
    }

    /// Gives back memory the book view can do without (a memory warning). The UI side already
    /// keeps rasters for the mounted pages only, and those stay, so what goes is the worker's
    /// glyph cache, which it builds again on the next page it draws.
    pub fn trim_memory(&self) {
        let _ = self.jobs.send(Job::Trim);
    }

    /// Opens the tests' gate, if the book has one, and wakes the worker to see it.
    #[cfg(feature = "testing")]
    pub(crate) fn open_gate(&self) {
        if let Some(gate) = &self.gate {
            gate.open();
            let _ = self.jobs.send(Job::Nudge);
        }
    }

    /// Wakes the worker to look at the tests' holds again: one opened.
    #[cfg(feature = "testing")]
    pub(crate) fn nudge(&self) {
        let _ = self.jobs.send(Job::Nudge);
    }

    /// Each layout the worker has sent so far: its chapter and how many content documents the
    /// engine parsed for it.
    #[cfg(feature = "testing")]
    pub(crate) fn parses(&self) -> &[(usize, u64)] {
        &self.parses
    }

    /// The tests' gate, if the book has one.
    #[cfg(feature = "testing")]
    pub(crate) fn gate(&self) -> Option<&Gate> {
        self.gate.as_ref()
    }

    /// When each step of the book's first open happened so far (#182).
    #[cfg(feature = "testing")]
    pub fn first_open_timings(&self) -> FirstOpen {
        self.first_open.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The view put the page on screen's pixels on it: the first time, the first open's last step.
    #[cfg(feature = "testing")]
    pub(crate) fn drew_page(&self) {
        mark(&self.first_open, |t| &mut t.frame);
    }

    /// Lays the chapters out at the size a resize paused at, once its deadline has passed.
    pub fn settle_resize(&mut self, now: f64) {
        if let Some((viewport, scale, due)) = self.resizing
            && now >= due
        {
            self.resizing = None;
            self.lay_out(viewport, scale);
        }
    }

    /// Asks for the focus window at a new size. The pages held stay on screen until their
    /// chapters come back: rasters already drawn stay, and asks for the old layout's go.
    fn lay_out(&mut self, viewport: Viewport, scale: f32) {
        self.viewport = Some((viewport, scale));
        self.generation += 1;
        // A new key (#360): the total from the old one goes at once, so it's never drawn over a
        // page of another size or setting, and a count under way stops after its chapter.
        #[cfg(feature = "testing")]
        if let Some(counter) = &mut self.counter {
            self.dropped_counters.extend(counter.thread.take());
        }
        (self.counted, self.counter) = (None, None);
        self.recall_count();
        self.rasters.retain(|_, r| r.drawn);
        let _ = self.jobs.send(Job::Layout {
            viewport,
            scale,
            typography: self.typography,
            generation: self.generation,
        });
    }

    /// Takes in whatever the worker has finished. True when something changed.
    pub fn poll(&mut self) -> bool {
        let counted = self.take_count();
        let mut changed = false;
        #[cfg(feature = "testing")]
        while let Some(update) = self.waited.pop_front() {
            changed |= self.apply(update);
        }
        loop {
            match self.updates.try_recv() {
                Ok(update) => changed |= self.apply(update),
                Err(TryRecvError::Empty) => break,
                // Everything the worker sent is taken in first: its own failure wins.
                Err(TryRecvError::Disconnected) => {
                    changed = self.lost_worker() || changed;
                    break;
                }
            }
        }
        self.took_in = changed;
        counted || changed
    }

    /// Whether the last [`Book::poll`] took in anything besides the count (#377).
    pub(crate) fn took_in(&self) -> bool {
        self.took_in
    }

    /// The worker is gone and has nothing more to send (#129: it died without unwinding, or
    /// its failure was never sent). A book still waiting on it (the publication, a chapter or
    /// raster it owes, a landing it awaits) is failed, with the way back, since nothing will come.
    /// One that waits on nothing stays as it is, readable on the pages it has; the first turn
    /// that asks the worker for anything fails it. A book that already failed keeps its message.
    fn lost_worker(&mut self) -> bool {
        // `owed` covers an awaited landing: its chapter is in the window and not held yet.
        if self.is_failed() || !(matches!(self.status, Status::Loading) || self.owed()) {
            return false;
        }
        self.status = Status::Failed("This book's pages couldn't be laid out: the layout worker stopped.".into());
        // No raster will come: the failed screen is drawn in the reader's theme.
        self.swap();
        true
    }

    /// Waits up to `timeout` for the worker's next update and applies it: for tests, which
    /// can't let wall-clock time decide what they see.
    #[cfg(feature = "testing")]
    pub(crate) fn wait(&mut self, timeout: std::time::Duration) -> bool {
        match self.updates.recv_timeout(timeout) {
            Ok(update) => {
                self.apply(update);
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => self.lost_worker(),
        }
    }

    /// Waits up to `timeout` for the worker's next update and leaves it for the next poll, as the
    /// worker's wake has the frame's poll take it in (so the view runs for it). False on a timeout.
    #[cfg(feature = "testing")]
    pub(crate) fn wait_for_poll(&mut self, timeout: std::time::Duration) -> bool {
        match self.updates.recv_timeout(timeout) {
            Ok(update) => {
                self.waited.push_back(update);
                true
            }
            Err(_) => false,
        }
    }

    /// Waits up to `timeout` for the wake of every update taken in: each owes the app one. False
    /// on a timeout.
    #[cfg(feature = "testing")]
    pub(crate) fn woken(&self, timeout: std::time::Duration) -> bool {
        self.taken == 0 || self.layout_wakes.wait_past(self.taken - 1, timeout).is_some()
    }

    fn apply(&mut self, update: Update) -> bool {
        #[cfg(feature = "testing")]
        {
            self.taken += 1;
        }
        match update {
            Update::Opened {
                spine,
                start,
                toc,
                byline,
                language,
                sizes,
            } => {
                #[cfg(feature = "testing")]
                mark(&self.first_open, |t| &mut t.opened_taken);
                self.toc = toc;
                self.byline = byline;
                self.language = language;
                self.shares = ook_core::scrub::shares(&sizes);
                // Opening the book awaits its stored position, or the start of its first chapter.
                let at = start.spine_index;
                self.nav = Some(Navigator::open(spine.len(), Some(start)));
                (self.opened_at, self.focus, self.spine) = (at, at, spine);
            }
            Update::Laid {
                spine_index,
                generation,
                chapter,
                layers,
                #[cfg(feature = "testing")]
                parses,
            } => {
                #[cfg(feature = "testing")]
                self.parses.push((spine_index, parses));
                return self.laid(spine_index, generation, chapter, layers);
            }
            Update::Drawn {
                generation,
                spot,
                theme,
                raster,
                packed,
            } => {
                // A raster in a theme the reader has left (asked before the change, drawn after
                // it) is dropped, as one under an old layout is (#203).
                if theme != self.theme
                    || self
                        .chapters
                        .get(&spot.spine_index)
                        .is_none_or(|h| h.generation != generation)
                {
                    return false;
                }
                let Some(slot) = self.rasters.get_mut(&spot) else {
                    return false;
                };
                if slot.drawn && slot.theme != theme && self.shown != theme {
                    // On screen in the old theme, which the view still shows: kept there until
                    // the swap.
                    slot.next.get_or_insert_default().show(raster, packed);
                } else {
                    slot.picture.show(raster, packed);
                    (slot.drawn, slot.theme, slot.standin) = (true, theme, false);
                }
                let here = self.spot() == Some(spot);
                #[cfg(feature = "testing")]
                if here {
                    mark_typography(&self.typography_change, generation, |t| &mut t.drawn_taken);
                }
                // The page on screen in the new theme: the view swaps everything in this frame.
                if here {
                    self.swap_if_ready();
                }
                #[cfg(feature = "testing")]
                if here {
                    mark(&self.first_open, |t| &mut t.drawn_taken);
                }
            }
            Update::Failed(e) => {
                self.status = Status::Failed(e);
                // No raster will come: the failed screen is drawn in the reader's theme.
                self.swap();
            }
        }
        true
    }

    /// Chapter `spine_index` arrived, laid out under layout `generation`.
    fn laid(&mut self, spine_index: usize, generation: u64, chapter: Arc<Chapter>, layers: Vec<PageLayers>) -> bool {
        // A layout the view has moved on from: a newer size, or a window it left.
        if generation != self.generation || !self.window().contains(&spine_index) {
            return false;
        }
        let Some(nav) = &self.nav else { return false };
        let on_it = nav.spot().is_some_and(|s| s.spine_index == spine_index) && nav.awaited().is_none();
        let relaid = self
            .chapters
            .get(&spine_index)
            .is_some_and(|h| h.generation != generation);
        // The page on screen's pixels stay over the page it lands on until that one is drawn
        // (#204): only at the same page size in points (a typography change, or a change of scale
        // alone, whose old pixels are drawn at the old scale for that moment); a resize's would be
        // stretched.
        let same_size = |old: &Held| {
            let (old, new) = (&old.chapter.pages()[0], &chapter.pages()[0]);
            (old.width, old.height) == (new.width, new.height)
        };
        let standin = (relaid && on_it && self.chapters.get(&spine_index).is_some_and(same_size))
            .then(|| nav.spot().and_then(|at| self.rasters.remove(&at)))
            .flatten()
            .filter(|r| r.drawn);
        if self
            .chapters
            .get(&spine_index)
            .is_none_or(|h| h.generation != generation)
        {
            self.rasters.retain(|s, _| s.spine_index != spine_index);
        }
        self.chapters.insert(
            spine_index,
            Held {
                chapter: chapter.clone(),
                layers,
                generation,
            },
        );
        if let Some((_, counts)) = &self.counted {
            cross_check(counts, &self.toc, spine_index, &chapter);
        }
        let nav = self.nav.as_mut().expect("checked above");
        let mut next = nav.laid_out(spine_index, chapter.pages().len(), |t| resolve(&chapter, t));
        if relaid
            && on_it
            && let Some(position) = &self.position
        {
            // Re-pagination finds the reading position; it never moves it.
            let anchor = Target::Anchor(position.anchor.clone());
            next = nav.jump(spine_index, anchor, |t| resolve(&chapter, t));
        }
        let landed = matches!(next, Move::Land { .. });
        if landed && std::mem::take(&mut self.turn_awaited) {
            self.landed_turn = true;
        }
        self.go(next);
        #[cfg(feature = "testing")]
        if landed && self.spine_index() == Some(spine_index) {
            mark_typography(&self.typography_change, generation, |t| &mut t.landed);
        }
        if let Some(old) = standin
            && let Some(at) = self.spot().filter(|at| at.spine_index == spine_index)
            && let Some(slot) = self.rasters.get_mut(&at)
            && !slot.drawn
        {
            (slot.picture, slot.drawn, slot.theme, slot.standin) = (old.picture, true, old.theme, true);
        }
        true
    }

    /// Keeps the rasters of the mounted pages and asks the worker for the missing ones, nearest
    /// the current page first. Only pages of the focus window under the latest layout are
    /// asked for: the worker has those, or is laying them out.
    fn mount(&mut self) {
        let mounted = self.mounted();
        self.rasters.retain(|s, _| mounted.contains(s));
        self.ask_rasters();
    }

    /// Asks the worker for every mounted page's raster in the book's theme that isn't here or
    /// asked for already, nearest the current page first. Only pages of the focus window under
    /// the latest layout are asked for: the worker has those, or is laying them out.
    fn ask_rasters(&mut self) {
        let mounted = self.mounted();
        let Some(here) = mounted.iter().position(|&s| Some(s) == self.spot()) else {
            return;
        };
        let window = self.window();
        let theme = self.theme;
        let mut wanted: Vec<(usize, Spot)> = (mounted.iter().copied().enumerate())
            .filter(|(_, s)| {
                self.rasters
                    .get(s)
                    .is_none_or(|r| r.asked != Some(theme) && !r.has(theme))
                    && window.contains(&s.spine_index)
                    && self.chapters[&s.spine_index].generation == self.generation
            })
            .collect();
        wanted.sort_by_key(|&(k, _)| k.abs_diff(here));
        for (_, spot) in wanted {
            self.rasters.entry(spot).or_insert_with(Slot::asked).asked = Some(theme);
            let _ = self.jobs.send(Job::Raster {
                spot,
                generation: self.generation,
                theme,
                mounted: mounted.clone(),
            });
        }
    }
}

/// The largest raster, in bytes, held as a texture and a packed copy: four fit in the 48 MiB of
/// textures Rune keeps (`IMAGE_ATLAS_MAX_BYTES`, private, in `rune-image/src/atlas.rs`). A key's or
/// a tap's turn has four: the two pages in the slide and one either side. Past that, Rune drops one
/// at every turn and asks for its bytes at once, though it's off screen: 2-3 ms of a sliding frame.
/// So a larger screen's pages keep their bytes (#233).
///
/// A finger's swipe has all five mounted pages, so above 9.6 MiB (iPhones larger than a 13 Pro)
/// swipes back in a row unpack one each, about 2 ms as the drag begins. A limit of five pages would
/// spare them that, and take the whole saving from those iPhones.
const LARGEST_PACKED_PAGE: usize = 48 * 1024 * 1024 / 4;

/// `raster`'s packed copy, or None for one whose page keeps its bytes: a large one, or one that
/// packs badly. Each raster decides for itself, so a rotation or a window's resize is followed.
fn pack(raster: &Raster) -> Option<PackedRaster> {
    (raster.rgba.len() <= LARGEST_PACKED_PAGE)
        .then(|| PackedRaster::of(raster))
        .flatten()
}

impl Picture {
    /// Shows `raster` in `pixels`. With its `packed` copy, `pixels` give their bytes up once they're
    /// a texture, and whenever Rune asks for them again they're unpacked at once, on the UI thread.
    /// It asks when it drops the texture (off screen for 90 frames, or past its 48 MiB), and after a
    /// memory warning or the background in the frame that draws the page, where a raster from the
    /// worker would leave it blank until it came.
    fn show(&mut self, raster: Raster, packed: Option<PackedRaster>) {
        let Raster { width, height, rgba } = raster;
        let Some(packed) = packed else {
            // `Pixels` can't take a callback back: ones with another raster's go with it.
            if std::mem::take(&mut self.reloads) {
                self.pixels = Pixels::new();
            }
            return self.pixels.set(width, height, rgba);
        };
        self.reloads = true;
        // Replaces the callback of the raster shown before (another layout's), which goes with it.
        self.pixels.on_reload(move |pixels| {
            #[cfg(feature = "testing")]
            crate::testing::count_unpack();
            pixels.set_gpu_only(width, height, packed.unpack());
        });
        self.pixels.set_gpu_only(width, height, rgba);
    }
}

/// `focus` and its neighbours, within a spine of `count`.
fn window(focus: usize, count: usize) -> RangeInclusive<usize> {
    focus.saturating_sub(1)..=(focus + 1).min(count.saturating_sub(1))
}

/// The page of an awaited landing's target in `chapter`.
fn resolve(chapter: &Chapter, target: &Target) -> usize {
    match target {
        Target::Start => 0,
        Target::End => chapter.pages().len() - 1,
        Target::Anchor(anchor) => chapter.page_of(anchor),
        // The counter's ToC pages use the same rule (#374 §1). A missing fragment is page 0;
        // the landing logs it (`Book::go`).
        Target::Fragment(id) => chapter.target_page(Some(id)),
        // The navigator resolves it itself; clamped to the chapter there.
        Target::Page(page) => *page,
    }
}

/// The tests' holds on a book's worker (none in the apps).
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct Holds {
    /// On opening the publication at all (#130).
    pub opening: Option<Gate>,
    /// On drawing rasters (#203).
    pub rasters: Option<Gate>,
    /// On counting the book's pages (#360): while closed, no count starts.
    pub count: Option<Gate>,
    /// Between the counter's chapters (#360): while closed, a count waits before its second.
    pub count_between: Option<Gate>,
}

/// What the worker is started with.
struct WorkerOpening {
    opening: Opening,
    /// Whether each raster goes with its packed copy (#233).
    gpu_only: bool,
    gate: Option<Gate>,
    /// The tests' hold on the opening itself.
    hold: Option<Gate>,
    /// The tests' hold on rasters.
    raster_hold: Option<Gate>,
    #[cfg(feature = "testing")]
    first_open: Arc<std::sync::Mutex<FirstOpen>>,
    #[cfg(feature = "testing")]
    theme_change: Arc<std::sync::Mutex<ThemeChange>>,
    #[cfg(feature = "testing")]
    typography_change: Arc<std::sync::Mutex<TypographyChange>>,
}

/// The worker's state: the publication, the engine, the chapter cache and the work it owes.
struct Worker {
    /// The publication, reading each of its stylesheets once (slice 6).
    book: StylesheetCache<Publication>,
    engine: ReaderEngine,
    /// Whether each raster goes with its packed copy (#233).
    gpu_only: bool,
    gate: Option<Gate>,
    raster_hold: Option<Gate>,
    /// What the book was opened from, for the tests' faults.
    #[cfg(feature = "testing")]
    source: Source,
    opened_at: usize,
    cache: ChapterCache,
    /// The window's chapters parsed and cascaded without the reading settings (#204, ADR-0002):
    /// a new key (a typography change, a resize) restyles them, with no parse. Kept beside the
    /// cache and evicted with the window, not with the key.
    styled: HashMap<usize, StyledDocument>,
    /// The latest layout asked for: its key and generation.
    key: Option<(LayoutKey, u64)>,
    focus: usize,
    /// The focus window's chapters still to lay out: the focus first, then the next, then the
    /// previous.
    todo: Vec<usize>,
    /// Rasters asked for, in the order asked (nearest the current page first), each with its
    /// layout and its theme.
    rasters: VecDeque<(Spot, u64, Theme)>,
    /// The pages mounted at the latest ask.
    mounted: Vec<Spot>,
    cx: RasterContext,
    #[cfg(feature = "testing")]
    first_open: Arc<std::sync::Mutex<FirstOpen>>,
    #[cfg(feature = "testing")]
    theme_change: Arc<std::sync::Mutex<ThemeChange>>,
    #[cfg(feature = "testing")]
    typography_change: Arc<std::sync::Mutex<TypographyChange>>,
}

/// What the worker does next.
enum Unit {
    Layout(usize),
    Raster(usize),
}

/// The worker's thread. A panic in layout or raster code (arbitrary author CSS reaches a lot of
/// it) ends the worker, so the book view hears of it as a failed book with the way back, not a
/// blank page it would wait on forever (#129). Dropping the channel isn't enough: the view
/// would still be waiting on a wake that never comes.
fn worker(start: WorkerOpening, jobs: Receiver<Job>, updates: Sender<Update>, wake: Waker) {
    // Unwinding is what makes this catch work: no profile may set `panic = "abort"` (an abort
    // takes the whole process, and nothing here could report it).
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_worker(start, jobs, &updates, &wake)
    }));
    let Err(panic) = died else {
        // The worker ended without a failure to report (its book was closed, or something
        // ended it without unwinding): the book view finds the channel closed on its next
        // poll, so wake it, closed first so that poll can't beat the close (`Book::poll`).
        drop(updates);
        wake();
        return;
    };
    let detail = (panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no reason given".into());
    eprintln!("ook: the layout worker died: {detail}");
    let _ = updates.send(Update::Failed(format!(
        "This book's pages couldn't be laid out: the layout stopped ({detail})."
    )));
    wake();
}

fn run_worker(start: WorkerOpening, jobs: Receiver<Job>, updates: &Sender<Update>, wake: &Waker) {
    let WorkerOpening {
        opening,
        gpu_only,
        gate,
        hold,
        raster_hold,
        #[cfg(feature = "testing")]
        first_open,
        #[cfg(feature = "testing")]
        theme_change,
        #[cfg(feature = "testing")]
        typography_change,
    } = start;
    let send = |update: Update| {
        let _ = updates.send(update);
        wake();
    };
    #[cfg(feature = "testing")]
    let source = opening.source.clone();
    let mut engine = ReaderEngine::new();
    if let Some(hold) = &hold {
        hold.wait_open();
    }
    let (book, start) = match open(&opening) {
        Ok(opened) => opened,
        Err(e) => {
            // The page shows it too; stderr is where a terminal user looks first (#92).
            eprintln!("ook: {e}");
            return send(Update::Failed(e));
        }
    };
    #[cfg(feature = "testing")]
    mark(&first_open, |t| &mut t.publication_opened);
    let spine_count = book.spine().len();
    let start_spine = start.spine_index;
    send(Update::Opened {
        spine: book.spine().to_vec(),
        start,
        toc: book.toc().to_vec(),
        byline: book.byline(),
        language: book.language(),
        sizes: book.content_sizes(),
    });
    // The book's embedded fonts (#183), before any layout and while the view takes `Opened` in:
    // the faces of every stylesheet in its manifest, so what a chapter can name doesn't depend on
    // which chapter is laid out first. The engine is this book's, and ends with it.
    engine.register_book_fonts(&BookFonts::of(&book), &book);
    #[cfg(feature = "testing")]
    mark(&first_open, |t| &mut t.fonts_registered);
    let mut w = Worker {
        book,
        engine,
        gpu_only,
        gate,
        raster_hold,
        #[cfg(feature = "testing")]
        source,
        opened_at: start_spine,
        cache: ChapterCache::new(spine_count),
        styled: HashMap::new(),
        key: None,
        focus: start_spine,
        todo: Vec::new(),
        rasters: VecDeque::new(),
        mounted: Vec::new(),
        cx: RasterContext::new(),
        #[cfg(feature = "testing")]
        first_open,
        #[cfg(feature = "testing")]
        theme_change,
        #[cfg(feature = "testing")]
        typography_change,
    };
    // One unit of work at a time (a chapter's layout, a page's raster), taking in every job
    // that came in meanwhile before picking the next: latest wins, so a resize or a turn to
    // another chapter pre-empts the prefetching of neighbours.
    loop {
        for job in jobs.try_iter() {
            #[cfg(feature = "testing")]
            if matches!(job, Job::Trim) && crate::testing::fault::exits_on_a_memory_warning(&w.source) {
                return;
            }
            w.take(job);
        }
        w.prune();
        match w.next() {
            Some(unit) => {
                #[cfg(feature = "testing")]
                if let Unit::Layout(i) = unit
                    && crate::testing::fault::exits_at_open(&w.source, i, w.opened_at)
                {
                    return;
                }
                w.run(unit, &send)
            }
            None => match jobs.recv() {
                Ok(job) => {
                    #[cfg(feature = "testing")]
                    if matches!(job, Job::Trim) && crate::testing::fault::exits_on_a_memory_warning(&w.source) {
                        return;
                    }
                    w.take(job)
                }
                Err(_) => return,
            },
        }
    }
}

impl Worker {
    fn take(&mut self, job: Job) {
        match job {
            Job::Layout {
                viewport,
                scale,
                typography,
                generation,
            } => {
                #[cfg(feature = "testing")]
                {
                    mark(&self.first_open, |t| &mut t.layout_received);
                    mark_typography(&self.typography_change, generation, |t| &mut t.layout_received);
                }
                let key = LayoutKey {
                    typography,
                    viewport,
                    scale,
                    // A book's fonts are fixed when it opens (#183): one font set per book.
                    font_set: 0,
                };
                self.key = Some((key, generation));
                self.refocus(self.focus);
            }
            Job::Focus(focus) => self.refocus(focus),
            Job::Raster {
                spot,
                generation,
                theme,
                mounted,
            } => {
                #[cfg(feature = "testing")]
                {
                    mark(&self.first_open, |t| &mut t.raster_received);
                    mark_theme(&self.theme_change, theme, |t| &mut t.raster_received);
                }
                self.rasters.push_back((spot, generation, theme));
                self.mounted = mounted;
            }
            // A memory warning frees the glyph cache, and the kept styled blocks (#204): the next
            // raster builds the one again, the next layout of each chapter parses it again.
            Job::Trim => {
                self.cx = RasterContext::new();
                self.styled.clear();
            }
            #[cfg(feature = "testing")]
            Job::Nudge => {}
        }
    }

    fn refocus(&mut self, focus: usize) {
        self.focus = focus;
        // The kept blocks go with the window, as the cache's chapters do; a new key keeps them.
        self.styled.retain(|&i, _| i.abs_diff(focus) <= 1);
        if let Some((key, _)) = self.key {
            self.todo = self.cache.focus(focus, key);
        }
    }

    /// Drops the raster asks nobody waits for any more: under an older layout, for pages no
    /// longer mounted, or in a chapter that's left the window.
    fn prune(&mut self) {
        let Some((key, generation)) = self.key else {
            self.rasters.clear();
            return;
        };
        let (cache, todo, mounted) = (&self.cache, &self.todo, &self.mounted);
        self.rasters.retain(|(spot, g, _)| {
            *g == generation
                && mounted.contains(spot)
                && (todo.contains(&spot.spine_index) || cache.get(spot.spine_index, &key).is_some())
        });
    }

    /// Whether the tests' gate lets chapter `spine_index` be laid out.
    fn lets(&self, spine_index: usize) -> bool {
        Gate::lets(self.gate.as_ref(), self.opened_at, spine_index)
    }

    /// The focus chapter's layout, then the rasters of chapters laid out, then the neighbours'
    /// layouts.
    fn next(&self) -> Option<Unit> {
        let (key, _) = self.key?;
        if let Some(&first) = self.todo.first()
            && first == self.focus
            && self.lets(first)
        {
            return Some(Unit::Layout(first));
        }
        let drawing = self.raster_hold.as_ref().is_none_or(Gate::is_open);
        if drawing
            && let Some(k) = (self.rasters.iter()).position(|(s, ..)| self.cache.get(s.spine_index, &key).is_some())
        {
            return Some(Unit::Raster(k));
        }
        self.todo.iter().copied().find(|&i| self.lets(i)).map(Unit::Layout)
    }

    fn run(&mut self, unit: Unit, send: &impl Fn(Update)) {
        let Some((key, generation)) = self.key else { return };
        match unit {
            Unit::Layout(spine_index) => {
                self.todo.retain(|&i| i != spine_index);
                // The difference counts this lay-out's parses only: it runs on the worker's one
                // thread, with nothing else using the engine meanwhile.
                #[cfg(feature = "testing")]
                let parsed = self.engine.parses();
                let chapter = self.lay_out(spine_index, &key);
                #[cfg(feature = "testing")]
                {
                    if spine_index == self.opened_at {
                        mark(&self.first_open, |t| &mut t.paginated);
                    }
                    if spine_index == self.focus {
                        let mut t = self.typography_change.lock().unwrap_or_else(|e| e.into_inner());
                        if t.generation == generation && t.paginated.is_none() {
                            let spans = self.engine.spans();
                            let paginated = std::time::Instant::now();
                            t.applied = Some(paginated - spans.typeset - spans.paginate);
                            t.paginated = Some(paginated);
                        }
                    }
                }
                let layers = chapter.pages().iter().map(|p| page_layers(p, &chapter)).collect();
                let chapter = Arc::new(chapter);
                self.cache.insert(spine_index, key, chapter.clone());
                #[cfg(feature = "testing")]
                {
                    if spine_index == self.opened_at {
                        mark(&self.first_open, |t| &mut t.laid_sent);
                    }
                    if spine_index == self.focus {
                        mark_typography(&self.typography_change, generation, |t| &mut t.laid_sent);
                    }
                }
                send(Update::Laid {
                    spine_index,
                    generation,
                    chapter,
                    layers,
                    #[cfg(feature = "testing")]
                    parses: self.engine.parses() - parsed,
                });
            }
            Unit::Raster(k) => {
                let Some((spot, generation, theme)) = self.rasters.remove(k) else {
                    return;
                };
                let Some(chapter) = self.cache.get(spot.spine_index, &key) else {
                    return;
                };
                let Some(page) = chapter.pages().get(spot.page) else {
                    return;
                };
                #[cfg(feature = "testing")]
                if spot.spine_index == self.focus {
                    mark_typography(&self.typography_change, generation, |t| &mut t.raster_received);
                }
                let raster = raster(page, key.scale, theme, &mut self.cx, &self.book);
                let packed = self.gpu_only.then(|| pack(&raster)).flatten();
                #[cfg(feature = "testing")]
                {
                    mark(&self.first_open, |t| &mut t.rastered);
                    mark_theme(&self.theme_change, theme, |t| &mut t.rastered);
                    if spot.spine_index == self.focus {
                        mark_typography(&self.typography_change, generation, |t| &mut t.rastered);
                    }
                }
                send(Update::Drawn {
                    generation,
                    spot,
                    theme,
                    raster,
                    packed,
                });
            }
        }
    }

    /// Lays out content document `spine_index` under `key`, with its text blocks' heading levels
    /// from the same parse (#174): a restyle of its kept blocks if the window has them (#204),
    /// else a parse and cascade, kept for the next key. One that fails to parse is laid out as
    /// one page saying so (logged), so turns pass over it.
    fn lay_out(&mut self, spine_index: usize, key: &LayoutKey) -> Chapter {
        #[cfg(feature = "testing")]
        crate::testing::fault::lay_out_panics(&self.source, spine_index, self.opened_at);
        let styled = match self.styled.entry(spine_index) {
            std::collections::hash_map::Entry::Occupied(kept) => kept.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let href = self.book.spine()[spine_index].clone();
                let bytes = self.book.content_document(spine_index).unwrap_or_default();
                let document = ContentDocument {
                    href: &href,
                    bytes: &bytes,
                };
                // As the counter styles it, so the two count it alike (#360).
                slot.insert(self.engine.style_or_failed(document, &self.book))
            }
        };
        self.engine.restyle(styled, &key.typography, key.viewport)
    }
}

/// Opens the publication and picks where to land: the stored position if its spine index is in
/// the book, else the start of `spine`, or of the first spine document (its cover, #182).
fn open(opening: &Opening) -> Result<(StylesheetCache<Publication>, Position), String> {
    let source = &opening.source;
    let book = StylesheetCache::new(publication(source)?);
    let count = book.spine().len();
    match &opening.position {
        Some(position) if position.spine_index < count => return Ok((book, position.clone())),
        Some(position) => log::warn!(
            "stored position in spine item {} is past the book's {count}: opening at its start",
            position.spine_index
        ),
        None => {}
    }
    let index = match opening.spine {
        Some(i) if i < count => i,
        Some(i) => return Err(format!("--spine {i} is out of range: the book has {count} spine items")),
        None if count > 0 => 0,
        None => return Err(format!("{source}: its spine is empty")),
    };
    let start = Position {
        spine_index: index,
        anchor: TextAnchor::default(),
    };
    Ok((book, start))
}

/// The publication at `source`: the worker's, and the counter's own handle on the same file
/// (#360).
pub(crate) fn publication(source: &Source) -> Result<Publication, String> {
    // A file's open error names its own path; bytes have none, so the book is named here.
    match source {
        Source::Path(path) => Publication::open(path).map_err(|e| e.to_string()),
        Source::CompiledIn(bytes) => Publication::from_bytes(bytes).map_err(|e| format!("couldn't open {source}: {e}")),
    }
}

/// The debug cross-check (#361, ADR-0008): a chapter laid out for the window under a key the book
/// has a count for must have the pages that count says, since the counter's engine and the
/// window's lay out alike; and each entry of `toc` naming that chapter must land, by the shared
/// rule ([`Chapter::target_page`]), on the page the count recorded for it (#375). A mismatch is
/// logged and asserted; release builds skip it.
pub(crate) fn cross_check(counts: &Count, toc: &[TocEntry], spine_index: usize, chapter: &Chapter) {
    if !cfg!(debug_assertions) {
        return;
    }
    let laid = chapter.pages().len();
    let counted = counts.pages.get(spine_index).copied();
    if counted != Some(laid as u32) {
        log::error!("spine {spine_index}: the count says {counted:?} pages, the layout has {laid}");
        debug_assert!(
            false,
            "count cross-check: spine {spine_index} counted as {counted:?} pages, laid out with {laid}"
        );
    }
    for (i, entry) in toc.iter().enumerate() {
        if entry.target.spine_index != spine_index {
            continue;
        }
        let recorded = counts.toc.get(i).copied();
        let lands = chapter.target_page(entry.target.fragment.as_deref());
        if recorded != Some(lands as u32) {
            log::error!("ToC entry {i} (spine {spine_index}): the count says page {recorded:?}, it lands on {lands}");
            debug_assert!(
                false,
                "count cross-check: ToC entry {i} counted on page {recorded:?} of spine {spine_index}, lands on {lands}"
            );
        }
    }
}

/// A link's label by where it goes (#184, #216's ticket 4), for an image link with no `alt`: the
/// ToC label of the chapter an internal link lands in (`spine`; the chrome's label for it), else
/// "Chapter N", as the chrome's "Chapter N of M"; the host of an `http(s)` URL, lower-cased and
/// without `www.` (`example.org`); the address of a `mailto`, percent-decoded
/// (`name@example.org`); anything else, the `href` as the book wrote it. A link to a place in its
/// own document (`#fn1`) and a `data:` URL say only [`IMAGE_LINK`]: the chapter's title would be
/// the one the reader is in, and a `data:` URL is the whole payload (#230's review). Punycode
/// hosts stay as written (no IDNA decoder in the build).
fn target_label(href: &str, spine: Option<usize>, toc: &[TocEntry]) -> String {
    let href = href.trim();
    let scheme = |name: &str| {
        href.get(..name.len())
            .filter(|s| s.eq_ignore_ascii_case(name))
            .map(|_| &href[name.len()..])
    };
    if href.starts_with('#') || scheme("data:").is_some() {
        return IMAGE_LINK.to_string();
    }
    if let Some(spine) = spine {
        return match ook_core::toc::label_for_spine(toc, spine) {
            Some(label) => label.to_string(),
            None => format!("Chapter {}", spine + 1),
        };
    }
    let part = if let Some(rest) = scheme("http://").or_else(|| scheme("https://")) {
        // The authority, less any user and port.
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = authority.rsplit('@').next().unwrap_or_default();
        let host = match host.strip_prefix('[') {
            // An IPv6 literal keeps its colons.
            Some(v6) => v6.split(']').next().unwrap_or_default(),
            None => host.split(':').next().unwrap_or_default(),
        };
        let host = host.to_ascii_lowercase();
        Some(host.strip_prefix("www.").map(str::to_string).unwrap_or(host))
    } else {
        scheme("mailto:").map(|rest| {
            let address = rest.split('?').next().unwrap_or_default();
            percent_encoding::percent_decode_str(address)
                .decode_utf8_lossy()
                .into_owned()
        })
    };
    match part.filter(|p| !p.is_empty()) {
        Some(p) => p,
        None => href.to_string(),
    }
}

/// What a screen reader calls an image link with no `alt` whose target says nothing useful.
const IMAGE_LINK: &str = "image link";

/// Splits a page into one text layer per block (each run of consecutive lines from one text
/// block, given its heading level from the `chapter` the page is in), and the image layers among
/// them (#184).
fn page_layers(page: &Page, chapter: &Chapter) -> PageLayers {
    // Each block's byte range in the page text, up to the end of its last line.
    let mut spans: Vec<(usize, Range<usize>)> = Vec::new();
    for segment in &page.segments {
        match spans.last_mut() {
            Some((block, range)) if *block == segment.block => range.end = segment.text.end,
            _ => spans.push((segment.block, segment.text.clone())),
        }
    }
    // Each block's char boxes and their tight vertical extent (a block with no drawn char sits
    // where the one before it ends).
    let mut end = 0.0f32;
    let laid: Vec<_> = spans
        .into_iter()
        .map(|(block, range)| {
            let first = page.text[..range.start].chars().count();
            let rects = &page.rects[first..first + page.text[range.clone()].chars().count()];
            let (mut y0, mut y1) = (f32::MAX, f32::MIN);
            for r in rects.iter().filter(|r| r[2] > 0.0 || r[3] > 0.0) {
                y0 = y0.min(r[1]);
                y1 = y1.max(r[1] + r[3]);
            }
            if y0 > y1 {
                (y0, y1) = (end, end);
            }
            end = y1;
            (block, range, rects, [y0, y1])
        })
        .collect();
    // The images a screen reader reads or a press follows, each before the first text layer
    // that starts below its top: an image between two paragraphs goes between their layers,
    // one in a line after its block's layer (a node can't sit inside a paragraph's text). But one
    // that opens its block, a drop cap or an initial, goes before that block's layer: the
    // paragraph starts where the eye starts (#186, decision 8 on #216, refined on #230). By the
    // block, not by where the layer starts: a first line with no text drawn (the image, then a
    // `<br/>`) starts the layer below the image (#230's review). Not an image link: the
    // accessibility order is the children's order, which is also Rune's hit-testing order (no
    // z-order of its own at `4007e61`), and the layer after a link would be over it and take its
    // taps; so a link stays after its block's layer.
    let images: Vec<ImageLayer> = (page.images.iter())
        .filter(|image| image.alt.is_some() || image.link.is_some())
        .map(|image| {
            let opened = (image.opens_block)
                .filter(|_| image.link.is_none())
                .and_then(|block| laid.iter().position(|(b, ..)| *b == block));
            ImageLayer {
                rect: image.rect,
                alt: image.alt.clone(),
                link: image.link,
                before: opened.unwrap_or_else(|| laid.iter().filter(|(.., [y0, _])| *y0 <= image.rect[1]).count()),
            }
        })
        .collect();
    // How far down the image links just before text layer `k` reach: that layer starts below
    // them, so they're over the layer before it, which goes on under them and beside them.
    let links_end = |k: usize| {
        (images.iter())
            .filter(|i| i.link.is_some() && i.before == k)
            .map(|i| i.rect[1] + i.rect[3])
            .fold(f32::MIN, f32::max)
    };
    // The layers tile the page in full-width bands split at the gaps' midpoints, so a press in
    // a margin or between two blocks lands on the nearest block's layer, which maps it to its
    // nearest char (#47). Highlights still paint on the char boxes only. A layer after an image
    // link starts below it, so the link (a child before the layer) isn't under the layer.
    let mut texts = Vec::with_capacity(laid.len());
    let mut top = laid.first().map_or(0.0, |&(.., [y0, _])| links_end(0).max(0.0).min(y0));
    for (k, (block, range, rects, [_, y1])) in laid.iter().enumerate() {
        let bottom = laid.get(k + 1).map_or(page.height, |&(.., [next_top, _])| {
            ((y1 + next_top) * 0.5).max(links_end(k + 1)).min(next_top)
        });
        // At least a point tall, and the next layer starts where this one ends: two splits less
        // than a point apart never make a layer that overlaps the next.
        let bottom = bottom.max(top + 1.0);
        let rect = [0.0, top, page.width.max(1.0), bottom - top];
        top = bottom;
        let shifted: Vec<[f32; 4]> = rects
            .iter()
            .map(|r| {
                if r[2] > 0.0 || r[3] > 0.0 {
                    [r[0] - rect[0], r[1] - rect[1], r[2], r[3]]
                } else {
                    *r
                }
            })
            .collect();
        let soft_breaks = page
            .soft_breaks
            .iter()
            .filter(|&&b| range.contains(&b))
            .map(|&b| b - range.start..b - range.start + 1)
            .collect();
        let links = page
            .links
            .iter()
            .enumerate()
            .flat_map(|(region, r)| r.fragments.iter().map(move |f| (region, f)))
            .filter_map(|(region, f)| {
                let text = f.text.clone()?;
                (range.start <= text.start && text.end <= range.end)
                    .then(|| (text.start - range.start..text.end - range.start, region))
            })
            .collect();
        texts.push(BlockText {
            heading: chapter.heading_level(*block),
            rect,
            start: range.start,
            text: PositionedText::new(&page.text[range.clone()], shifted).view_box(rect[2], rect[3]),
            soft_breaks,
            links,
        });
    }
    PageLayers { texts, images }
}

#[cfg(test)]
mod tests {
    use super::{PackedRaster, Picture, Raster, target_label};
    use ook_core::{LinkTarget, TocEntry};

    /// A raster shown as bytes after a packed one lets that one's callback, and the copy in it, go
    /// (a photo a larger text size brought in, #233). Bytes after bytes stay in the same `Pixels`.
    #[test]
    fn bytes_after_a_packed_raster_drop_its_callback() {
        let raster = || Raster {
            width: 8,
            height: 1,
            rgba: vec![255; 32],
        };
        let mut picture = Picture::default();
        let empty = picture.pixels.id();
        picture.show(raster(), None);
        picture.show(raster(), PackedRaster::of(&raster()));
        assert_eq!(picture.pixels.id(), empty);
        picture.show(raster(), None);
        assert_ne!(
            picture.pixels.id(),
            empty,
            "the packed raster's callback is still there"
        );
        let plain = picture.pixels.id();
        picture.show(raster(), None);
        assert_eq!(picture.pixels.id(), plain);
        picture.show(raster(), PackedRaster::of(&raster()));
        assert_eq!(picture.pixels.id(), plain);
    }

    /// An image link's label by where it goes (#218), per kind of target: an internal link's
    /// chapter by its ToC label (the chrome's: an earlier entry's for a document the ToC skips),
    /// else "Chapter N" before any entry, but nothing of the chapter for a place in the link's own
    /// document; an `http(s)` URL's host, lower-cased, without its user, port or `www.`; a
    /// `mailto`'s address, decoded, without its query; a `data:` URL not at all; anything else,
    /// and a URL with no host, as written.
    #[test]
    fn target_label_per_kind() {
        let entry = |label: &str, spine_index| TocEntry {
            label: label.into(),
            depth: 0,
            target: LinkTarget {
                spine_index,
                fragment: None,
            },
        };
        let toc = [entry("Chapter I", 2), entry("Chapter II", 4)];
        let internal = |spine| target_label("x.xhtml", Some(spine), &toc);
        assert_eq!(target_label("#fn1", Some(2), &toc), "image link", "in its own document");
        assert_eq!(internal(2), "Chapter I");
        assert_eq!(internal(3), "Chapter I", "a document the ToC skips");
        assert_eq!(internal(4), "Chapter II");
        assert_eq!(internal(1), "Chapter 2", "before the ToC's first entry");
        for (href, label) in [
            ("https://example.org/longbourn?x=1#top", "example.org"),
            ("HTTP://reader@WWW.Example.org:8080", "example.org"),
            ("mailto:name%40example.org", "name@example.org"),
            ("#fn1", "image link"),
            ("data:image/png;base64,iVBORw0KGgo=", "image link"),
            ("https://[::1]:80/", "::1"),
            ("mailto:name@example.org?subject=Hi", "name@example.org"),
            ("ftp://example.org/netherfield.txt", "ftp://example.org/netherfield.txt"),
            ("https://", "https://"),
        ] {
            assert_eq!(target_label(href, None, &toc), label, "{href}");
        }
    }
}
