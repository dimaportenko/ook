//! The library worker and the imports it runs (#107, ADR-0006): the files picked after Add are
//! staged on a worker thread (copied into `books/.staging/`, metadata read, cover written: the
//! slow file work) and committed here, on the UI thread, which owns the one database
//! connection (a rename and one small transaction per book).
//!
//! The worker is fed jobs over a channel and answers through Rune's `Waker`, as the layout
//! worker does (`book.rs`). It starts with the first batch, so a library nobody imports into
//! runs no thread. A batch picked while one is running queues behind it, and the two report as
//! one run. While nothing is owed, nothing wakes the app: the library draws nothing at rest.
//!
//! **One bad file costs only itself** (#102 story 19). A file whose staging panics (the zip or
//! XML parser on a hostile EPUB) is caught and counted as one failure, and the worker goes on to
//! the next. If the worker dies anyway, it wakes the app as it goes; the app's poll sees the
//! channel closed, counts every file it still owed as failed, and ends the run, and the next Add
//! starts a new worker. So a run always ends.
//!
//! **Shutdown and orphans.** The worker is never joined. It ends when its job channel closes:
//! when the library's state goes (the app quits, or the shelf becomes `Shelf::Failed` after a
//! list error). A worker orphaned that way still finishes the file in hand, then its `send`
//! fails and it ends; what it staged stays in `books/.staging/`. A copy cut off by the app
//! quitting mid-write stays there too. Both are swept by the next `Library::open`, which empties
//! `.staging/` (ook-core's contract). That sweep must not run while an orphan is still staging:
//! nothing reopens the library from `Shelf::Failed` today, and a ticket that adds a retry must
//! wait for (or not sweep under) the old worker.
//!
//! **Cover decodes** (#110) run on the same worker, beside the imports: the library asks for a
//! cover by its file name and the box it's drawn in, and the worker reads the file and decodes it
//! to fill that box (`ook_layout::decode_image_filling`). A decode asked for while a later one
//! for the same cover waits in the queue is answered as superseded without decoding, so a window
//! being resized asks for many sizes but the worker decodes only the latest. Every decode asked
//! for is owed one answer, as every file is, so `testing::settle` waits for exactly those. A
//! worker that dies owes no decode: the library forgets what it asked for and asks again.
//!
//! **A cover that ends the app** (#430) is noted on disk while it's decoded (`CoverNotes`). At the
//! next launch it's a suspect: it's decoded only once the worker owes nothing, so a crash or a hang
//! comes after every other cover and import asked for. If that ends the app too, it isn't decoded
//! again under this build, and the book keeps its placeholder.
//!
//! On iOS the picked files are open in place, inside the security scope RuneView keeps open for
//! each picked URL, and staging copies them then (ADR-0006). RuneView keeps the scopes of the
//! **64 most recently picked files across picks** (Rune's `MAX_ACTIVE_SCOPES`, a FIFO), so a
//! second batch picked while the first is still staging can close the oldest scopes of the
//! first before the worker reaches them: those files fail and are counted (nothing hangs). Rune
//! opens in place without `NSFileCoordinator`, so an iCloud file not yet downloaded is a #112
//! walk check. **No headless test reaches the scope:** the walk imports from Files on the phone.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use ook_core::library::{CoverNotes, Importer, Library, Staged, Strikes};
use ook_layout::{ImageBox, Raster};
use rune::Waker;

use crate::Clock;
use crate::gate::Gate;

/// What the library worker is asked to do.
enum Job {
    /// Stage each file, in order.
    Import(Vec<PathBuf>),
    /// Decode the cover file `path` (stored as `name`) to fill `size`.
    Decode {
        name: String,
        path: PathBuf,
        size: ImageBox,
    },
}

/// What the worker answers: one per file staged, one per decode asked for.
enum Done {
    /// One file staged, or why it couldn't be.
    Staged {
        source: PathBuf,
        staged: Result<Staged, String>,
    },
    Decoded(Decoded),
}

/// A cover decoded for the box it was asked for.
pub(crate) struct Decoded {
    pub(crate) name: String,
    pub(crate) size: ImageBox,
    /// The raster, or why there's none (the file is gone, or the image is corrupt or too
    /// large); `None` when a later decode of the same cover was already queued.
    pub(crate) raster: Option<Result<Raster, String>>,
}

