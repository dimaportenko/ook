//! Fake services for driving [`app`](crate::app) in tests (#21 Q4): a publication backed by a
//! committed fixture, and a gate that holds the layout worker back from neighbour chapters.
//!
//! Only with the `testing` feature, which `ook-ui`'s and `ook-ios`'s tests turn on: the apps
//! carry neither this module nor `ook-testkit`.

use crate::audio_session::STUCK;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::Duration;

use ook_core::ai::Provider;
use ook_core::secrets::{Memory, SecretError, SecretStore};
use rune::Runtime;

pub use crate::gate::Gate;
use crate::{Book, Services, State};

/// The committed Sherlock Holmes EPUB (`fixtures/pg1661.epub`). The path points into the source
/// tree, so this is for tests run from a checkout. It is the checkout the tests run in, found at
/// run time: cargo can reuse a build from another checkout's `target/` (#96).
///
/// Its build stamp is pinned to [`STAMP`], so the chrome's goldens don't change with every commit.
pub fn services() -> Services {
    Services {
        build_stamp: Some(STAMP),
        ..Services::new(ook_testkit::fixture("pg1661.epub"))
    }
}

/// The committed fixture `name` (in `fixtures/`), as [`services`] opens Sherlock Holmes.
pub fn fixture_services(name: &str) -> Services {
    Services {
        build_stamp: Some(STAMP),
        ..Services::new(ook_testkit::fixture(name))
    }
}

/// The build stamp tests see in the chrome (#89), in place of the real commit.
pub const STAMP: &str = "abc1234";

/// A library in a tempfile data folder, on a settable clock with counter names (`book-1`,
/// `book-2`, …), seeded through `ook-core` as the library worker fills it after Add (#107).
/// Dropping it removes the folder.
pub struct TestLibrary {
    dir: tempfile::TempDir,
    now: Arc<AtomicI64>,
    names: ook_core::library::Names,
}

impl Default for TestLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl TestLibrary {
    /// An empty library (the database is made when the app or [`TestLibrary::seed`] opens it),
    /// with the clock at 1 000 000 s.
    pub fn new() -> TestLibrary {
        let next = Arc::new(AtomicUsize::new(0));
        TestLibrary {
            dir: tempfile::tempdir().expect("a temp dir"),
            now: Arc::new(AtomicI64::new(1_000_000)),
            names: Arc::new(move || format!("book-{}", next.fetch_add(1, Ordering::Relaxed) + 1)),
        }
    }

    /// An empty library whose every managed copy is named `<name>.epub`, so a fault named by
    /// file (see [`fault`]) reaches a book opened from the library. One copy at a time.
    pub fn naming_every_copy(name: &'static str) -> TestLibrary {
        TestLibrary {
            names: Arc::new(move || name.trim_end_matches(".epub").to_owned()),
            ..TestLibrary::new()
        }
    }

    /// The data folder.
    pub fn config(&self) -> ook_core::Config {
        ook_core::Config::from_app_dir(self.dir.path().join("data"))
    }

    /// The app over this library: no loose book, the tests' build stamp.
    pub fn services(&self) -> Services {
        let now = self.now.clone();
        Services {
            clock: Arc::new(move || now.load(Ordering::Relaxed)),
            names: self.names.clone(),
            build_stamp: Some(STAMP),
            ..Services::library(Some(self.config()))
        }
    }

    /// Sets the clock the app and [`TestLibrary::seed`] read.
    pub fn set_now(&self, secs: i64) {
        self.now.store(secs, Ordering::Relaxed);
    }

    /// The library, through its own connection (as a second app would open it).
    pub fn library(&self) -> ook_core::Library {
        ook_core::Library::open(&self.config(), self.names.clone()).expect("the library opens")
    }

    /// Imports the EPUB `bytes` as if picked from `sources/<name>.epub`, at the clock's now, and
    /// returns the book's id.
    pub fn seed(&self, name: &str, bytes: &[u8]) -> i64 {
        let sources = self.dir.path().join("sources");
        std::fs::create_dir_all(&sources).expect("the sources folder");
        let source = sources.join(format!("{name}.epub"));
        std::fs::write(&source, bytes).expect("the source is written");
        let now = self.now.load(Ordering::Relaxed);
        self.library().add_from_path(&source, now).expect("the book imports").id
    }

    /// Imports the committed Sherlock Holmes fixture under `name`.
    pub fn seed_fixture(&self, name: &str) -> i64 {
        let bytes = std::fs::read(ook_testkit::fixture("pg1661.epub")).expect("the fixture");
        self.seed(name, &bytes)
    }
}

/// The app over `services` in a headless window of `size` points at `scale`, not yet settled.
/// Its window is focused, as the app's real window is: Rune blinks a caret and runs other
/// focus-only work only in a focused window, and a headless one starts unfocused (#84: a caret
/// blinking at 2 Hz passed every headless test).
pub fn headless(services: Services, size: (f32, f32), scale: f32) -> Runtime<State> {
    let ios = services.ios;
    let mut rt = crate::app(services).headless_runtime(size, rune::Env::new(false, scale));
    // As Rune's iOS host sets it: a finger that lands with the edit menu up closes the menu and is
    // the app's (anomalyco/rune#11974).
    rt.core_mut().host.text_menus = ios;
    rt.window_focus(true);
    rt
}

/// Where the page on screen's top-left sits in the window, in points: the safe area's left inset,
/// and below the chrome (#198). A page's own coordinates (its char rects, its images) are from
/// there. Panics if no page is on screen.
pub fn page_origin(rt: &Runtime<State>) -> [f32; 2] {
    let book = rt.state.book().expect("a book");
    let spot = book.spot().expect("a page on screen");
    let ([x, y, ..], _) = rt
        .presented(&format!("page-{}", spot.page))
        .expect("the page on screen is presented");
    [x, y]
}

/// The committed fixture with the worker's neighbour layouts held back: it lays out only the
/// chapter the book opens at until [`open_gate`]. For "a turn into a chapter that isn't laid out
/// yet", without racing the worker.
pub fn gated_services() -> Services {
    gate_neighbours(services())
}

/// `services` with the worker's neighbour layouts held back, as [`gated_services`].
pub fn gate_neighbours(services: Services) -> Services {
    Services {
        neighbour_gate: Some(Gate::closed()),
        ..services
    }
}

/// The committed fixture with the layout worker held back from opening the book at all, so it
/// stays loading until [`release_opening`], however many frames run (#130).
pub fn hold_opening(services: Services) -> Services {
    Services {
        opening_hold: Some(Gate::closed()),
        ..services
    }
}

/// Lets the worker open the book (see [`hold_opening`]).
pub fn release_opening(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.opening_hold {
        gate.open();
    }
}

/// Lets the worker lay out every chapter it's asked for from now on (see [`gated_services`]).
/// Its layouts are then owed, so [`settle`] waits for them.
pub fn open_gate(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        if let Some(book) = &s.book {
            book.open_gate();
        }
    });
}

/// Holds the worker back from neighbour chapters again (see [`gated_services`]). Call it while
/// the worker is idle (after [`settle`]), so what it holds back never depends on timing.
pub fn close_gate(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        if let Some(gate) = s.book.as_ref().and_then(|b| b.gate()) {
            gate.close();
        }
    });
}

