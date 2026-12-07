//! Fake services for driving [`app`](crate::app) in tests (#21 Q4): a publication backed by a
//! committed fixture, and a gate that holds the layout worker back from neighbour chapters.
//!
//! Only with the `testing` feature, which `ook-ui`'s and `ook-ios`'s tests turn on: the apps
//! carry neither this module nor `ook-testkit`.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::Duration;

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

/// The build stamp tests see in the chrome (#89), in place of the real commit.
pub const STAMP: &str = "abc1234";

/// A library in a tempfile data folder, on a settable clock with counter names (`book-1`,
/// `book-2`, …), seeded through `ook-core` as the import ticket's worker will fill it. Dropping it
/// removes the folder.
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
    let mut rt = crate::app(services).headless_runtime(size, rune::Env::new(false, scale));
    rt.window_focus(true);
    rt
}

/// The committed fixture with the worker's neighbour layouts held back: it lays out only the
/// chapter the book opens at until [`open_gate`]. For "a turn into a chapter that isn't laid out
/// yet", without racing the worker.
pub fn gated_services() -> Services {
    Services {
        neighbour_gate: Some(Gate::closed()),
        ..services()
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

/// Runs frames until the layout worker has finished the chapters of the focus window and the
/// mounted pages' rasters (or failed), waiting on the worker's channel rather than the clock, so what a test sees never
/// depends on timing.
///
/// While the book is busy but the worker owes nothing, the next move is the app's (#52): the
/// view's layout report, which asks for the first layout, lands a frame after the view is laid
/// out. Then it runs another frame instead of waiting.
///
/// Panics if the worker sends nothing for 30 s, or the app asks it for nothing for
/// `APP_FRAMES` frames.
pub fn settle(rt: &mut Runtime<State>) {
    const APP_FRAMES: usize = 8;
    rt.frame(0.0);
    let mut app_frames = 0;
    while rt.state.book().is_some_and(Book::busy) {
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
        rt.frame(0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::{services, settle};
    use crate::{Source, Status};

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
}
