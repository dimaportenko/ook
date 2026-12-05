//! The book view's model: a chapter laid out on a worker thread (ADR-0001), handed back through a
//! channel and Rune's `Waker`, with the pages around the current one rasterized there too and
//! shown as `Pixels`.
//!
//! Each page also gets one glyph-less text layer per block it shows ([`BlockText`]), for
//! selection, copy and accessibility (#23).
//!
//! The worker owns the publication and the book engine. The UI thread only sends it the
//! viewport and the pages it wants drawn, and receives finished pages and rasters, so it never
//! waits on layout or rasterizing.
//!
//! The reading position is a text anchor held here (ADR-0003). Only navigation sets it: opening
//! the chapter and page turns. A new layout lands on `page_of(anchor)` and leaves it alone, so
//! any number of resizes can't drift it.

use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ook_core::{Position, Publication, ReadingSettings, TextAnchor};
use ook_layout::{BookEngine, Chapter, ContentDocument, Page, RasterContext, ReaderEngine, Viewport, raster};
use rune::{Pixels, PositionedText, Waker};

use crate::{Services, Source};

/// How many pages either side of the current one stay mounted, and rasterized (#25).
const MOUNTED: usize = 2;

/// How long a resize has to pause before the chapter is laid out again (#13): until then the old
/// pages stay.
const RESIZE_DEBOUNCE: f64 = 0.150;

/// What the book view knows about its chapter.
#[derive(Clone, Debug)]
pub enum Status {
    /// Opening the publication or laying out the chapter.
    Loading,
    Ready,
    Failed(String),
}

/// A chapter of a publication, laid out on a worker.
pub struct Book {
    jobs: Sender<Job>,
    updates: Receiver<Update>,
    status: Status,
    spine_index: Option<usize>,
    chapter: Option<Arc<Chapter>>,
    /// Each page's block text layers, by page index.
    texts: Vec<Vec<BlockText>>,
    /// The page the reader is on, as an index into the chapter's pages.
    current: usize,
    /// The reading position: set by opening the chapter and by turns, never by a layout.
    position: Option<Position>,
    /// The mounted pages' rasters, by page index. A page asked of the worker and not drawn yet
    /// is here too, so it's asked for once.
    rasters: HashMap<usize, Slot>,
    /// The viewport and scale the book view was last laid out at, and how many layouts were
    /// asked for (the worker drops all but the latest).
    viewport: Option<(Viewport, f32)>,
    generation: u64,
    /// The generation of the layout `chapter` holds.
    laid: u64,
    /// A size the view took since, waiting for the resize to pause: it's laid out at the
    /// deadline (on the app's clock) unless it changes again first.
    resizing: Option<(Viewport, f32, f64)>,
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
    /// The block's text and char boxes, relative to `rect`.
    pub text: PositionedText,
    /// Byte ranges in the layer's text of the soft wraps, which copying drops.
    pub soft_breaks: Vec<Range<usize>>,
}

/// A mounted page's raster.
struct Slot {
    pixels: Pixels,
    drawn: bool,
}

enum Job {
    Layout {
        viewport: Viewport,
        scale: f32,
        generation: u64,
    },
    Raster {
        page: usize,
        generation: u64,
        /// The pages mounted when this was asked: the worker skips asks for pages that have
        /// gone by the time it gets to them.
        mounted: RangeInclusive<usize>,
    },
    /// Drop the glyph cache (a memory warning).
    Trim,
}

enum Update {
    Opened {
        spine_index: usize,
    },
    Laid {
        generation: u64,
        chapter: Arc<Chapter>,
        texts: Vec<Vec<BlockText>>,
    },
    Drawn {
        generation: u64,
        page: usize,
        raster: ook_layout::Raster,
    },
    Failed(String),
}