/// Holds the layout worker back from drawing rasters (#203): while held it lays out as asked but
/// draws nothing, and [`settle`] doesn't wait for the rasters it owes. For "before the page's
/// new raster arrives", without racing the worker.
pub fn hold_rasters(services: Services) -> Services {
    Services {
        raster_hold: Some(Gate::closed()),
        ..services
    }
}

/// Lets the layout worker draw again (see [`hold_rasters`]), and wakes it to see that.
pub fn release_rasters(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.raster_hold {
        gate.open();
    }
    rt.update(|s, _| {
        if let Some(book) = &s.book {
            book.nudge();
        }
    });
}

/// Holds the rasters back again (see [`hold_rasters`]). Call it while the worker is idle
/// (after [`settle`]).
pub fn hold_rasters_again(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.raster_hold {
        gate.close();
    }
}

/// `services` with the book counter let go (#360): a book is counted as in the apps, a second
/// after its page is drawn under a key ([`count_book`]). Every other test's book is never counted:
/// the counter is held by default in test builds (`Services::count_hold`). Count small fixtures
/// (`links.epub`, `images.epub`); at most one test counts pg1661.
pub fn counting(services: Services) -> Services {
    Services {
        count_hold: None,
        ..services
    }
}

/// Holds the counter back from starting a count (`Services::count_hold`, closed by default in test
/// builds) until [`release_count`]: for a test that relays a counted book out and runs virtual time
/// past the count's quiet second, so when the counter's thread finishes never matters (#394). Call
/// it while no count is under way, on a runtime built from `Services` that weren't through
/// [`counting`], which drops the gate.
pub fn hold_count(rt: &mut Runtime<State>) {
    rt.state.services.count_hold.as_ref().expect("a count gate").close();
}

/// Lets a count start (see [`hold_count`]), a second from the next frame's poll.
pub fn release_count(rt: &mut Runtime<State>) {
    rt.state.services.count_hold.as_ref().expect("a count gate").open();
}

/// Runs the virtual clock to the count's start (the wake a second after the page on screen was
/// drawn under its key) and then the frame that starts it, without waiting for the count. Panics
/// if no count is due within a few frames.
pub fn start_count(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        if rt.state.book().is_some_and(Book::counting) {
            return;
        }
        match rt.wake_deadline() {
            Some(due) => {
                let dt = (due - rt.clock()).max(0.0);
                let _ = rt.frame(dt);
            }
            None => {
                let _ = rt.frame(0.0);
            }
        }
    }
    let state = rt.state.book().map_or_else(String::new, Book::debug_owed);
    assert!(
        rt.state.book().is_some_and(Book::counting),
        "no count started; the book was {state}"
    );
}

/// Waits for the count under way (up to 30 s; it owes exactly one message, and one wake) and runs
/// the frame that takes it in, as the counter's wake does. Panics if none is under way, or the
/// count or its wake doesn't come.
pub fn land_count(rt: &mut Runtime<State>) {
    let book = rt.state.book.as_mut().expect("a book");
    assert!(book.counting(), "no count is under way: {}", book.debug_owed());
    assert!(
        book.wait_count(Duration::from_secs(30)),
        "the counter sent nothing, or didn't wake the app, for 30 s: {}",
        book.debug_owed()
    );
    rt.frame(0.0);
}

/// Waits for the count under way to finish, as [`land_count`] does, but runs no frame: the count
/// is in, and not yet taken in.
pub fn finish_count(rt: &mut Runtime<State>) {
    let book = rt.state.book.as_mut().expect("a book");
    assert!(book.counting(), "no count is under way: {}", book.debug_owed());
    assert!(
        book.wait_count(Duration::from_secs(30)),
        "the count didn't finish in 30 s"
    );
}

/// Waits (up to 30 s) until the count under way has woken the app, without taking it in: a test's
/// way to make the wake land before [`land_count`] waits for it.
pub fn await_count_wake(rt: &Runtime<State>) {
    let book = rt.state.book().expect("a book");
    assert!(
        book.wait_count_wake(Duration::from_secs(30)),
        "the counter didn't wake the app for 30 s: {}",
        book.debug_owed()
    );
}

/// [`start_count`] then [`land_count`]: the book counted under its key, and the frame that shows it.
pub fn count_book(rt: &mut Runtime<State>) {
    start_count(rt);
    land_count(rt);
}

/// `services` with the counter held between its chapters (#360): a count started waits before its
/// second chapter until [`release_count_between_chapters`], so a test can change the key while it's
/// under way, without racing it.
pub fn hold_count_between_chapters(services: Services) -> Services {
    Services {
        count_between: Some(Gate::closed()),
        ..services
    }
}

/// Lets the counter go on between its chapters (see [`hold_count_between_chapters`]).
pub fn release_count_between_chapters(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.count_between {
        gate.open();
    }
}

/// Holds the counter between its chapters again (see [`hold_count_between_chapters`]), after
/// [`release_count_between_chapters`]: call it while no count is under way.
pub fn close_count_between_chapters(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.count_between {
        gate.close();
    }
}

/// The counter's wakes so far (each one a count it sent).
pub fn count_wakes(rt: &Runtime<State>) -> u64 {
    rt.state.book().map_or(0, Book::count_wakes)
}

/// Whether the open book's counter is under way.
pub fn counting_now(rt: &Runtime<State>) -> bool {
    rt.state.book().is_some_and(Book::counting)
}

/// Joins the threads of the counters a new key dropped (each ends once it's let go between its
/// chapters), and returns how many there were.
pub fn join_dropped_counters(rt: &mut Runtime<State>) -> usize {
    rt.state.book.as_mut().map_or(0, Book::join_dropped_counters)
}

/// Lays the open book out at the size a resize is pausing at, now, past its deadline, as the
/// poll at the deadline would: the relayout's jobs go to the worker, and nothing is taken in yet.
/// For "the book is laid out under a new key, the page on screen still under the old one",
/// without racing the worker.
pub fn settle_resize_now(rt: &mut Runtime<State>) {
    rt.state.book.as_mut().expect("a book").settle_resize(f64::INFINITY);
}

/// Lands `counts` as the open book's count under its latest layout, as a finished count does
/// (#361): kept, and in debug builds checked against the chapters already laid out. For the debug
/// cross-check's tests, which feed it a wrong one.
///
/// Each ToC entry's page in its chapter is where the chapters held under that layout put it (0
/// elsewhere): see [`feed_toc_count`] to feed a wrong one.
pub fn feed_count(rt: &mut Runtime<State>, counts: Vec<u32>) {
    // As a landing does, the view runs again.
    rt.update(|s, _| s.book.as_mut().expect("a book").feed_count(counts, None));
}

/// [`feed_count`] with each ToC entry's page in its chapter given too (#375): for the cross-check's
/// test of a wrong one.
pub fn feed_toc_count(rt: &mut Runtime<State>, counts: Vec<u32>, toc: Vec<u32>) {
    rt.update(|s, _| s.book.as_mut().expect("a book").feed_count(counts, Some(toc)));
}

/// The open book's page count under its latest layout, once it's in (#360).
pub fn page_counts(rt: &Runtime<State>) -> Option<Vec<u32>> {
    rt.state.book().and_then(Book::page_counts).map(<[u32]>::to_vec)
}

/// Each ToC entry's page in its chapter under the open book's latest layout, as its count has it
/// (#375).
pub fn toc_counts(rt: &Runtime<State>) -> Option<Vec<u32>> {
    rt.state.book().and_then(Book::toc_counts).map(<[u32]>::to_vec)
}

