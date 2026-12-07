//! The tests' gates on the workers. Always compiled, because `Services`, the book and the
//! library's imports carry an `Option<Gate>` (always `None` in the apps); only the `testing`
//! feature can make one.

use std::sync::{Arc, Condvar, Mutex};

/// The tests' hold on a worker. On the layout worker, while closed, it lays out only the
/// chapter the book opened at; on the library worker, it stages nothing (#107). Production code
/// never sets one: `testing::gated_services` and `testing::hold_imports` are the only ways to
/// get one.
#[derive(Clone)]
pub struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    /// Whether `gate` (none in production) lets chapter `spine_index` be laid out, for a book
    /// opened at `opened_at`. The book view and its worker both ask this, so `settle` waits for
    /// exactly the layouts the worker does.
    pub(crate) fn lets(gate: Option<&Gate>, opened_at: usize, spine_index: usize) -> bool {
        gate.is_none_or(Gate::is_open) || spine_index == opened_at
    }

    pub(crate) fn is_open(&self) -> bool {
        *self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Blocks the calling worker until the gate is open.
    pub(crate) fn wait_open(&self) {
        let (open, changed) = &*self.0;
        let guard = open.lock().unwrap_or_else(|e| e.into_inner());
        drop(changed.wait_while(guard, |open| !*open));
    }

    #[cfg(feature = "testing")]
    pub(crate) fn closed() -> Gate {
        Gate(Arc::default())
    }

    #[cfg(feature = "testing")]
    pub(crate) fn open(&self) {
        self.set(true);
    }

    #[cfg(feature = "testing")]
    pub(crate) fn close(&self) {
        self.set(false);
    }

    #[cfg(feature = "testing")]
    fn set(&self, to: bool) {
        let (open, changed) = &*self.0;
        *open.lock().unwrap_or_else(|e| e.into_inner()) = to;
        changed.notify_all();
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
