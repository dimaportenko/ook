//! Fake services for driving [`app`](crate::app) in tests (#21 Q4). Slice 1 needs only a
//! publication backed by a committed fixture.

use std::time::Duration;

use rune::Runtime;

use crate::{Book, Services, State};

/// The committed Sherlock Holmes EPUB (`fixtures/pg1661.epub`). The path points into the source
/// tree, so this is for tests run from a checkout.
pub fn services() -> Services {
    Services::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/pg1661.epub"))
}

/// Runs frames until the layout worker has finished the chapter and the mounted pages' rasters
/// (or failed), waiting on the
/// worker's channel rather than the clock, so what a test sees never depends on timing.
///
/// Panics if the worker sends nothing for 30 s.
pub fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.0);
    loop {
        let waiting = rt.state.book().is_some_and(Book::busy);
        if !waiting {
            break;
        }
        let mut got = false;
        rt.update(|s, _| got = s.book.as_mut().is_some_and(|b| b.wait(Duration::from_secs(30))));
        assert!(got, "the layout worker sent nothing for 30 s");
        rt.frame(0.0);
    }
}