/// Picks `theme` as the panel's Theme picker does (#203), without the panel: for tests of what a
/// theme looks like, not how it's picked.
pub fn choose_theme(rt: &mut Runtime<State>, theme: ook_core::Theme) {
    rt.update(|s, tx| crate::choose_theme(s, theme, tx));
    settle(rt);
}

/// Steps to `typography` as the panel's steppers do (#204), without the panel, and settles: for
/// tests of what a typography change does, not how it's made.
pub fn choose_typography(rt: &mut Runtime<State>, typography: ook_core::Typography) {
    step_typography(rt, typography);
    settle(rt);
}

/// [`choose_typography`] without settling: the worker gets the new key and the frames are the
/// test's to run.
pub fn step_typography(rt: &mut Runtime<State>, typography: ook_core::Typography) {
    rt.update(|s, tx| crate::choose_typography(s, typography, tx));
}

/// Whether the book's worker owes it anything now (a chapter of the window, a mounted page's
/// raster): [`take_one_update`] waits for one only then.
pub fn owed(rt: &Runtime<State>) -> bool {
    rt.state.book().is_some_and(Book::owed)
}

/// Waits for the layout worker's next update (a chapter or a raster) and takes it into the book,
/// without running a frame: the frame's poll would take in whatever else has come meanwhile. For
/// what one update does on its own (#203's stale raster). Panics if the book owes nothing, or the
/// worker sends nothing for 30 s.
pub fn take_one_update(rt: &mut Runtime<State>) {
    let book = rt.state.book.as_mut().expect("a book");
    assert!(book.owed(), "the book owes nothing: {}", book.debug_owed());
    assert!(
        book.wait(Duration::from_secs(30)),
        "the layout worker sent nothing for 30 s; the book was waiting on {}",
        book.debug_owed()
    );
}

/// Waits for the layout worker's next update and leaves it for the next frame's poll to take in,
/// as the worker's wake does: unlike [`take_one_update`], that frame runs the view for it. For what
/// each update draws, frame by frame (#360: a total never drawn over another layout's page).
/// Panics if the book owes nothing, or the worker sends nothing for 30 s.
pub fn await_update(rt: &mut Runtime<State>) {
    let book = rt.state.book.as_mut().expect("a book");
    assert!(book.owed(), "the book owes nothing: {}", book.debug_owed());
    assert!(
        book.wait_for_poll(Duration::from_secs(30)),
        "the layout worker sent nothing for 30 s; the book was waiting on {}",
        book.debug_owed()
    );
}

/// Holds the library worker back from staging what's picked (#107): a batch handed to it waits,
/// with its progress in the status line, until [`release_imports`]. For "while an import runs",
/// without racing the worker. [`settle`] doesn't wait for a held worker: it owes nothing.
pub fn hold_imports(services: Services) -> Services {
    Services {
        import_gate: Some(Gate::closed()),
        ..services
    }
}

/// Lets the library worker stage again (see [`hold_imports`]). What it holds is then owed, so
/// [`settle`] waits for it.
pub fn release_imports(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.import_gate {
        gate.open();
    }
}

/// Holds the library worker back from decoding covers (#110): a cover asked for waits, showing
/// the placeholder, until [`release_covers`]. For "while covers decode", without racing the
/// worker. [`settle`] doesn't wait for a held worker.
///
/// Don't hold covers while an import is under way, or imports while a cover decodes: `settle`
/// treats a closed hold with work behind it as the worker parked, and the other kind of work
/// ahead of it would still be running (#126's review).
pub fn hold_covers(services: Services) -> Services {
    Services {
        cover_gate: Some(Gate::closed()),
        ..services
    }
}

/// Lets the library worker decode covers (see [`hold_covers`]). What it holds is then owed, so
/// [`settle`] waits for it.
pub fn release_covers(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.cover_gate {
        gate.open();
    }
}

/// The library's decoded covers held to `bytes` in place of the apps' 64 MiB (#110), so a test
/// of the memory bound needs a few covers, not a hundred.
pub fn cover_budget(services: Services, bytes: usize) -> Services {
    Services {
        cover_budget: Some(bytes),
        ..services
    }
}

/// Asks the book to jump to chapter `spine_index`'s start, as a ToC entry does.
pub fn jump_to(rt: &mut Runtime<State>, spine_index: usize) {
    rt.update(|s, _| {
        if let Some(book) = s.book.as_mut() {
            book.jump(spine_index, None);
        }
    });
}

/// Each chapter layout the book's worker has sent, in order: its spine index and how many
/// content documents the engine parsed for it (#174). Empty with no book open.
pub fn parses_per_layout(rt: &Runtime<State>) -> Vec<(usize, u64)> {
    rt.state.book().map(|b| b.parses().to_vec()).unwrap_or_default()
}

/// The library's decoded covers' bytes, and those of the covers on screen.
pub fn cover_footprint(rt: &Runtime<State>) -> (usize, usize) {
    rt.state.shelf.cover_footprint()
}

/// Holds the library worker back from decoding covers again (see [`hold_covers`]). Call it while
/// the worker is idle (after [`settle`]).
pub fn hold_covers_again(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.cover_gate {
        gate.close();
    }
}

/// A decoder that a bad cover closes or hangs (#430): a cover file holding [`BadCover::MARK`] never
/// comes back from it, and every other cover is decoded as in the apps. It keeps the order the
/// covers were tried in.
///
/// The worker it hangs stays parked until the test process ends, as a hung decode does until the
/// app is closed: dropping the runtime is the reader's force-quit.
#[derive(Clone, Default)]
pub struct BadCover(Arc<(std::sync::Mutex<Tried>, std::sync::Condvar)>);

#[derive(Default)]
struct Tried {
    names: Vec<String>,
    stuck: bool,
}

impl BadCover {
    /// What marks a cover file as bad.
    pub const MARK: &str = "bad-cover";

    /// `services` with this decoder; `then` runs when it reaches the bad cover, before it hangs (a
    /// child process kills itself there).
    pub fn decodes_for(&self, services: Services, then: fn()) -> Services {
        let tried = self.0.clone();
        let decoder = move |path: &std::path::Path, size| {
            let bad = std::fs::read(path)
                .is_ok_and(|bytes| bytes.windows(Self::MARK.len()).any(|w| w == Self::MARK.as_bytes()));
            let (state, changed) = &*tried;
            let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            state.names.push(name);
            if !bad {
                drop(state);
                return crate::import::decode_cover(path, size);
            }
            then();
            state.stuck = true;
            changed.notify_all();
            drop(state);
            loop {
                std::thread::park();
            }
        };
        Services {
            cover_decoder: Some(crate::CoverDecoder(Arc::new(decoder))),
            ..services
        }
    }

    /// The cover files decoded or tried so far, in order.
    pub fn tried(&self) -> Vec<String> {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner()).names.clone()
    }

    /// Runs frames until the bad cover has hung the library worker and the app has taken in
    /// everything the worker answered before it ([`settle`] would wait for the hung decode).
    pub fn settle_until_stuck(&self, rt: &mut Runtime<State>) {
        let (state, changed) = &*self.0;
        for _ in 0..3_000 {
            rt.frame(0.0);
            let state = state.lock().unwrap_or_else(|e| e.into_inner());
            let wait = changed.wait_timeout_while(state, Duration::from_millis(10), |s| !s.stuck);
            if wait.unwrap_or_else(|e| e.into_inner()).0.stuck {
                rt.frame(0.0);
                rt.frame(0.0);
                return;
            }
        }
        panic!("no bad cover was tried in 30 s; tried {:?}", self.tried());
    }
}