/// The tests' stand-in for the image decoder (`testing::BadCover`): given the cover's file and the
/// box to fill, as [`decode_cover`] is.
#[derive(Clone)]
pub struct CoverDecoder(pub(crate) Arc<DecodeCover>);

type DecodeCover = dyn Fn(&Path, ImageBox) -> Result<Raster, String> + Send + Sync;

/// The worker's ends of its channels.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

/// The tests' holds on the worker: before each file it stages, and before each cover it decodes.
/// Always `None` in the apps.
#[derive(Clone, Default)]
pub(crate) struct Holds {
    pub(crate) imports: Option<Gate>,
    pub(crate) covers: Option<Gate>,
    /// Decodes in place of [`decode_cover`].
    pub(crate) decoder: Option<CoverDecoder>,
}

impl Holds {
    #[cfg(feature = "testing")]
    /// Whether a hold is closed with work behind it: then the worker is parked and everything
    /// queued after that work waits too.
    fn holding(&self, files: usize, decodes: usize) -> bool {
        let closed = |gate: &Option<Gate>| gate.as_ref().is_some_and(|g| !g.is_open());
        (closed(&self.imports) && files > 0) || (closed(&self.covers) && decodes > 0)
    }
}

/// What the worker works with beside its importer.
#[derive(Clone)]
pub(crate) struct Tools {
    pub(crate) notes: Arc<CoverNotes>,
    pub(crate) clock: Clock,
    pub(crate) holds: Holds,
}

impl Worker {
    fn spawn(importer: Importer, tools: Tools, wake: Waker) -> Worker {
        let (jobs, job_rx) = channel();
        let (done_tx, done) = channel();
        std::thread::Builder::new()
            .name("ook-library".into())
            .spawn(move || run(importer, tools, job_rx, done_tx, wake))
            .expect("spawn the library worker");
        Worker { jobs, done }
    }
}

/// The worker's answer channel, closed and then the app woken when the worker ends, however it
/// ends (a panic too), so the app's poll finds the channel closed and ends the run. Closing
/// first is by construction: a wake before the close would find the channel empty and no wake
/// would follow. (No headless test can force that interleaving: #107's review, row V.)
struct Ending {
    done: Option<Sender<Done>>,
    wake: Waker,
}

impl Drop for Ending {
    fn drop(&mut self) {
        drop(self.done.take());
        (self.wake)();
    }
}

fn run(importer: Importer, tools: Tools, jobs: Receiver<Job>, done: Sender<Done>, wake: Waker) {
    let ending = Ending {
        done: Some(done),
        wake: wake.clone(),
    };
    let Some(done) = &ending.done else { return };
    let mut queue = VecDeque::new();
    loop {
        // Ends when the library's state goes and its sender with it.
        if queue.is_empty() {
            match jobs.recv() {
                Ok(job) => queue.push_back(job),
                Err(_) => return,
            }
        }
        // Everything asked for so far, so a decode can see a later one for the same cover.
        queue.extend(jobs.try_iter());
        let Some(job) = queue.pop_front() else { continue };
        let answered = match job {
            Job::Decode { name, path, size } => decode(name, path, size, &queue, &tools, done, &wake),
            Job::Import(sources) => {
                let mut files = sources.into_iter().peekable();
                let mut answered = true;
                while answered && let Some(source) = files.next() {
                    answered = stage(&importer, source, &tools, done, &wake);
                    // A batch doesn't starve the covers (#126's review): the decodes asked for
                    // while a file was staged run before the next file. After the file, not
                    // before it, so a worker dying on a file still owes them (the library asks
                    // again: `a_decode_lost_with_a_dead_worker_is_asked_again`).
                    if answered && files.peek().is_some() {
                        answered = decode_queued(&mut queue, &jobs, &tools, done, &wake);
                    }
                }
                answered
            }
        };
        if !answered {
            return;
        }
    }
}

/// Runs the decodes in `queue` and whatever else has been asked for, leaving other jobs queued
/// in order. False when the app has gone.
fn decode_queued(
    queue: &mut VecDeque<Job>,
    jobs: &Receiver<Job>,
    tools: &Tools,
    done: &Sender<Done>,
    wake: &Waker,
) -> bool {
    queue.extend(jobs.try_iter());
    let (decodes, rest): (VecDeque<Job>, VecDeque<Job>) = std::mem::take(queue)
        .into_iter()
        .partition(|job| matches!(job, Job::Decode { .. }));
    *queue = rest;
    let mut decodes = decodes;
    while let Some(job) = decodes.pop_front() {
        let Job::Decode { name, path, size } = job else {
            continue;
        };
        if !decode(name, path, size, &decodes, tools, done, wake) {
            return false;
        }
    }
    true
}

