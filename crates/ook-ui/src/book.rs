//! The book view's model: a chapter laid out on a worker thread (ADR-0001), handed back through a
//! channel and Rune's `Waker`, and its current page shown as `Pixels`.
//!
//! The worker owns the publication and the book engine. The UI thread only sends it the
//! viewport and receives finished pages, so it never waits on layout.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ook_core::{Publication, ReadingSettings};
use ook_layout::{BookEngine, ContentDocument, Page, RasterContext, ReaderEngine, Viewport, raster};
use rune::{Pixels, Waker};

use crate::Services;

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
    /// The current page's raster.
    pixels: Pixels,
    /// The viewport and scale the book view was last laid out at, and how many layouts were
    /// asked for (the worker drops all but the latest).
    viewport: Option<(Viewport, f32)>,
    generation: u64,
}

enum Job {
    Layout {
        viewport: Viewport,
        scale: f32,
        generation: u64,
    },
}

enum Update {
    Opened {
        spine_index: usize,
    },
    Laid {
        generation: u64,
        pages: Arc<Vec<Page>>,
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
            pixels: Pixels::new(),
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

    pub fn pixels(&self) -> &Pixels {
        &self.pixels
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
            Update::Laid {
                generation,
                pages,
                raster,
            } => {
                if generation != self.generation {
                    return false;
                }
                self.pages = pages;
                self.pixels.set(raster.width, raster.height, raster.rgba);
                self.status = Status::Ready;
            }
            Update::Failed(e) => self.status = Status::Failed(e),
        }
        true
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

    let mut cx = RasterContext::new();
    while let Ok(mut job) = jobs.recv() {
        // Latest wins: a newer viewport makes the older ones moot.
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let Job::Layout {
            viewport,
            scale,
            generation,
        } = job;
        let document = ContentDocument {
            href: &href,
            bytes: &bytes,
        };
        match engine.paginate(document, &book, &ReadingSettings::default(), viewport) {
            Ok(pages) => {
                let raster = raster(&pages[0], scale, ReadingSettings::default().theme, &mut cx);
                send(Update::Laid {
                    generation,
                    pages: Arc::new(pages),
                    raster,
                });
            }
            Err(e) => send(Update::Failed(format!("{href}: {e}"))),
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