/// Files the workers treat as faults in test builds, to show one bad file costs only itself
/// (#107's review, S1) and a dead layout worker shows as a failed book (#129). Picked under
/// these names, they never reach `ook-core`.
pub mod fault {
    use std::path::Path;

    /// Staging this file panics, as a parser might on a hostile EPUB.
    pub const PANICS_THE_IMPORTER: &str = "panics-the-importer.epub";
    /// Reaching this file kills the library worker outright (a panic outside the per-file
    /// catch), to show a dead worker ends its run and the next Add starts another.
    pub const KILLS_THE_WORKER: &str = "kills-the-library-worker.epub";

    /// Laying out the book's first chapter panics, as layout code might on a hostile stylesheet
    /// (#129). Open the committed fixture under this name (`Services::new`).
    pub const LAYOUT_PANICS_AT_OPEN: &str = "panics-laying-out-the-first-chapter.epub";
    /// Laying out any other chapter panics, after the first is on screen (#129).
    pub const LAYOUT_PANICS_ON_A_NEIGHBOUR: &str = "panics-laying-out-a-neighbour.epub";

    /// The layout worker ends, without a panic and without a word, as it is about to lay out the
    /// first chapter: the book is still loading (#129).
    pub const LAYOUT_EXITS_AT_OPEN: &str = "exits-before-laying-out-the-first-chapter.epub";
    /// The layout worker ends the same way when it is told of a memory warning
    /// (`on_memory_warning`), once the book is ready with nothing owed.
    pub const LAYOUT_EXITS_ON_A_MEMORY_WARNING: &str = "exits-on-a-memory-warning.epub";

    fn named(source: &Path, name: &str) -> bool {
        source.file_name().is_some_and(|n| n == name)
    }

    pub(crate) fn lay_out_panics(source: &crate::Source, spine_index: usize, opened_at: usize) {
        let crate::Source::Path(path) = source else { return };
        if (spine_index == opened_at && named(path, LAYOUT_PANICS_AT_OPEN))
            || (spine_index != opened_at && named(path, LAYOUT_PANICS_ON_A_NEIGHBOUR))
        {
            panic!("a test fault: laying out chapter {spine_index}");
        }
    }

    /// Counting the book panics (#360), whichever chapter: the page count fails, the book stays
    /// readable. Open the committed fixture under this name.
    pub const COUNT_PANICS: &str = "panics-counting-the-book.epub";

    pub(crate) fn count_panics(source: &crate::Source) {
        if matches!(source, crate::Source::Path(p) if named(p, COUNT_PANICS)) {
            panic!("a test fault: counting the book");
        }
    }

    pub(crate) fn exits_at_open(source: &crate::Source, spine_index: usize, opened_at: usize) -> bool {
        matches!(source, crate::Source::Path(p) if spine_index == opened_at && named(p, LAYOUT_EXITS_AT_OPEN))
    }

    pub(crate) fn exits_on_a_memory_warning(source: &crate::Source) -> bool {
        matches!(source, crate::Source::Path(p) if named(p, LAYOUT_EXITS_ON_A_MEMORY_WARNING))
    }

    pub(crate) fn panic_on(source: &Path) {
        if named(source, PANICS_THE_IMPORTER) {
            panic!("a test fault: {PANICS_THE_IMPORTER}");
        }
    }

    pub(crate) fn kill_worker_on(source: &Path) {
        if named(source, KILLS_THE_WORKER) {
            panic!("a test fault: {KILLS_THE_WORKER}");
        }
    }
}

/// What the library worker's wakes pass through in test builds: a count the worker bumps before
/// Rune's waker runs, so [`settle`] waits on the wakes the app gets (#107's review, S2). Without
/// the worker's `wake()`, `settle` times out.
#[derive(Clone, Default)]
pub(crate) struct WakeProbe(Arc<(std::sync::Mutex<u64>, std::sync::Condvar)>);

impl WakeProbe {
    /// `wake`, counted first.
    pub(crate) fn wrap(&self, wake: rune::Waker) -> rune::Waker {
        let probe = self.clone();
        Arc::new(move || {
            probe.add();
            wake();
        })
    }

    /// `wake`, counted once it's done: a wake counted here is in [`app_wakes`] too.
    pub(crate) fn wrap_after(&self, wake: rune::Waker) -> rune::Waker {
        let probe = self.clone();
        Arc::new(move || {
            wake();
            probe.add();
        })
    }

    fn add(&self) {
        let (wakes, changed) = &*self.0;
        *wakes.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        changed.notify_all();
    }