/// Decodes one cover and answers, or answers it as superseded when a later decode of the same
/// cover waits in `later`. False when the app has gone.
fn decode(
    name: String,
    path: PathBuf,
    size: ImageBox,
    later: &VecDeque<Job>,
    tools: &Tools,
    done: &Sender<Done>,
    wake: &Waker,
) -> bool {
    let superseded = later
        .iter()
        .any(|job| matches!(job, Job::Decode { name: other, .. } if *other == name));
    let raster = (!superseded).then(|| {
        if let Some(gate) = &tools.holds.covers {
            gate.wait_open();
        }
        // The one place a cover is decoded, so the one place it's noted.
        tools.notes.begin(&name, (tools.clock)());
        let decoded = catch_unwind(AssertUnwindSafe(|| match &tools.holds.decoder {
            Some(CoverDecoder(decode)) => decode(&path, size),
            None => decode_cover(&path, size),
        }))
        .unwrap_or_else(|panic| Err(format!("decoding panicked: {}", panic_message(&panic))));
        tools.notes.end();
        decoded
    });
    if done.send(Done::Decoded(Decoded { name, size, raster })).is_err() {
        return false;
    }
    wake();
    true
}

/// Stages one picked file and answers. False when the app has gone.
fn stage(importer: &Importer, source: PathBuf, tools: &Tools, done: &Sender<Done>, wake: &Waker) -> bool {
    if let Some(gate) = &tools.holds.imports {
        gate.wait_open();
    }
    #[cfg(feature = "testing")]
    crate::testing::fault::kill_worker_on(&source);
    let staged = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "testing")]
        crate::testing::fault::panic_on(&source);
        importer.stage(&source).map_err(|e| e.to_string())
    }))
    .unwrap_or_else(|panic| Err(format!("staging panicked: {}", panic_message(&panic))));
    if done.send(Done::Staged { source, staged }).is_err() {
        return false;
    }
    wake();
    true
}

/// The cover file at `path` decoded to fill `size`. An SVG is told by its extension too, as the
/// importer wrote it from the book's media type (`<uuid>.cover.svg`).
pub(crate) fn decode_cover(path: &Path, size: ImageBox) -> Result<Raster, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    let media_type = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        .then_some("image/svg+xml");
    ook_layout::decode_image_filling(&bytes, media_type, size).map_err(|e| e.to_string())
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

/// The imports of one library screen: its worker, what it owes, and the header's status line.
pub(crate) struct Imports {
    worker: Option<Worker>,
    /// What each worker is started with.
    tools: Tools,
    /// The covers earlier runs of the app ended on (#430), less those decoded since.
    strikes: HashMap<String, Strikes>,
    /// Suspect covers asked for, decoded once nothing else is owed.
    suspects: Vec<(String, ImageBox)>,
    /// Files handed to the worker and not yet committed or written off.
    owed: usize,
    /// Cover decodes asked of the worker and not yet answered.
    decodes: usize,
    /// Decodes answered since the last [`Imports::poll`], for the library's covers.
    decoded: Vec<Decoded>,
    /// The run so far: every batch picked since the worker was last idle.
    total: usize,
    added: usize,
    failed: usize,
    /// The status line: the run's progress, then its summary until the next run starts, edit
    /// mode opens or a book opens.
    status: Option<String>,
    /// A worker died owing decodes (see [`Imports::lost_decodes`]).
    lost: bool,
    /// What the worker's wakes go through in tests, so `testing::settle` waits on the wake the
    /// app gets, not on the channel (the line-change rule for `wake()`).
    #[cfg(feature = "testing")]
    probe: crate::testing::WakeProbe,
    /// What the app's poll has taken in that the worker woke it for: one per answer, one per
    /// worker's end. `settle` checks it catches up with the wakes.
    #[cfg(feature = "testing")]
    taken: u64,
}

impl Imports {
    pub(crate) fn new(tools: Tools) -> Imports {
        Imports {
            worker: None,
            strikes: tools.notes.strikes(),
            tools,
            suspects: Vec::new(),
            owed: 0,
            decodes: 0,
            decoded: Vec::new(),
            total: 0,
            added: 0,
            failed: 0,
            status: None,
            lost: false,
            #[cfg(feature = "testing")]
            probe: Default::default(),
            #[cfg(feature = "testing")]
            taken: 0,
        }
    }

