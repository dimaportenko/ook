//! The tests' gate on the layout worker. Always compiled, because `Services` and the book carry
//! an `Option<Gate>` (always `None` in the apps); only the `testing` feature can make one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The tests' hold on the layout worker: while closed, it lays out only the chapter the book
/// opened at. Production code never sets one: `testing::gated_services` is the only way to get
/// one.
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

    #[cfg(feature = "testing")]
    pub(crate) fn closed() -> Gate {
        Gate(Arc::default())
    }

    #[cfg(feature = "testing")]
    pub(crate) fn open(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[cfg(feature = "testing")]
    pub(crate) fn close(&self) {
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