    /// The wakes so far.
    pub(crate) fn count(&self) -> u64 {
        *self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits up to `timeout` for more than `seen` wakes, and returns how many there have been.
    pub(crate) fn wait_past(&self, seen: u64, timeout: Duration) -> Option<u64> {
        let (wakes, changed) = &*self.0;
        let guard = wakes.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = changed
            .wait_timeout_while(guard, timeout, |wakes| *wakes <= seen)
            .unwrap_or_else(|e| e.into_inner());
        (*guard > seen).then_some(*guard)
    }
}

/// Runs frames until the layout worker has finished the chapters of the focus window and the
/// mounted pages' rasters (or failed), and the library worker has answered every file it was
/// handed and every cover it was asked to decode, unless a test holds it, waiting on the workers
/// rather than the clock, so what a test sees never depends on timing.
///
/// The library worker is waited on through its wake, and the app's own `poll` commits what it
/// sent on the next frame: a wake whose frame commits nothing panics, so neither the worker's
/// `wake()` nor the app's poll wiring can go missing unnoticed.
///
/// It returns only once the layout worker has woken the app for every update taken in, so none of
/// those wakes lands in what the test does next (#431). The wake a worker makes as it exits isn't
/// waited for: a book that failed to open, was closed or was replaced can still wake the app once.
///
/// While the book is busy but the worker owes nothing, the next move is the app's (#52): the
/// view's layout report, which asks for the first layout, lands a frame after the view is laid
/// out. Then it runs another frame instead of waiting.
///
/// Then it waits out an edge tap's held turn (#217) and a page strip's slide (#135) at 120 Hz on
/// the virtual clock, so the page on screen is where it rests. That advances the virtual clock by
/// up to Rune's double-press window and a second (a slide is about 0.5 s): tests of timers
/// (#138's 160 ms wheel pause, the double-press window) use [`settle_workers`], which never moves
/// it.
///
/// Panics if a worker sends nothing for 30 s, the app asks the layout worker for nothing for
/// `APP_FRAMES` frames, or a slide is still going after a virtual second.
pub fn settle(rt: &mut Runtime<State>) {
    settle_workers(rt);
    // An edge tap's turn waiting for the double-press window (#217): its wake, at 120 Hz, so the
    // slide it starts takes its first frame at 1/120 s, as `Strip`'s model expects.
    let mut frames = 0;
    while rt.state.gesture.holding() {
        frames += 1;
        assert!(frames <= 600, "a tap's turn waited five virtual seconds");
        rt.frame(1.0 / 120.0);
    }
    let mut frames = 0;
    while rt.state.strip.sliding() {
        frames += 1;
        assert!(frames <= 120, "the strip slid for a virtual second");
        rt.frame(1.0 / 120.0);
    }
    if frames > 0 {
        // A landing the slide's frames brought in.
        settle_workers(rt);
    }
}

/// Whether a secret store call is owed to the app: running and not held (see [`hold_secrets`]),
/// or landed and not yet taken by `poll`.
fn keys_owed(rt: &Runtime<State>) -> bool {
    let held = rt.state.services.secrets_hold.as_ref().is_some_and(|g| !g.is_open());
    rt.state.keys.owed(held)
}

/// Where the motion model puts the page on screen now, in points from its rest (#135): what a
/// finger catching the slide starts from (#137). It has to be where Rune draws it.
pub fn strip_offset(rt: &mut Runtime<State>) -> f32 {
    let mut now = 0.0;
    rt.update_if(|_, tx| {
        now = tx.clock();
        false
    });
    rt.state.strip.offset(now)
}

/// Whether an edge tap's turn is waiting for Rune's double-press window (#217).
pub fn tap_waiting(rt: &Runtime<State>) -> bool {
    rt.state.gesture.holding()
}

/// Whether the page on screen's paragraphs and headings carry VoiceOver's "Next page" and
/// "Previous page" as well as its document (#220; on in the apps): `just perf` times the tree with
/// and without them. The next view takes it.
pub fn paragraph_turn_actions(rt: &mut Runtime<State>, on: bool) {
    rt.update(|s, tx| {
        s.paragraph_turns = on;
        tx.instant();
    });
}

/// Whether the page strip is sliding (#135): springing, or about to.
pub fn sliding(rt: &Runtime<State>) -> bool {
    rt.state.strip.sliding()
}

/// [`settle`], but for the workers only: a slide under way goes on sliding.
pub fn settle_workers(rt: &mut Runtime<State>) {
    const APP_FRAMES: usize = 8;
    rt.frame(0.0);
    let mut app_frames = 0;
    // Whether the last frame was run with nothing owed: layout reports land a frame after the
    // layout, so one more frame is run before returning, in case one asks for work (a cover
    // that came into the library's grid asks for its art, #110).
    let mut quiet = false;
    loop {
        // A suspect cover goes to the worker at the app's next poll (#430).
        if rt.state.shelf.suspect_due() {
            quiet = false;
            app_frames += 1;
            assert!(app_frames <= APP_FRAMES, "the app never decoded a suspect cover");
            rt.frame(0.0);
            continue;
        }
        let owed = rt.state.shelf.imports_owed() > 0 || rt.state.book().is_some_and(Book::busy) || keys_owed(rt);
        if !owed {
            if quiet {
                // The last update may have been taken in before its wake.
                assert!(
                    rt.state.book().is_none_or(|book| book.woken(Duration::from_secs(30))),
                    "the layout worker didn't wake the app for an update it sent, for 30 s"
                );
                return;
            }
            quiet = true;
            rt.frame(0.0);
            continue;
        }
        quiet = false;
        if keys_owed(rt) {
            // Read the wakes first: an answer that lands after this is a wake past them.
            let seen = rt.state.keys.wakes();
            // Nothing landed yet, so one is running: wait for its wake.
            if !rt.state.keys.untaken().contains(&true) && !rt.state.keys.wait_past(seen, Duration::from_secs(30)) {
                panic!("the secret store didn't answer for 30 s");
            }
            let landed = rt.state.keys.untaken();
            rt.frame(0.0);
            // Those answers have landed (and woken the app), so the frame's poll took them. (Another
            // row's may land meanwhile: the next turn of the loop takes it.)
            let after = rt.state.keys.untaken();
            assert!(
                landed.iter().zip(after).all(|(&before, now)| !(before && now)),
                "the app's poll didn't take in the secret store's answer"
            );
            continue;
        }
        if rt.state.shelf.imports_owed() > 0 {
            let Some(wakes) = rt.state.shelf.wait_imports(Duration::from_secs(30)) else {
                panic!(
                    "the library worker didn't wake the app for 30 s; it owed {}",
                    rt.state.shelf.debug_imports()
                );
            };
            rt.frame(0.0);
            // Each wake is for an answer already sent (or the worker's end), so the frame's poll
            // takes in at least as many as there were wakes.
            assert!(
                rt.state.shelf.imports_taken() >= wakes,
                "the app's poll didn't take in what the library worker woke it for; it owed {}",
                rt.state.shelf.debug_imports()
            );
            continue;
        } else if rt.state.book().is_some_and(Book::busy) {
            if rt.state.book().is_some_and(Book::owed) {
                app_frames = 0;
                let mut got = false;
                rt.update(|s, _| got = s.book.as_mut().is_some_and(|b| b.wait(Duration::from_secs(30))));
                if !got {
                    let state = rt.state.book().map_or_else(String::new, Book::debug_owed);
                    panic!("the layout worker sent nothing for 30 s; the book was waiting on {state}");
                }
            } else {
                app_frames += 1;
                assert!(
                    app_frames <= APP_FRAMES,
                    "the app asked the worker for nothing in {APP_FRAMES} frames; the book: {}",
                    rt.state.book().map_or_else(String::new, Book::debug_owed)
                );
            }
        }
        rt.frame(0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::Duration;

    use super::{Gate, services, settle};
    use crate::{Book, Opening, Source, Status};

    const CHILD: &str = "testing::tests::child_checks_the_fixture_it_was_told_to_expect";

    /// Does nothing unless a parent set `OOK_EXPECT_FIXTURE`; then checks that `services()`
    /// opens that file. The helper of the test below, not a test of its own.
    #[test]
    fn child_checks_the_fixture_it_was_told_to_expect() {
        let Some(expected) = std::env::var_os("OOK_EXPECT_FIXTURE") else {
            return;
        };
        let expected = Path::new(&expected).canonicalize().unwrap();
        assert_eq!(services().publication, Some(Source::Path(expected)));
    }

    /// #96: a test build cargo reused from another checkout's `target/` opens the fixture of the
    /// checkout it runs in, not the one baked in at compile time. In one checkout the two are the
    /// same, so this re-runs its own binary as a child from a stand-in checkout (a tempdir with
    /// `Cargo.toml` and `fixtures/`; `TMPDIR` is assumed not to be under a checkout).
    #[test]
    fn services_open_the_fixture_of_the_checkout_the_tests_run_in() {
        let checkout = tempfile::tempdir().unwrap();
        std::fs::write(checkout.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(checkout.path().join("fixtures")).unwrap();
        std::fs::write(checkout.path().join("fixtures/pg1661.epub"), "").unwrap();
        let package = checkout.path().join("crates/ook-ui");
        std::fs::create_dir_all(&package).unwrap();

        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--test-threads=1"])
            .current_dir(&package)
            .env("CARGO_MANIFEST_DIR", &package)
            .env("OOK_EXPECT_FIXTURE", checkout.path().join("fixtures/pg1661.epub"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "child failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        // A misspelt `CHILD` runs no test and passes.
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "the child ran no test"
        );
    }

    /// #52: the worker can open the publication before the first frame, so its first update is
    /// in before the app has asked it for a layout. `settle` still ends on a laid-out chapter.
    #[test]
    fn settle_lays_out_when_the_worker_opened_before_the_first_frame() {
        let mut rt = super::headless(services(), (800.0, 600.0), 2.0);
        // Take the worker's first update (the publication opened) before any frame runs.
        rt.update(|s, _| assert!(s.book.as_mut().unwrap().wait(std::time::Duration::from_secs(30))));
        settle(&mut rt);
        let book = rt.state.book().unwrap();
        assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
        assert!(book.pixels(book.spot().unwrap()).is_some());
    }

    /// #431: an update can be taken in before its wake, and the book then says so until the app has
    /// had the wake (not only once it's on its way). `settle`'s own call isn't covered: that needs a
    /// timed hold, or a hook in the worker only that test would use.
    #[test]
    fn an_update_taken_in_owes_its_wake() {
        let hold = Gate::closed();
        let held = hold.clone();
        let (waking, started) = std::sync::mpsc::channel();
        let opening = Opening {
            source: services().publication.unwrap(),
            spine: Some(3),
            position: None,
        };
        let wake = move || {
            let _ = waking.send(());
            held.wait_open();
        };
        let mut book = Book::open(opening, None, Arc::new(wake));
        assert!(book.woken(Duration::ZERO), "nothing taken in yet");
        assert!(book.wait(Duration::from_secs(30)), "the publication opened");
        started.recv_timeout(Duration::from_secs(30)).expect("the wake started");
        assert!(!book.woken(Duration::ZERO), "its wake is held");
        hold.open();
        assert!(book.woken(Duration::from_secs(30)), "woken");
    }
}

/// A secret store whose every call fails, as a locked or missing keychain does: Settings › AI
/// says *Secret store unavailable*.
#[derive(Debug, Default)]
pub struct UnavailableStore;

impl SecretStore for UnavailableStore {
    fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Unavailable("the test store is unavailable".to_owned()))
    }

    fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("the test store is unavailable".to_owned()))
    }

    fn forget(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("the test store is unavailable".to_owned()))
    }
}