    /// The notes on the cover being decoded.
    pub(crate) fn notes(&self) -> &CoverNotes {
        &self.tools.notes
    }

    /// Hands `sources` to the worker, starting one if there's none (the first batch, or the last
    /// worker died). A batch while one runs joins its run.
    pub(crate) fn start(&mut self, sources: Vec<PathBuf>, library: &Library, now: i64, wake: &Waker) {
        if sources.is_empty() {
            return;
        }
        if self.owed == 0 {
            (self.total, self.added, self.failed) = (0, 0, 0);
        }
        self.owed += sources.len();
        self.total += sources.len();
        self.send(Job::Import(sources), library, now, wake);
        self.status = Some(self.line());
    }

    /// Asks the worker to decode the cover file `name` to fill `size` (#110). Its answer comes
    /// back through [`Imports::take_decoded`] after a poll. A cover that ended an earlier run of the
    /// app waits for [`Imports::decode_suspect`], and one that did twice isn't decoded (#430).
    pub(crate) fn decode(&mut self, name: String, size: ImageBox, library: &Library, now: i64, wake: &Waker) {
        match self.strikes.get(&name) {
            None => self.hand_over(name, size, library, now, wake),
            Some(Strikes::Suspect) => {
                self.suspects.retain(|(other, _)| *other != name);
                self.suspects.push((name, size));
                // For the poll that decodes it.
                wake();
            }
            Some(Strikes::Out) => {
                self.refuse(name, size, "Ook closed twice while decoding it".into());
                wake();
            }
        }
    }

    /// Hands the next suspect cover to the worker, once it owes nothing: whatever it does to the
    /// app, everything asked for before it is in. One at a time, so what's asked for meanwhile goes
    /// before the next.
    pub(crate) fn decode_suspect(&mut self, library: &Library, now: i64, wake: &Waker) {
        if self.owed == 0
            && self.decodes == 0
            && let Some((name, size)) = self.suspects.pop()
        {
            self.hand_over(name, size, library, now, wake);
        }
    }

    fn hand_over(&mut self, name: String, size: ImageBox, library: &Library, now: i64, wake: &Waker) {
        match library.file_path(&name) {
            Ok(path) => {
                self.decodes += 1;
                self.send(Job::Decode { name, path, size }, library, now, wake);
            }
            // Not a bare file name: refused without asking the worker.
            Err(e) => self.refuse(name, size, e.to_string()),
        }
    }

    /// Answers a decode without the worker: the cover can't be had.
    fn refuse(&mut self, name: String, size: ImageBox, why: String) {
        self.decoded.push(Decoded {
            name,
            size,
            raster: Some(Err(why)),
        });
    }

    /// Hands `job` (already counted as owed) to the worker, starting one if there's none (the
    /// first job, or the last worker died).
    fn send(&mut self, mut job: Job, library: &Library, now: i64, wake: &Waker) {
        for _ in 0..2 {
            if self.worker.is_none() {
                self.worker = Some(self.spawn(library, wake));
            }
            let Some(worker) = &self.worker else { break };
            match worker.jobs.send(job) {
                Ok(()) => break,
                // It died and no poll has noticed yet: take in what it sent, write off the rest
                // of what it owed, and hand the job to a new one.
                Err(std::sync::mpsc::SendError(back)) => {
                    let (files, decodes) = match &back {
                        Job::Import(sources) => (sources.len(), 0),
                        Job::Decode { .. } => (0, 1),
                    };
                    self.owed -= files;
                    self.decodes -= decodes;
                    self.retire(library, now);
                    self.owed += files;
                    self.decodes += decodes;
                    job = back;
                }
            }
        }
    }

    fn spawn(&self, library: &Library, wake: &Waker) -> Worker {
        #[cfg(feature = "testing")]
        let wake = &self.probe.wrap(wake.clone());
        Worker::spawn(library.importer(), self.tools.clone(), wake.clone())
    }

