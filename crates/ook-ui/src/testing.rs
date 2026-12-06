//! Fake services for driving [`app`](crate::app) in tests (#21 Q4): a publication backed by a
//! committed fixture, and a gate that holds the layout worker back from neighbour chapters.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::Runtime;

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
        neighbour_gate: Some(Gate(Arc::default())),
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

/// Puts the window's content at `origin` on screen (its top-left, in global screen points), as
/// the stage's `on_screen_layout` reports a window move (#78): a change from the last origin is
/// the gesture arbiter's `WindowAt`.
///
/// A workaround: Rune (at `2e4cf2c`) keeps `Runtime::set_window_origin` crate-private, and the
/// public `Runtime::set_window_pixels` moves only `Drag::screen_point`, so a headless run can't
/// move the window. This hands the app the report directly, so it skips the stage's
/// `on_screen_layout` wiring (`view` in `lib.rs`): that one line is checked only in a real window
/// and by hand. Remove it once Rune makes the window origin settable in tests
/// (<https://github.com/anomalyco/rune/issues/4078>): call that instead, so the test goes through
/// `on_screen_layout`.
pub fn move_window(rt: &mut Runtime<State>, origin: [f32; 2]) {
    rt.update(|s, _| crate::window_at(s, origin));
}

/// The tests' hold on the layout worker: while closed, it lays out only the chapter the book
/// opened at. Production code never sets one: [`gated_services`] is the only way to get one.
#[derive(Clone)]
pub struct Gate(Arc<AtomicBool>);

impl Gate {
    /// Whether `gate` (none in production) lets chapter `spine_index` be laid out, for a book
    /// opened at `opened_at`. The book view and its worker both ask this, so `settle` waits for
    /// exactly the layouts the worker does.
    pub(crate) fn lets(gate: Option<&Gate>, opened_at: usize, spine_index: usize) -> bool {
        gate.is_none_or(Gate::is_open) || spine_index == opened_at
    }

    fn is_open(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub(crate) fn open(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn close(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl PartialEq for Gate {
    fn eq(&self, other: &Gate) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Gate {}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gate({})", if self.is_open() { "open" } else { "closed" })
    }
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
        assert_eq!(services().publication, Source::Path(expected));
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