/// A [`Memory`] store that counts every call made to it, for "launch never reads the keychain".
#[derive(Debug, Default)]
pub struct CountingStore {
    inner: Memory,
    calls: AtomicUsize,
}

impl CountingStore {
    /// How many calls (`get`, `set`, `forget`) were made.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl SecretStore for CountingStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.set(name, value)
    }

    fn forget(&self, name: &str) -> Result<(), SecretError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.forget(name)
    }
}

/// `services` with `store` as the secret store.
pub fn with_secrets(services: Services, store: Arc<dyn SecretStore + Send + Sync>) -> Services {
    Services {
        secrets: Some(store),
        ..services
    }
}

/// Holds every secret store call back until [`release_secrets`], so a test sees the AI section
/// before the store answers. [`settle`] doesn't wait for a held call.
pub fn hold_secrets(services: Services) -> Services {
    Services {
        secrets_hold: Some(Gate::closed()),
        ..services
    }
}

/// Lets the held store calls run (see [`hold_secrets`]); [`settle`] then waits for them.
pub fn release_secrets(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.secrets_hold {
        gate.open();
    }
}

/// Holds the store calls back again (see [`hold_secrets`]). Call it while none is running (after
/// [`settle`]).
pub fn hold_secrets_again(rt: &mut Runtime<State>) {
    if let Some(gate) = &rt.state.services.secrets_hold {
        gate.close();
    }
}

/// The chat's key checks answer at once from now on (#353): the store's answer lands before the
/// `poll` of the frame that asked (Ask AI's click), and so before the panel's modal mounts and
/// moves the focus, as a fast keychain's can. Without it a test's store answers on its own
/// thread, mostly a frame or more later. Not with [`hold_secrets`]' gate closed.
pub fn store_answers_at_once(rt: &mut Runtime<State>) {
    rt.state.keys.at_once = true;
}

/// OpenAI's key status in Settings › AI: `None` while it's blank, waiting for the store.
pub fn key_status(rt: &Runtime<State>) -> Option<&'static str> {
    provider_key_status(rt, Provider::OpenAi)
}

/// `provider`'s key status in Settings › AI: `None` while it's blank, waiting for the store.
pub fn provider_key_status(rt: &Runtime<State>, provider: Provider) -> Option<&'static str> {
    rt.state.keys.status(provider).map(crate::ai_settings::KeyStatus::label)
}

/// Whether Settings › AI's OpenAI key field is empty (never what it holds).
pub fn key_draft_is_empty(rt: &Runtime<State>) -> bool {
    provider_key_draft_is_empty(rt, Provider::OpenAi)
}

/// Whether Settings › AI's key field for `provider` is empty (never what it holds).
pub fn provider_key_draft_is_empty(rt: &Runtime<State>, provider: Provider) -> bool {
    rt.state.keys.draft_is_empty(provider)
}

/// Settings › AI's prompt template status: *Default* or *Custom* (#248).
pub fn template_status(rt: &Runtime<State>) -> &'static str {
    crate::prompt_template::status(&rt.state, crate::prompt_template::Which::Global)
}

/// What Settings › AI's prompt template editor holds.
pub fn template_text(rt: &Runtime<State>) -> String {
    rt.state.template.text().to_owned()
}

/// Whether a prompt template edit is waiting for its save.
pub fn template_waiting(rt: &Runtime<State>) -> bool {
    rt.state.template.waiting()
}

/// What the reading settings panel's book template editor holds (#249).
pub fn book_template_text(rt: &Runtime<State>) -> String {
    rt.state.book_template.text().to_owned()
}

/// Whether a book template edit in the panel is waiting for its save.
pub fn book_template_waiting(rt: &Runtime<State>) -> bool {
    rt.state.book_template.waiting()
}

/// Whether the reading settings panel's book template editor has the keyboard focus.
pub fn book_template_focused(rt: &Runtime<State>) -> bool {
    rt.state.book_template.focused()
}

// ── The chat (#266) ──────────────────────────────────────────────────────────────────────────

pub use ook_ai::scripted::Script;

/// The chat's reply tasks alive, and its wakes, for the waits below.
#[derive(Clone, Default)]
pub(crate) struct Live {
    /// Counts the reply tasks' wakes of the app.
    pub(crate) probe: WakeProbe,
    alive: Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
}

impl Live {
    /// A reply task starts: it's alive until the guard drops (it ended, or was aborted).
    pub(crate) fn start(&self) -> Alive {
        *self.alive.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Alive(self.alive.clone())
    }

    fn count(&self) -> usize {
        *self.alive.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits up to `timeout` for no reply task to be alive.
    fn wait_none(&self, timeout: Duration) -> bool {
        let (alive, changed) = &*self.alive;
        let guard = alive.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = changed
            .wait_timeout_while(guard, timeout, |n| *n > 0)
            .unwrap_or_else(|e| e.into_inner());
        *guard == 0
    }
}

/// A reply task alive (see [`Live::start`]).
pub(crate) struct Alive(Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>);

impl Drop for Alive {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        self.0.1.notify_all();
    }
}

/// `services` whose chat replies come from `scripts`, one script per reply in order, each through
/// the real `read_stream` (`ook_ai::scripted`), never the network. The key is still read from the
/// store as `ook_ai::provider_for` reads it: with no key for the model's provider there's no
/// provider, and the reply says so. Past the last script, a reply gets none.
pub fn with_replies(services: Services, scripts: impl IntoIterator<Item = Script>) -> Services {
    let scripts = Arc::new(std::sync::Mutex::new(
        scripts.into_iter().collect::<std::collections::VecDeque<_>>(),
    ));
    Services {
        providers: Arc::new(move |store, model| {
            let key = ook_core::secrets::api_key::get(store, model.provider)?;
            Ok(key.and_then(|_| {
                let next = scripts.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                next.map(|script| script.provider())
            }))
        }),
        ..services
    }
}