    /// Commits whatever the worker has staged, and keeps the decodes it answered for
    /// [`Imports::take_decoded`]. `Some(true)` when an import run just ended (the list should be
    /// read again), `Some(false)` when something changed, `None` when nothing did.
    pub(crate) fn poll(&mut self, library: &Library, now: i64) -> Option<bool> {
        let mut changed = false;
        let mut ended = false;
        while let Some(worker) = &self.worker {
            match worker.done.try_recv() {
                Ok(done) => {
                    self.took();
                    ended |= self.answer(done, library, now);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                // The worker died (it wakes the app as it goes).
                Err(TryRecvError::Disconnected) => {
                    log::error!(
                        "the library worker died with {} files and {} decodes owed",
                        self.owed,
                        self.decodes
                    );
                    let owed = self.owed;
                    self.retire(library, now);
                    changed |= owed > 0;
                    ended |= owed > 0;
                    break;
                }
            }
        }
        changed.then_some(ended)
    }

    /// Takes in one answer; true when it ended an import run.
    fn answer(&mut self, done: Done, library: &Library, now: i64) -> bool {
        match done {
            Done::Staged { source, staged } => {
                self.commit(source, staged, library, now);
                self.owed == 0
            }
            Done::Decoded(decoded) => {
                self.decodes = self.decodes.saturating_sub(1);
                self.strikes.remove(&decoded.name);
                self.decoded.push(decoded);
                false
            }
        }
    }

    /// The cover decodes answered since this was last called.
    pub(crate) fn take_decoded(&mut self) -> Vec<Decoded> {
        std::mem::take(&mut self.decoded)
    }

    /// Whether a worker that died took decodes with it unanswered: the library asks again.
    pub(crate) fn lost_decodes(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }

    /// Drops a dead worker: commits what it sent before it died and counts the rest as failed.
    fn retire(&mut self, library: &Library, now: i64) {
        if let Some(worker) = self.worker.take() {
            while let Ok(done) = worker.done.try_recv() {
                self.took();
                self.answer(done, library, now);
            }
            // The worker's last wake was for its end.
            self.took();
        }
        if self.decodes > 0 {
            self.lost = true;
            self.decodes = 0;
        }
        // Only a run under way has a line to end.
        if self.owed > 0 {
            self.failed += self.owed;
            self.owed = 0;
            self.status = Some(self.line());
        }
    }

    /// Counts one wake's worth taken in (an answer, or the worker's end), for `testing::settle`.
    fn took(&mut self) {
        #[cfg(feature = "testing")]
        {
            self.taken += 1;
        }
    }

    /// Whether the worker owes anything, a decode was answered without it, or a suspect cover waits:
    /// only then can a poll have something to take in or hand over, and need the clock.
    pub(crate) fn owes(&self) -> bool {
        self.owed > 0 || self.decodes > 0 || !self.decoded.is_empty() || !self.suspects.is_empty()
    }

    /// Whether a suspect cover waits only for the app's next poll (`testing::settle` runs it).
    #[cfg(feature = "testing")]
    pub(crate) fn suspect_due(&self) -> bool {
        self.owed == 0 && self.decodes == 0 && !self.suspects.is_empty()
    }

    fn commit(&mut self, source: PathBuf, staged: Result<Staged, String>, library: &Library, now: i64) {
        self.owed = self.owed.saturating_sub(1);
        match staged.and_then(|staged| library.commit(staged, now).map_err(|e| e.to_string())) {
            Ok(_) => self.added += 1,
            Err(error) => {
                log::warn!("import of {} failed: {error}", source.display());
                self.failed += 1;
            }
        }
        self.status = Some(self.line());
    }

    /// The status line for the run as it stands.
    fn line(&self) -> String {
        if self.owed > 0 {
            let done = self.added + self.failed;
            return format!("Importing {} of {}…", done + 1, self.total);
        }
        let books = if self.added == 1 { "book" } else { "books" };
        match self.failed {
            0 => format!("Imported {} {books}", self.added),
            failed => format!("Imported {} {books}, {failed} failed", self.added),
        }
    }

    /// The status line, if one shows.
    pub(crate) fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Clears the status line (a book opened). A run still going shows again as it moves.
    pub(crate) fn clear_status(&mut self) {
        self.status = None;
    }

    /// Shows `message` in the status line (the picker couldn't open).
    pub(crate) fn say(&mut self, message: String) {
        self.status = Some(message);
    }

    /// How many answers the worker owes and is free to give: files and decodes, unless a test
    /// holds the worker on one of them (then everything queued behind waits too). What
    /// `testing::settle` waits for (#52).
    #[cfg(feature = "testing")]
    pub(crate) fn owed(&self) -> usize {
        if self.tools.holds.holding(self.owed, self.decodes) {
            0
        } else {
            self.owed + self.decodes
        }
    }

    /// What the imports were waiting on, for a test that timed out.
    #[cfg(feature = "testing")]
    pub(crate) fn debug_owed(&self) -> String {
        format!(
            "{} of {} files owed ({} added, {} failed), {} decodes owed, held {}, worker {}",
            self.owed,
            self.total,
            self.added,
            self.failed,
            self.decodes,
            self.tools.holds.holding(self.owed, self.decodes),
            if self.worker.is_some() { "running" } else { "none" }
        )
    }

    /// Waits up to `timeout` for a wake the app's poll hasn't taken in yet (an answer sent, or
    /// the worker ending), and returns how many wakes there have been. What it woke for is left
    /// for the app's `poll` on the next frame. `None` if no such wake came.
    #[cfg(feature = "testing")]
    pub(crate) fn wait(&self, timeout: std::time::Duration) -> Option<u64> {
        self.probe.wait_past(self.taken, timeout)
    }

    /// See [`Imports::wait`].
    #[cfg(feature = "testing")]
    pub(crate) fn taken(&self) -> u64 {
        self.taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worker's tools over `library`, as the app makes them.
    fn tools(library: &crate::testing::TestLibrary, holds: Holds) -> Tools {
        Tools {
            notes: Arc::new(library.library().cover_notes("build")),
            clock: Arc::new(|| 0),
            holds,
        }
    }

    /// A window resized by dragging asks for a cover at many sizes; the worker decodes only the
    /// latest one queued and answers the others as superseded, so a drag doesn't queue seconds of
    /// stale decodes. Every decode is still answered (what `testing::settle` counts on).
    #[test]
    fn only_the_latest_decode_queued_for_a_cover_is_done() {
        let library = crate::testing::TestLibrary::new();
        let config = library.config();
        std::fs::create_dir_all(&config.books_dir).unwrap();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="3"><rect width="2" height="3" fill="red"/></svg>"#;
        let path = config.books_dir.join("a.cover.svg");
        std::fs::write(&path, svg).unwrap();
        let (jobs, job_rx) = channel();
        let (done_tx, done) = channel();
        for size in [ImageBox::new(10, 15), ImageBox::new(20, 30)] {
            let (name, path) = ("a.cover.svg".to_owned(), path.clone());
            jobs.send(Job::Decode { name, path, size }).unwrap();
        }
        drop(jobs);
        run(
            library.library().importer(),
            tools(&library, Holds::default()),
            job_rx,
            done_tx,
            Arc::new(|| {}),
        );
        let answers: Vec<(ImageBox, Option<(u32, u32)>)> = done
            .try_iter()
            .map(|done| match done {
                Done::Decoded(d) => (d.size, d.raster.map(|r| r.map(|r| (r.width, r.height)).unwrap())),
                Done::Staged { .. } => panic!("nothing was imported"),
            })
            .collect();
        assert_eq!(
            answers,
            [(ImageBox::new(10, 15), None), (ImageBox::new(20, 30), Some((20, 30)))]
        );
    }

    /// A batch import doesn't starve the covers (#126's review, #102 story 22): with the worker
    /// held before a two-file batch, a cover asked for meanwhile is decoded after the first file,
    /// not after the whole batch.
    #[test]
    fn a_cover_asked_for_mid_batch_is_decoded_before_the_batch_ends() {
        let library = crate::testing::TestLibrary::new();
        let config = library.config();
        std::fs::create_dir_all(&config.books_dir).unwrap();
        let cover = config.books_dir.join("a.cover.svg");
        std::fs::write(
            &cover,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="3"/>"#,
        )
        .unwrap();
        let sources = library_dir_files(&library, ["one.epub", "two.epub"]);
        let gate = Gate::closed();
        let holds = Holds {
            imports: Some(gate.clone()),
            ..Holds::default()
        };
        let (jobs, job_rx) = channel();
        let (done_tx, done) = channel();
        let importer = library.library().importer();
        let tools = tools(&library, holds);
        let worker = std::thread::spawn(move || run(importer, tools, job_rx, done_tx, Arc::new(|| {})));
        jobs.send(Job::Import(sources)).unwrap();
        // The worker is held before the first file; the cover is asked for meanwhile.
        let (name, path, size) = ("a.cover.svg".to_owned(), cover, ImageBox::new(2, 3));
        jobs.send(Job::Decode { name, path, size }).unwrap();
        gate.open();
        drop(jobs);
        worker.join().unwrap();
        let order: Vec<String> = done
            .try_iter()
            .map(|done| match done {
                Done::Staged { source, .. } => source.file_name().unwrap().to_string_lossy().into_owned(),
                Done::Decoded(d) => d.name,
            })
            .collect();
        assert_eq!(order, ["one.epub", "a.cover.svg", "two.epub"]);
    }

    /// A cover that ended the last run goes last of all, whenever it's asked for (#430): it isn't
    /// handed to the worker while an import or another cover is owed, so what it does to the app it
    /// does with everything else in. Asked for again meanwhile, it's decoded once, at the last size.
    #[test]
    fn a_suspect_cover_waits_until_nothing_else_is_owed() {
        let library = crate::testing::TestLibrary::new();
        let shelf = library.library();
        let tools = tools(&library, Holds::default());
        tools.notes.begin("suspect.svg", 0);
        let mut imports = Imports::new(tools);
        let woken = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let heard = woken.clone();
        let wake: Waker = Arc::new(move || heard.store(true, std::sync::atomic::Ordering::SeqCst));
        let size = ImageBox::new(2, 3);
        let answers = |imports: &mut Imports| {
            while imports.owed() > 0 {
                let wakes = imports.wait(std::time::Duration::from_secs(30)).expect("an answer");
                while imports.taken() < wakes {
                    imports.poll(&shelf, 0);
                }
            }
            (imports.take_decoded().into_iter())
                .map(|d| (d.name, d.size))
                .collect::<Vec<_>>()
        };

        imports.decode("suspect.svg".into(), ImageBox::new(20, 30), &shelf, 0, &wake);
        imports.decode("suspect.svg".into(), size, &shelf, 0, &wake);
        assert!(
            woken.load(std::sync::atomic::Ordering::SeqCst),
            "no poll would come for it"
        );
        imports.start(library_dir_files(&library, ["one.epub"]), &shelf, 0, &wake);
        imports.decode_suspect(&shelf, 0, &wake);
        assert_eq!(answers(&mut imports), [], "before the import");
        imports.decode("other.svg".into(), size, &shelf, 0, &wake);
        imports.decode_suspect(&shelf, 0, &wake);
        assert_eq!(
            answers(&mut imports),
            [("other.svg".to_owned(), size)],
            "before the cover"
        );
        imports.decode_suspect(&shelf, 0, &wake);
        assert_eq!(answers(&mut imports), [("suspect.svg".to_owned(), size)]);
        assert!(!imports.owes(), "it was asked for twice");
        // It came to an end, so it's a cover like any other now.
        imports.decode("suspect.svg".into(), size, &shelf, 0, &wake);
        assert_eq!(answers(&mut imports), [("suspect.svg".to_owned(), size)]);
    }

    /// A cover given up on is answered without the worker, and the app is woken to take the answer.
    #[test]
    fn a_cover_given_up_on_is_refused_at_once() {
        let library = crate::testing::TestLibrary::new();
        let shelf = library.library();
        let tools = tools(&library, Holds::default());
        tools.notes.begin("bad.svg", 0);
        tools.notes.begin("bad.svg", 0);
        let mut imports = Imports::new(tools);
        let (woken, wakes) = channel();
        let wake: Waker = Arc::new(move || woken.send(()).expect("the test listens"));
        imports.decode("bad.svg".into(), ImageBox::new(2, 3), &shelf, 0, &wake);
        assert!(imports.worker.is_none() && wakes.try_recv().is_ok());
        assert!(matches!(
            imports.take_decoded()[..],
            [Decoded {
                raster: Some(Err(_)),
                ..
            }]
        ));
    }

    /// Picked files (not EPUBs: what's staged doesn't matter here) in the library's temp folder.
    fn library_dir_files<const N: usize>(library: &crate::testing::TestLibrary, names: [&str; N]) -> Vec<PathBuf> {
        let dir = library.config().app_dir.join("picked");
        std::fs::create_dir_all(&dir).unwrap();
        names
            .iter()
            .map(|name| {
                let path = dir.join(name);
                std::fs::write(&path, b"not an EPUB").unwrap();
                path
            })
            .collect()
    }
}