impl Book {
    /// Opens `services`' publication on a new worker thread, which calls `wake` whenever it has
    /// something for the UI.
    pub fn open(services: Services, wake: Waker) -> Book {
        let (jobs, job_rx) = channel();
        let (update_tx, updates) = channel();
        std::thread::Builder::new()
            .name("ook-layout".into())
            .spawn(move || worker(services.publication, services.spine, job_rx, update_tx, wake))
            .expect("spawn the layout worker");
        Book {
            jobs,
            updates,
            status: Status::Loading,
            spine_index: None,
            chapter: None,
            texts: Vec::new(),
            current: 0,
            position: None,
            rasters: HashMap::new(),
            viewport: None,
            generation: 0,
            laid: 0,
            resizing: None,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The spine index of the chapter shown, once the publication is open.
    pub fn spine_index(&self) -> Option<usize> {
        self.spine_index
    }

    /// The chapter's pages, once laid out.
    pub fn pages(&self) -> &[Page] {
        self.chapter.as_deref().map_or(&[], Chapter::pages)
    }

    /// The reading position, once the chapter is open: the text anchor of the first char of the
    /// page the reader last turned to.
    pub fn position(&self) -> Option<&Position> {
        self.position.as_ref()
    }

    /// The block text layers of page `index`.
    pub fn texts(&self, index: usize) -> &[BlockText] {
        self.texts.get(index).map_or(&[], Vec::as_slice)
    }

    /// The page the reader is on, as an index into [`Book::pages`].
    pub fn current(&self) -> usize {
        self.current
    }

    /// The pages kept mounted: the current one and up to two either side.
    pub fn mounted(&self) -> RangeInclusive<usize> {
        let last = self.pages().len().saturating_sub(1);
        self.current.saturating_sub(MOUNTED)..=(self.current + MOUNTED).min(last)
    }

    /// The raster of page `index`, once the worker has drawn it.
    pub fn pixels(&self, index: usize) -> Option<&Pixels> {
        self.rasters.get(&index).filter(|r| r.drawn).map(|r| &r.pixels)
    }

    /// Whether the book view is still waiting for anything: the chapter, or a mounted page's
    /// raster.
    pub fn busy(&self) -> bool {
        match self.status {
            Status::Loading => true,
            Status::Ready | Status::Failed(_) => self.owed(),
        }
    }

    /// Whether the worker owes the UI an update: the publication opening, a layout asked for, or
    /// a mounted page's raster. Not so while loading once the publication is open and before the
    /// view has asked for its first layout (#52): that's the UI's move, on its next frame.
    pub(crate) fn owed(&self) -> bool {
        match self.status {
            Status::Loading => self.spine_index.is_none() || self.laid != self.generation,
            Status::Ready => self.laid != self.generation || self.rasters.values().any(|r| !r.drawn),
            Status::Failed(_) => false,
        }
    }

    /// A page turn: `delta` pages forward (or back, if negative). At the chapter's first or last
    /// page it does nothing. True when the page changed.
    pub fn turn(&mut self, delta: isize) -> bool {
        let (Status::Ready, Some(chapter)) = (&self.status, &self.chapter) else {
            return false;
        };
        let last = chapter.pages().len() - 1;
        let to = self.current.saturating_add_signed(delta).min(last);
        if to == self.current {
            return false;
        }
        let anchor = chapter.anchor_of(to);
        self.current = to;
        self.navigate(anchor);
        self.mount();
        true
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

    /// Moves the reading position: only opening the chapter and turns call this.
    fn navigate(&mut self, anchor: TextAnchor) {
        self.position = Some(Position {
            // The worker reports the spine index before any layout.
            spine_index: self.spine_index.unwrap_or_default(),
            anchor,
        });
    }

    /// Lays the chapter out at the size a resize paused at, once its deadline has passed.
    pub fn settle_resize(&mut self, now: f64) {
        if let Some((viewport, scale, due)) = self.resizing
            && now >= due
        {
            self.resizing = None;
            self.lay_out(viewport, scale);
        }
    }

    fn lay_out(&mut self, viewport: Viewport, scale: f32) {
        self.viewport = Some((viewport, scale));
        self.generation += 1;
        let _ = self.jobs.send(Job::Layout {
            viewport,
            scale,
            generation: self.generation,
        });
    }

    /// Takes in whatever the worker has finished. True when something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(update) = self.updates.try_recv() {
            changed |= self.apply(update);
        }
        changed
    }

    /// Waits up to `timeout` for the worker's next update and applies it: for tests, which
    /// can't let wall-clock time decide what they see.
    pub(crate) fn wait(&mut self, timeout: Duration) -> bool {
        match self.updates.recv_timeout(timeout) {
            Ok(update) => {
                self.apply(update);
                true
            }
            Err(_) => false,
        }
    }

    fn apply(&mut self, update: Update) -> bool {
        match update {
            Update::Opened { spine_index } => self.spine_index = Some(spine_index),
            Update::Laid {
                generation,
                chapter,
                texts,
            } => {
                if generation != self.generation {
                    return false;
                }
                // Opening the chapter sets the reading position; a new layout only finds it.
                match &self.position {
                    Some(position) => self.current = chapter.page_of(&position.anchor),
                    None => {
                        self.current = 0;
                        self.navigate(chapter.anchor_of(0));
                    }
                }
                self.chapter = Some(chapter);
                self.texts = texts;
                self.laid = generation;
                self.rasters.clear();
                self.status = Status::Ready;
                self.mount();
            }
            Update::Drawn {
                generation,
                page,
                raster,
            } => {
                if generation != self.generation {
                    return false;
                }
                let Some(slot) = self.rasters.get_mut(&page) else {
                    return false;
                };
                slot.pixels.set(raster.width, raster.height, raster.rgba);
                slot.drawn = true;
            }
            Update::Failed(e) => self.status = Status::Failed(e),
        }
        true
    }

    /// Keeps the rasters of the mounted pages, nearest the current page first, and lets the
    /// others go.
    fn mount(&mut self) {
        let mounted = self.mounted();
        self.rasters.retain(|i, _| mounted.contains(i));
        let mut wanted: Vec<usize> = mounted.clone().filter(|i| !self.rasters.contains_key(i)).collect();
        wanted.sort_by_key(|&i| i.abs_diff(self.current));
        for page in wanted {
            self.rasters.insert(
                page,
                Slot {
                    pixels: Pixels::new(),
                    drawn: false,
                },
            );
            let _ = self.jobs.send(Job::Raster {
                page,
                generation: self.generation,
                mounted: mounted.clone(),
            });
        }
    }
}

fn worker(source: Source, spine: Option<usize>, jobs: Receiver<Job>, updates: Sender<Update>, wake: Waker) {
    let send = |update: Update| {
        let _ = updates.send(update);
        wake();
    };
    let mut engine = ReaderEngine::new();
    let (book, spine_index) = match open(&source, spine, &engine) {
        Ok(opened) => opened,
        Err(e) => return send(Update::Failed(e)),
    };
    let href = book.spine()[spine_index].clone();
    let bytes = book.content_document(spine_index).unwrap_or_default();
    send(Update::Opened { spine_index });
    let document = ContentDocument {
        href: &href,
        bytes: &bytes,
    };
    // Which text blocks are headings: the same for every layout of the chapter.
    let headings: Vec<Option<u32>> = engine
        .blocks(document, &ReadingSettings::default())
        .map(|tree| tree.text_blocks().iter().map(|b| heading_level(&b.tag)).collect())
        .unwrap_or_default();

    let theme = ReadingSettings::default().theme;
    let mut cx = RasterContext::new();
    // The latest layout: its generation, scale and chapter.
    let mut laid: Option<(u64, f32, Arc<Chapter>)> = None;
    while let Ok(first) = jobs.recv() {
        // Latest wins: a newer viewport makes the older ones, and their rasters, moot.
        let mut batch = vec![first];
        batch.extend(jobs.try_iter());
        // A memory warning anywhere in the batch frees the glyph cache before anything is drawn;
        // the next raster builds it again.
        let jobs_in = batch.len();
        batch.retain(|j| !matches!(j, Job::Trim));
        if batch.len() != jobs_in {
            cx = RasterContext::new();
        }
        let newest_layout = batch.iter().rposition(|j| matches!(j, Job::Layout { .. }));
        // Turns that went by while the worker was busy unmounted some pages: skip those.
        let still_mounted = batch.iter().rev().find_map(|j| match j {
            Job::Raster { mounted, .. } => Some(mounted.clone()),
            Job::Layout { .. } | Job::Trim => None,
        });
        for job in batch.into_iter().skip(newest_layout.unwrap_or(0)) {
            match job {
                Job::Layout {
                    viewport,
                    scale,
                    generation,
                } => match engine.paginate(document, &book, &ReadingSettings::default(), viewport) {
                    Ok(chapter) => {
                        let texts = chapter.pages().iter().map(|p| block_texts(p, &headings)).collect();
                        let chapter = Arc::new(chapter);
                        laid = Some((generation, scale, chapter.clone()));
                        send(Update::Laid {
                            generation,
                            chapter,
                            texts,
                        });
                    }
                    Err(e) => send(Update::Failed(format!("{href}: {e}"))),
                },
                // Taken out of the batch above.
                Job::Trim => {}
                Job::Raster { page, generation, .. } => {
                    if still_mounted.as_ref().is_some_and(|m| !m.contains(&page)) {
                        continue;
                    }
                    let Some((_, scale, chapter)) = laid.as_ref().filter(|(g, ..)| *g == generation) else {
                        continue;
                    };
                    let Some(p) = chapter.pages().get(page) else { continue };
                    let raster = raster(p, *scale, theme, &mut cx);
                    send(Update::Drawn {
                        generation,
                        page,
                        raster,
                    });
                }
            }
        }
    }
}

/// Opens the publication and picks the content document: `spine`, or the first one whose body
/// has text.
fn open(source: &Source, spine: Option<usize>, engine: &ReaderEngine) -> Result<(Publication, usize), String> {
    let book = match source {
        Source::Path(path) => Publication::open(path),
        Source::CompiledIn(bytes) => Publication::from_bytes(bytes),
    }
    .map_err(|e| format!("{source}: {e}"))?;
    let count = book.spine().len();
    let index = match spine {
        Some(i) if i < count => i,
        Some(i) => return Err(format!("--spine {i} is out of range: the book has {count} spine items")),
        None => (0..count)
            .find(|&i| {
                let bytes = book.content_document(i).unwrap_or_default();
                engine.has_text(ContentDocument {
                    href: &book.spine()[i],
                    bytes: &bytes,
                })
            })
            .ok_or_else(|| format!("{source}: no content document has text"))?,
    };
    Ok((book, index))
}

/// The heading level of a block's tag: 1 for `h1` up to 6 for `h6`.
fn heading_level(tag: &str) -> Option<u32> {
    let level = tag.strip_prefix('h')?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

/// Splits a page into one text layer per block: each run of consecutive lines from one text
/// block, given its heading level from `headings` (by text block index).
fn block_texts(page: &Page, headings: &[Option<u32>]) -> Vec<BlockText> {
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
    // The layers tile the page in full-width bands split at the gaps' midpoints, so a press in
    // a margin or between two blocks lands on the nearest block's layer, which maps it to its
    // nearest char (#47). Highlights still paint on the char boxes only.
    let mut texts = Vec::with_capacity(laid.len());
    let mut top = 0.0;
    for (k, (block, range, rects, [_, y1])) in laid.iter().enumerate() {
        let bottom = laid
            .get(k + 1)
            .map_or(page.height, |&(_, _, _, [next_top, _])| (y1 + next_top) * 0.5);
        let rect = [0.0, top, page.width.max(1.0), (bottom - top).max(1.0)];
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
        texts.push(BlockText {
            heading: headings.get(*block).copied().flatten(),
            rect,
            text: PositionedText::new(&page.text[range.clone()], shifted).view_box(rect[2], rect[3]),
            soft_breaks,
        });
    }
    texts
}