pub use rune::{FakeSpeech, SpeechError, SpeechVoice};

/// A test's synthesizer for Speak (slice 16): the `FakeSpeech` every `Speech` the app makes reads
/// to, how many it made (decision 9: one, at the first Speak), and a counting audio session in
/// place of the iPhone's (decision 11).
#[derive(Clone)]
pub struct TestSpeech {
    /// What the app's `Speech` was asked to say and stop (`spoken()`, `stop_count()`), and the
    /// driver of its events (`step_word()`, `finish_active()`, `fail_active(..)`).
    pub fake: FakeSpeech,
    made: Arc<AtomicUsize>,
    session: Arc<CountingSession>,
    /// The app's worker over [`session`](TestSpeech::session).
    serial: crate::SerialSession,
    /// The `Speech` the app made: `FakeSpeech` can't cancel, so [`cancel_active`] does it here.
    ///
    /// [`cancel_active`]: TestSpeech::cancel_active
    speech: Arc<std::sync::Mutex<Option<rune::Speech>>>,
}

impl TestSpeech {
    /// How many times the app called its speech factory.
    pub fn made(&self) -> usize {
        self.made.load(Ordering::Relaxed)
    }

    /// How many times the app activated and deactivated its audio session, in that order, once its
    /// worker has made every call due. With a call held, what has ended so far.
    pub fn session(&self) -> (usize, usize) {
        if !self.session.held() {
            self.serial.settle();
        }
        let out_of_turn = self.session.out_of_turn.load(Ordering::Relaxed);
        assert!(!out_of_turn, "activated twice, or deactivated with none active");
        let voice_left_on = self.session.voice_left_on.load(Ordering::Relaxed);
        assert!(!voice_left_on, "deactivated with a passage being read");
        (
            self.session.activated.load(Ordering::Relaxed),
            self.session.deactivated.load(Ordering::Relaxed),
        )
    }

    /// Holds every later deactivation in the worker, as iOS's takes its ~0.58 s, until
    /// [`finish_deactivation`](TestSpeech::finish_deactivation).
    pub fn hold_deactivation(&self) {
        self.session.deactivation.hold();
    }

    /// Waits for the worker to be inside a held deactivation.
    pub fn wait_deactivating(&self) {
        self.session.deactivation.wait_running();
    }

    /// Lets the held deactivation end, and every later one run through.
    pub fn finish_deactivation(&self) {
        self.session.deactivation.finish();
    }

    /// Holds every later activation in the worker until
    /// [`finish_activation`](TestSpeech::finish_activation) (#411).
    pub fn hold_activation(&self) {
        self.session.activation.hold();
    }

    /// Waits for the worker to be inside a held activation.
    pub fn wait_activating(&self) {
        self.session.activation.wait_running();
    }

    /// Lets the held activation end, and every later one run through.
    pub fn finish_activation(&self) {
        self.session.activation.finish();
    }

    /// How many of the guards that keep the app running for a deactivation were taken and
    /// dropped, in that order (#410).
    pub fn kept_alive(&self) -> (usize, usize) {
        (
            self.session.kept.load(Ordering::Relaxed),
            self.session.let_go.load(Ordering::Relaxed),
        )
    }

    /// How many passages the synthesizer had been given at each activation of the audio session.
    pub fn spoken_at_activation(&self) -> Vec<usize> {
        self.session.spoken.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Pauses the passage being read without Ook asking, as iOS does for a call: Rune sends `Paused`.
    pub fn pause_active(&self) {
        let speech = self.speech.lock().unwrap_or_else(|e| e.into_inner()).clone();
        speech.expect("a synthesizer").pause();
    }

    /// Has a paused or interrupted passage go on, as iOS may after a call. Whether one did.
    pub fn resume_active(&self) -> bool {
        let speech = self.speech.lock().unwrap_or_else(|e| e.into_inner()).clone();
        speech.is_some_and(|speech| {
            speech.resume();
            speech.is_speaking()
        })
    }

    /// Cancels the passage being read without Ook asking, for what happens if iOS cancels it:
    /// Rune sends `Cancelled`. Whether one was being read.
    pub fn cancel_active(&self) -> bool {
        let speech = self.speech.lock().unwrap_or_else(|e| e.into_inner()).clone();
        speech.is_some_and(|speech| speech.active_utterance().is_some_and(|id| speech.cancel(id)))
    }
}

/// [`TestSpeech`]'s audio session: counts the calls, and notes one out of turn (two activations,
/// or a deactivation with none), which the app never makes. It runs on the app's worker, so it
/// notes rather than panics there.
#[derive(Default)]
struct CountingSession {
    fake: FakeSpeech,
    spoken: std::sync::Mutex<Vec<usize>>,
    activated: AtomicUsize,
    deactivated: AtomicUsize,
    out_of_turn: std::sync::atomic::AtomicBool,
    /// The app's `Speech`, to see that nothing is being read as the session is let go.
    speech: Arc<std::sync::Mutex<Option<rune::Speech>>>,
    voice_left_on: std::sync::atomic::AtomicBool,
    kept: AtomicUsize,
    let_go: Arc<AtomicUsize>,
    activation: CallGate,
    deactivation: CallGate,
}

/// Where a test holds one kind of session call.
#[derive(Default)]
struct CallGate {
    state: std::sync::Mutex<GateState>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct GateState {
    held: bool,
    running: bool,
}

impl CallGate {
    fn lock(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hold(&self) {
        self.lock().held = true;
    }

    fn finish(&self) {
        self.lock().held = false;
        self.changed.notify_all();
    }

    fn wait_running(&self) {
        let (_state, waited) = self
            .changed
            .wait_timeout_while(self.lock(), STUCK, |state| !state.running)
            .unwrap_or_else(|e| e.into_inner());
        assert!(!waited.timed_out(), "the held call never started");
    }

    /// Runs one call, waiting while it's held. False when nobody let it go: a UI thread that waited
    /// for the call never would, and the limit turns that into a failure.
    fn pass(&self) -> bool {
        let mut state = self.lock();
        state.running = true;
        self.changed.notify_all();
        let (mut state, waited) = self
            .changed
            .wait_timeout_while(state, STUCK, |state| state.held)
            .unwrap_or_else(|e| e.into_inner());
        state.running = false;
        !waited.timed_out()
    }
}

impl CountingSession {
    fn held(&self) -> bool {
        self.activation.lock().held || self.deactivation.lock().held
    }

    fn note_out_of_turn(&self, out_of_turn: bool) {
        self.out_of_turn.fetch_or(out_of_turn, Ordering::Relaxed);
    }

    /// Notes a synthesizer still reading: deactivating would cut it off.
    fn note_voice(&self) {
        let speech = self.speech.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let on = speech.is_some_and(|speech| speech.is_active());
        self.voice_left_on.fetch_or(on, Ordering::Relaxed);
    }
}

impl crate::SpeechSession for CountingSession {
    fn activate(&self) {
        self.note_out_of_turn(!self.activation.pass());
        let before = self.activated.fetch_add(1, Ordering::Relaxed);
        self.note_out_of_turn(before != self.deactivated.load(Ordering::Relaxed));
        let spoken = self.fake.spoken().len();
        self.spoken.lock().unwrap_or_else(|e| e.into_inner()).push(spoken);
    }

