//! Fake services for driving [`app`](crate::app) in tests (#21 Q4). Slice 1 needs only a
//! publication backed by a committed fixture.

use crate::Services;

/// The committed Sherlock Holmes EPUB (`fixtures/pg1661.epub`). The path points into the source
/// tree, so this is for tests run from a checkout.
pub fn services() -> Services {
    Services::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/pg1661.epub"))
}
