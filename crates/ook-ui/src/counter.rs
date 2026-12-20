//! The book counter (#360, ADR-0008): a book's **page count** under the window's layout key,
//! counted on a thread of its own, at utility QoS, with an engine of its own.
//!
//! It shares nothing with the layout worker but the book's source, a cancel flag and Rune's
//! `Waker`: it opens its own `Publication` on the same file (or bytes), registers the book's fonts
//! in its own `ReaderEngine` (#183: the same faces the worker's sees) and reads each stylesheet
//! once through its own `StylesheetCache`. It lays out every spine item in order, keeping only
//! the page count and the page each ToC entry lands on in it (#375), and checks the cancel flag
//! between chapters. When it's done it sends one message with the whole count, wakes the app
//! once, drops the engine and the publication, and the thread ends: no per-chapter progress, each
//! of which would be a frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use ook_core::LinkTarget;
use ook_layout::{BookFonts, Count, LayoutKey, ReaderEngine, StylesheetCache, count_pages};
use rune::Waker;

use crate::Source;
use crate::gate::Gate;

/// A count under way for one layout (the book's `generation`), or finished and not yet taken.
pub(crate) struct Counter {
    pub(crate) generation: u64,
    cancel: Arc<AtomicBool>,
    /// The count, or `None` when it failed (a panic, or a book the counter couldn't open).
    result: Receiver<Option<Count>>,
    /// What a test waited for, left for the next poll to take in, as the counter's wake would.
    #[cfg(feature = "testing")]
    waited: Option<Counted>,
    /// The thread, for a test to join once the book has dropped this counter
    /// (`testing::join_dropped_counters`).
    #[cfg(feature = "testing")]
    pub(crate) thread: Option<std::thread::JoinHandle<()>>,
}

/// What a counter has for the book.
pub(crate) enum Counted {
    /// Still counting.
    Not,
    Done(Count),
    /// It failed: the folio keeps the chapter part, and the book stays readable.
    Failed,
}

impl Counter {
    /// Starts counting `source` under `key` for layout `generation` on a new thread, which calls
    /// `wake` once, when the count is in. `toc` is the book's ToC's targets, in entry order (#375):
    /// the count records each one's page in its chapter. `between` is the tests' hold between its
    /// chapters (never set in the apps): closed, the count waits before each chapter after the
    /// first.
    pub(crate) fn start(
        source: Source,
        key: LayoutKey,
        toc: Vec<LinkTarget>,
        generation: u64,
        wake: Waker,
        between: Option<Gate>,
    ) -> Counter {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, result) = channel();
        let flag = cancel.clone();
        let spawned = std::thread::Builder::new().name("ook-count".into()).spawn(move || {
            utility_qos();
            let Some(counts) = run(&source, &key, &toc, &flag, between.as_ref()) else {
                return;
            };
            // The book has moved on: nobody is waiting, so no wake.
            if flag.load(Ordering::Relaxed) {
                return;
            }
            let _ = tx.send(counts);
            wake();
        });
        let thread = spawned.map_err(|e| log::warn!("the page count didn't start: {e}")).ok();
        #[cfg(not(feature = "testing"))]
        drop(thread);
        Counter {
            generation,
            cancel,
            result,
            #[cfg(feature = "testing")]
            waited: None,
            #[cfg(feature = "testing")]
            thread,
        }
    }

    /// Takes the count in, if it's come.
    pub(crate) fn take(&mut self) -> Counted {
        #[cfg(feature = "testing")]
        if let Some(waited) = self.waited.take() {
            return waited;
        }
        match self.result.try_recv() {
            Ok(Some(counts)) => Counted::Done(counts),
            Ok(None) | Err(TryRecvError::Disconnected) => Counted::Failed,
            Err(TryRecvError::Empty) => Counted::Not,
        }
    }

    /// Waits up to `timeout` for the count, and leaves it for the next [`Counter::take`]: for
    /// tests, which can't let the wall clock decide what they see. True when it came.
    #[cfg(feature = "testing")]
    pub(crate) fn wait(&mut self, timeout: std::time::Duration) -> bool {
        if self.waited.is_none() {
            self.waited = match self.result.recv_timeout(timeout) {
                Ok(Some(counts)) => Some(Counted::Done(counts)),
                Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Some(Counted::Failed),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            };
        }
        self.waited.is_some()
    }
}

/// A new key or closing the book drops the counter, which stops after the chapter in progress.
impl Drop for Counter {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The count, `Some(None)` when it failed, or `None` when it was cancelled. A panic in the count
/// (author CSS reaches a lot of layout code) is caught, as the worker's is (#129), and logged
/// once: a count failure never fails the book.
///
/// The panic is printed twice, as the layout worker's is: once by the default panic hook (with
/// the location), once here as the count's one line.
fn run(
    source: &Source,
    key: &LayoutKey,
    toc: &[LinkTarget],
    cancel: &AtomicBool,
    between: Option<&Gate>,
) -> Option<Option<Count>> {
    // Unwinding is what makes this catch work: no profile may set `panic = "abort"`.
    let counted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        count(source, key, toc, cancel, between)
    }));
    match counted {
        Ok(Ok(counts)) => counts.map(Some),
        Ok(Err(e)) => {
            log::warn!("the page count couldn't open the book: {e}");
            Some(None)
        }
        Err(panic) => {
            let detail = (panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no reason given".into());
            eprintln!("ook: the page count stopped: {detail}");
            Some(None)
        }
    }
}

/// Opens the book, registers its fonts and counts it, with each of `toc`'s pages in its chapter,
/// `None` once cancelled.
fn count(
    source: &Source,
    key: &LayoutKey,
    toc: &[LinkTarget],
    cancel: &AtomicBool,
    between: Option<&Gate>,
) -> Result<Option<Count>, String> {
    #[cfg(feature = "testing")]
    crate::testing::fault::count_panics(source);
    let book = StylesheetCache::new(crate::book::publication(source)?);
    // Cancelled while opening: skip the fonts (up to ~25 ms) too.
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(&book), &book);
    Ok(count_pages(&mut engine, &book, key, toc, |spine_index| {
        if spine_index > 0
            && let Some(gate) = between
        {
            gate.wait_open();
        }
        !cancel.load(Ordering::Relaxed)
    }))
}

/// Utility QoS (#359 §1): iOS may run the count on the efficiency cores, leaving the performance
/// cores to the main thread and the layout worker.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn utility_qos() {
    // SAFETY: sets the calling thread's own QoS class; no pointers are passed.
    let failed = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
    if failed != 0 {
        log::warn!("the page count runs at its default QoS: error {failed}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn utility_qos() {}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    /// The counter's thread runs at utility QoS (#359 §1), read back from the system: on the
    /// iPhone that lets it run on the efficiency cores. Where it runs is the device round's (#366).
    #[test]
    fn the_count_runs_at_utility_qos() {
        let class = std::thread::spawn(|| {
            super::utility_qos();
            let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
            let mut priority = 0;
            // SAFETY: reads the calling thread's own QoS into two locals.
            let read = unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut priority) };
            assert_eq!(read, 0);
            class
        })
        .join()
        .expect("the thread ran");
        assert!(matches!(class, libc::qos_class_t::QOS_CLASS_UTILITY));
    }
}