    fn deactivate(&self) {
        self.note_voice();
        self.note_out_of_turn(!self.deactivation.pass());
        // Nor may a passage have been given while it ran.
        self.note_voice();
        let after = self.deactivated.fetch_add(1, Ordering::Relaxed) + 1;
        self.note_out_of_turn(after != self.activated.load(Ordering::Relaxed));
    }

    fn keep_alive(&self) -> Option<crate::KeepAlive> {
        struct Kept(Arc<AtomicUsize>);
        impl Drop for Kept {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.kept.fetch_add(1, Ordering::Relaxed);
        Some(Box::new(Kept(self.let_go.clone())))
    }
}

/// The app's worker over `session`, waited for after each wish unless a call is held: only a held
/// one is still running when the test acts next.
fn in_step(session: Arc<CountingSession>) -> crate::SerialSession {
    let calls = session.clone();
    crate::SerialSession::new(session).in_step(move || !calls.held())
}

/// `services` whose Speak reads to a [`TestSpeech`] this hands back, in its counting audio session.
pub fn with_speech(services: Services) -> (Services, TestSpeech) {
    let fake = FakeSpeech::new();
    let handle: Arc<std::sync::Mutex<Option<rune::Speech>>> = Arc::default();
    let session = Arc::new(CountingSession {
        fake: fake.clone(),
        speech: handle.clone(),
        ..CountingSession::default()
    });
    let speech = TestSpeech {
        fake: fake.clone(),
        made: Arc::default(),
        serial: in_step(session.clone()),
        session,
        speech: handle,
    };
    let (made, handle) = (speech.made.clone(), speech.speech.clone());
    let services = Services {
        speech: Arc::new(move || {
            made.fetch_add(1, Ordering::Relaxed);
            let speech = rune::Speech::fake(&fake);
            *handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(speech.clone());
            speech
        }),
        speech_session: Some(speech.serial.clone()),
        ..services
    };
    (services, speech)
}

/// How many times anything woke the app through the waker Rune gave it at setup (the layout
/// worker's, the keychain's, the chat's, and any other handed `State`'s). A headless runtime polls
/// every frame anyway, so only this count shows a wake that would draw a frame on a device.
pub fn app_wakes(rt: &Runtime<State>) -> u64 {
    rt.state.wakes.count()
}

thread_local! {
    static UNPACKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many pages this thread has unpacked for Rune (#233): the test's, which is its UI thread.
pub fn unpacks() -> usize {
    UNPACKS.get()
}

pub(crate) fn count_unpack() {
    UNPACKS.set(UNPACKS.get() + 1);
}

/// Whether the chat's tokio runtime has been built.
pub fn chat_runtime_started(rt: &Runtime<State>) -> bool {
    rt.state.chat.runtime_started()
}

/// Ask AI with `selected` as the passage, with the chat panel open: what the chrome's button or
/// the selection menu's item would do. No input gets there today: the panel is a modal, so a
/// press, a key or VoiceOver can't reach the chrome or the page past it
/// (`the_book_under_the_chat_is_out_of_reach`), and a selection can't be made on the page under it
/// (Rune refuses `Tx::select_text` there). The branch (decision 3 on #264) is kept for a later
/// Rune or a non-modal panel (the cut list), and this is the one way to it.
pub fn ask_ai_past_the_panel(rt: &mut Runtime<State>, selected: &str) {
    assert!(
        rt.state.chat.is_open(),
        "the chat panel isn't open: press Ask AI instead"
    );
    let selected = selected.to_owned();
    rt.update(move |s, tx| crate::chat::ask_about(s, Some(&selected), tx));
}

/// Close book's press, past the chat panel: no input gets there with the panel open (a modal),
/// so this is the one way to `closing_the_book_ends_the_chat`'s branch.
pub fn close_book(rt: &mut Runtime<State>) {
    rt.update(crate::close_book);
}

/// What VoiceOver is given to read of a settled reply whose Markdown is `markdown` (decision 10).
pub fn chat_announcement(markdown: &str) -> String {
    crate::chat::announcement(markdown)
}

/// What's in the chat's composer.
pub fn chat_draft(rt: &Runtime<State>) -> String {
    rt.state.chat.draft().to_owned()
}

/// Whether the scrubber is shown (#362), in the state: also with no book to draw it over.
pub fn scrubber_shown(rt: &Runtime<State>) -> bool {
    rt.state.scrubber.shown
}

/// Shows the scrubber in the state, as the `book-scrubber` snap scene does: before the book's
/// first layout when called on a fresh runtime.
pub fn show_scrubber(rt: &mut Runtime<State>) {
    rt.state.scrubber.shown = true;
}

/// The folio button's rect in window points, as the arbiter is given it (`Scene::folio`).
pub fn folio_rect(rt: &Runtime<State>) -> [f32; 4] {
    rt.state.folio_rect
}

/// Whether the chat panel is open.
pub fn chat_open(rt: &Runtime<State>) -> bool {
    rt.state.chat.is_open()
}

/// The chat's messages so far, as (whether it's the reader's, its text).
pub fn chat_messages(rt: &Runtime<State>) -> Vec<(bool, String)> {
    rt.state
        .chat
        .conversation()
        .messages()
        .iter()
        .map(|m| (m.role() == ook_ai::Role::User, m.text().to_owned()))
        .collect()
}

/// The chat's reply tasks' wakes of the app so far.
pub fn chat_wakes(rt: &Runtime<State>) -> u64 {
    rt.state.chat.live.probe.count()
}

/// How many of the chat's reply tasks are alive (streaming, or waiting for the key).
pub fn chat_tasks(rt: &Runtime<State>) -> usize {
    rt.state.chat.live.count()
}

/// Waits until the reply streaming from `script` has handed the app everything it was released
/// (its stream waits for more), or its task has ended. Runs no frame: the pieces are in the
/// chat's inbox, for the next drain. Panics after 30 s with what it saw.
pub fn reply_waits(rt: &Runtime<State>, script: &Script) {
    let start = std::time::Instant::now();
    loop {
        if rt.state.chat.live.wait_none(Duration::from_millis(2)) {
            return;
        }
        if script.wait_parked(usize::MAX, Duration::from_millis(2)) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the chat's reply neither waited nor ended in 30 s: {script:?}, {} task(s) alive",
            rt.state.chat.live.count()
        );
    }
}

/// Waits until none of the chat's reply tasks is alive: each ended, or was aborted and dropped.
/// Runs no frame. Panics after 30 s.
pub fn wait_no_reply(rt: &Runtime<State>) {
    assert!(
        rt.state.chat.live.wait_none(Duration::from_secs(30)),
        "{} chat reply task(s) still alive after 30 s",
        rt.state.chat.live.count()
    );
}

/// The chat's drain interval on the frame clock, for the tests' host models.
pub const CHAT_DRAIN_EVERY: f64 = crate::chat::DRAIN_EVERY;

/// [`reply_waits`], then frames past the chat's drain ([`crate::chat::DRAIN_EVERY`]), so what the
/// reply sent is on screen.
pub fn take_reply(rt: &mut Runtime<State>, script: &Script) {
    reply_waits(rt, script);
    rt.frame(crate::chat::DRAIN_EVERY);
    rt.frame(crate::chat::DRAIN_EVERY);
}
