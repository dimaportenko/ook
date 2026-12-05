//! The book view's model: a chapter laid out on a worker thread (ADR-0001), handed back through a
//! channel and Rune's `Waker`, with the pages around the current one rasterized there too and
//! shown as `Pixels`.
//!
//! The worker owns the publication and the book engine. The UI thread only sends it the
//! viewport and the pages it wants drawn, and receives finished pages and rasters, so it never
//! waits on layout or rasterizing.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ook_core::{Publication, ReadingSettings};
use ook_layout::{BookEngine, ContentDocument, Page, RasterContext, ReaderEngine, Viewport, raster};
use rune::{Pixels, Waker};

use crate::Services;

/// How many pages either side of the current one stay mounted, and rasterized (#25).
const MOUNTED: usize = 2;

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
    pages: Arc<Vec<Page>>,
    /// The page the reader is on, as an index into `pages`.
    current: usize,
    /// The mounted pages' rasters, by page index. A page asked of the worker and not drawn yet
    /// is here too, so it's asked for once.
    rasters: HashMap<usize, Slot>,
    /// The viewport and scale the book view was last laid out at, and how many layouts were
    /// asked for (the worker drops all but the latest).
    viewport: Option<(Viewport, f32)>,
    generation: u64,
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
}

enum Update {
    Opened {
        spine_index: usize,
    },
    Laid {
        generation: u64,
        pages: Arc<Vec<Page>>,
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
            pages: Arc::default(),
            current: 0,
            rasters: HashMap::new(),
            viewport: None,
            generation: 0,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The spine index of the chapter shown, once the publication is open.
    pub fn spine_index(&self) -> Option<usize> {
        self.spine_index
    }

    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// The page the reader is on, as an index into [`Book::pages`].
    pub fn current(&self) -> usize {
        self.current
    }

    /// The pages kept mounted: the current one and up to two either side.
    pub fn mounted(&self) -> RangeInclusive<usize> {
        let last = self.pages.len().saturating_sub(1);
        self.current.saturating_sub(MOUNTED)..=(self.current + MOUNTED).min(last)
    }

    /// The raster of page `index`, once the worker has drawn it.
    pub fn pixels(&self, index: usize) -> Option<&Pixels> {
        self.rasters.get(&index).filter(|r| r.drawn).map(|r| &r.pixels)
    }

    /// Whether the worker still owes the UI anything: the layout, or a mounted page's raster.
    pub fn busy(&self) -> bool {
        match self.status {
            Status::Loading => true,
            Status::Ready => self.rasters.values().any(|r| !r.drawn),
            Status::Failed(_) => false,
        }
    }

    /// A page turn: `delta` pages forward (or back, if negative). At the chapter's first or last
    /// page it does nothing. True when the page changed.
    pub fn turn(&mut self, delta: isize) -> bool {
        if !matches!(self.status, Status::Ready) {
            return false;
        }
        let last = self.pages.len().saturating_sub(1);
        let to = self.current.saturating_add_signed(delta).min(last);
        if to == self.current {
            return false;
        }
        self.current = to;
        self.mount();
        true
    }

    /// The book view now has this size (points) at this scale: lay the chapter out for it.
    pub fn resize(&mut self, viewport: Viewport, scale: f32) {
        if self.viewport == Some((viewport, scale)) {
            return;
        }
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
            Update::Laid { generation, pages } => {
                if generation != self.generation {
                    return false;
                }
                self.current = self.current.min(pages.len().saturating_sub(1));
                self.pages = pages;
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

fn worker(path: PathBuf, spine: Option<usize>, jobs: Receiver<Job>, updates: Sender<Update>, wake: Waker) {
    let send = |update: Update| {
        let _ = updates.send(update);
        wake();
    };
    let mut engine = ReaderEngine::new();
    let (book, spine_index) = match open(&path, spine, &engine) {
        Ok(opened) => opened,
        Err(e) => return send(Update::Failed(e)),
    };
    let href = book.spine()[spine_index].clone();
    let bytes = book.content_document(spine_index).unwrap_or_default();
    send(Update::Opened { spine_index });

    let theme = ReadingSettings::default().theme;
    let mut cx = RasterContext::new();
    // The latest layout: its generation, scale and pages.
    let mut laid: Option<(u64, f32, Arc<Vec<Page>>)> = None;
    while let Ok(first) = jobs.recv() {
        // Latest wins: a newer viewport makes the older ones, and their rasters, moot.
        let mut batch = vec![first];
        batch.extend(jobs.try_iter());
        let newest_layout = batch.iter().rposition(|j| matches!(j, Job::Layout { .. }));
        // Turns that went by while the worker was busy unmounted some pages: skip those.
        let still_mounted = batch.iter().rev().find_map(|j| match j {
            Job::Raster { mounted, .. } => Some(mounted.clone()),
            Job::Layout { .. } => None,
        });
        for job in batch.into_iter().skip(newest_layout.unwrap_or(0)) {
            match job {
                Job::Layout {
                    viewport,
                    scale,
                    generation,
                } => {
                    let document = ContentDocument {
                        href: &href,
                        bytes: &bytes,
                    };
                    match engine.paginate(document, &book, &ReadingSettings::default(), viewport) {
                        Ok(pages) => {
                            let pages = Arc::new(pages);
                            laid = Some((generation, scale, pages.clone()));
                            send(Update::Laid { generation, pages });
                        }
                        Err(e) => send(Update::Failed(format!("{href}: {e}"))),
                    }
                }
                Job::Raster { page, generation, .. } => {
                    if still_mounted.as_ref().is_some_and(|m| !m.contains(&page)) {
                        continue;
                    }
                    let Some((_, scale, pages)) = laid.as_ref().filter(|(g, ..)| *g == generation) else {
                        continue;
                    };
                    let Some(p) = pages.get(page) else { continue };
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
fn open(path: &std::path::Path, spine: Option<usize>, engine: &ReaderEngine) -> Result<(Publication, usize), String> {
    let book = Publication::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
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
            .ok_or_else(|| format!("{}: no content document has text", path.display()))?,
    };
    Ok((book, index))
}
