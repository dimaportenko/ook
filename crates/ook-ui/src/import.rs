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
//! On iOS the picked files are open in place, inside the security scope RuneView keeps open for
//! each picked URL, and staging copies them then (ADR-0006). RuneView keeps the scopes of the
//! **64 most recently picked files across picks** (Rune's `MAX_ACTIVE_SCOPES`, a FIFO), so a
//! second batch picked while the first is still staging can close the oldest scopes of the
//! first before the worker reaches them: those files fail and are counted (nothing hangs). Rune
//! opens in place without `NSFileCoordinator`, so an iCloud file not yet downloaded is a #112
//! walk check. **No headless test reaches the scope:** the walk imports from Files on the phone.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use ook_core::library::{Importer, Library, Staged};
use rune::Waker;

use crate::gate::Gate;

/// What the library worker is asked to do.
enum Job {
    /// Stage each file, in order.
    Import(Vec<PathBuf>),
}

/// One file staged, or why it couldn't be.
struct Done {
    source: PathBuf,
    staged: Result<Staged, String>,
}

/// The worker's ends of its channels.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    fn spawn(importer: Importer, gate: Option<Gate>, wake: Waker) -> Worker {
        let (jobs, job_rx) = channel();
        let (done_tx, done) = channel();
        std::thread::Builder::new()
            .name("ook-library".into())
            .spawn(move || run(importer, gate, job_rx, done_tx, wake))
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

fn run(importer: Importer, gate: Option<Gate>, jobs: Receiver<Job>, done: Sender<Done>, wake: Waker) {
    let ending = Ending {
        done: Some(done),
        wake: wake.clone(),
    };
    let Some(done) = &ending.done else { return };
    // Ends when the library's state goes and its sender with it.
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Import(sources) => {
                for source in sources {
                    if let Some(gate) = &gate {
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
                    if done.send(Done { source, staged }).is_err() {
                        return;
                    }
                    wake();
                }
            }
        }
    }
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

/// The imports of one library screen: its worker, what it owes, and the header's status line.
#[derive(Default)]
pub(crate) struct Imports {
    worker: Option<Worker>,
    /// The tests' hold on the worker (`Services::import_gate`, always `None` in the apps).
    gate: Option<Gate>,
    /// Files handed to the worker and not yet committed or written off.
    owed: usize,
    /// The run so far: every batch picked since the worker was last idle.
    total: usize,
    added: usize,
    failed: usize,
    /// The status line: the run's progress, then its summary until the next run starts, edit
    /// mode opens or a book opens.
    status: Option<String>,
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
    pub(crate) fn new(gate: Option<Gate>) -> Imports {
        Imports {
            gate,
            ..Imports::default()
        }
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
        let mut job = Job::Import(sources);
        for _ in 0..2 {
            if self.worker.is_none() {
                self.worker = Some(self.spawn(library, wake));
            }
            let Some(worker) = &self.worker else { break };
            match worker.jobs.send(job) {
                Ok(()) => break,
                // It died and no poll has noticed yet: take in what it sent, write off the rest
                // of what it owed, and hand the batch to a new one.
                Err(std::sync::mpsc::SendError(back)) => {
                    let Job::Import(sources) = &back;
                    let batch = sources.len();
                    self.owed -= batch;
                    self.retire(library, now);
                    self.owed += batch;
                    job = back;
                }
            }
        }
        self.status = Some(self.line());
    }

    fn spawn(&self, library: &Library, wake: &Waker) -> Worker {
        #[cfg(feature = "testing")]
        let wake = &self.probe.wrap(wake.clone());
        Worker::spawn(library.importer(), self.gate.clone(), wake.clone())
    }

    /// Commits whatever the worker has staged. `Some(true)` when the run just ended (the list
    /// should be read again), `Some(false)` when something changed, `None` when nothing did.
    pub(crate) fn poll(&mut self, library: &Library, now: i64) -> Option<bool> {
        let mut changed = false;
        while let Some(worker) = &self.worker {
            match worker.done.try_recv() {
                Ok(done) => {
                    self.took();
                    self.commit(done, library, now);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                // The worker died (it wakes the app as it goes).
                Err(TryRecvError::Disconnected) => {
                    log::error!("the library worker died with {} files owed", self.owed);
                    let owed = self.owed;
                    self.retire(library, now);
                    changed |= owed > 0;
                    break;
                }
            }
        }
        changed.then_some(self.owed == 0)
    }

    /// Drops a dead worker: commits what it sent before it died and counts the rest as failed.
    fn retire(&mut self, library: &Library, now: i64) {
        if let Some(worker) = self.worker.take() {
            while let Ok(done) = worker.done.try_recv() {
                self.took();
                self.commit(done, library, now);
            }
            // The worker's last wake was for its end.
            self.took();
        }
        self.failed += self.owed;
        self.owed = 0;
        self.status = Some(self.line());
    }

    /// Counts one wake's worth taken in (an answer, or the worker's end), for `testing::settle`.
    fn took(&mut self) {
        #[cfg(feature = "testing")]
        {
            self.taken += 1;
        }
    }

    /// Whether the worker owes anything: only then can a poll have something to commit, and
    /// need the clock.
    pub(crate) fn owes(&self) -> bool {
        self.owed > 0
    }

    fn commit(&mut self, done: Done, library: &Library, now: i64) {
        self.owed = self.owed.saturating_sub(1);
        match done
            .staged
            .and_then(|staged| library.commit(staged, now).map_err(|e| e.to_string()))
        {
            Ok(_) => self.added += 1,
            Err(error) => {
                log::warn!("import of {} failed: {error}", done.source.display());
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

    /// How many files the worker owes and is free to stage (the tests' gate, if any, is open):
    /// what `testing::settle` waits for (#52).
    #[cfg(feature = "testing")]
    pub(crate) fn owed(&self) -> usize {
        if self.gate.as_ref().is_none_or(Gate::is_open) {
            self.owed
        } else {
            0
        }
    }

    /// What the imports were waiting on, for a test that timed out.
    #[cfg(feature = "testing")]
    pub(crate) fn debug_owed(&self) -> String {
        format!(
            "{} of {} files owed ({} added, {} failed), gate {:?}, worker {}",
            self.owed,
            self.total,
            self.added,
            self.failed,
            self.gate,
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
