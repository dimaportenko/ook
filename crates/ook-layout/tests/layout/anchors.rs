//! The text-anchor invariants (ADR-0003, #13), as properties over the two XHTML fixtures and
//! every content document of `pg1661.epub` that has text (#61), laid out at viewports
//! 320–1600 × 480–1200 pt, snapped to device pixels at scale 1, 2 or 3, with the font size, line
//! height and margins varied.
//!
//! A plain `cargo test` runs a few cases from a fixed seed, to fit the test budget
//! (CODING_STANDARDS.md), so it covers part of the book on each run; `just soak` runs 4096
//! (`PROPTEST_CASES`), which covers all of it.

use crate::support;

use std::cell::RefCell;
use std::sync::LazyLock;

use ook_core::{Publication, ReadingSettings};
use ook_layout::{BookEngine, Chapter, NoResources, ReaderEngine, Viewport};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};
use support::{doc, fixture, invariants};

/// Cases per property in a plain `cargo test`.
const CASES: u32 = 16;

fn config() -> Config {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(CASES);
    Config {
        cases,
        rng_seed: RngSeed::Fixed(0x00c0_ffee),
        ..Config::default()
    }
}

/// A content document the properties draw from: its name in a failure, and its bytes.
struct Document {
    name: String,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name) // a failing case names its document, not its bytes
    }
}

/// The two XHTML fixtures, then pg1661's spine documents with text (all but the cover).
static DOCUMENTS: LazyLock<Vec<Document>> = LazyLock::new(|| {
    let mut documents: Vec<Document> = ["red-headed-league.xhtml", "giant-paragraph.xhtml"]
        .into_iter()
        .map(|name| Document {
            name: name.to_owned(),
            bytes: fixture(name),
        })
        .collect();
    let book = Publication::open(ook_testkit::fixture("pg1661.epub")).expect("pg1661 opens");
    let engine = ReaderEngine::new();
    for i in 0..book.spine().len() {
        let bytes = book.content_document(i).expect("a spine document");
        if engine.has_text(doc(&bytes)) {
            documents.push(Document {
                name: format!("pg1661 spine {i}"),
                bytes,
            });
        }
    }
    // A document that stopped parsing would drop out here and leave the properties green.
    assert_eq!(
        documents.len(),
        2 + 14,
        "pg1661: every spine document but the cover has text"
    );
    documents
});

/// One way to lay a chapter out: the window and the reading settings.
#[derive(Clone, Debug)]
struct Layout {
    viewport: Viewport,
    settings: ReadingSettings,
}

fn layout() -> impl Strategy<Value = Layout> {
    (
        1..=3u32,
        320..=1600u32,
        480..=1200u32,
        0..=1000u32,
        0..=1000u32,
        (3..=10u16, 10..=20u16, 2..=8u16),
    )
        .prop_map(|(scale, w, h, dw, dh, (size, line, margins))| {
            // A window is a whole number of device pixels, so at scale 2 and 3 its size in
            // points is often fractional.
            let px = |pt: u32, frac: u32| (pt * scale + frac * scale / 1000) as f32 / scale as f32;
            Layout {
                viewport: Viewport {
                    width: px(w, dw),
                    height: px(h, dh),
                },
                settings: ReadingSettings {
                    font_size: size * 25,
                    line_height: line * 10,
                    page_margins: margins * 25,
                    ..ReadingSettings::default()
                },
            }
        })
}

fn document() -> impl Strategy<Value = &'static Document> {
    (0..DOCUMENTS.len()).prop_map(|i| &DOCUMENTS[i])
}

thread_local! {
    // One engine per test thread: building the font library for every case costs more than
    // laying the chapter out.
    static ENGINE: RefCell<ReaderEngine> = RefCell::new(ReaderEngine::new());
}

fn lay_out(document: &Document, layout: &Layout) -> Chapter {
    ENGINE.with_borrow_mut(|engine| {
        engine
            .paginate(doc(&document.bytes), &NoResources, &layout.settings, layout.viewport)
            .unwrap_or_else(|e| panic!("{} parses: {e}", document.name))
    })
}

/// An invariant's verdict, as a property-test result.
fn verdict(check: Result<(), String>) -> Result<(), TestCaseError> {
    check.map_err(TestCaseError::fail)
}

/// In a module only for the allow: a lint attribute on a macro call doesn't reach its expansion.
#[allow(
    clippy::disallowed_macros,
    reason = "proptest! expands to concat!(file!(), ..), not to an env! path"
)]
mod properties {
    use super::*;

    proptest! {
        #![proptest_config(config())]

        #[test]
        fn page_of_anchor_of_is_identity(document in document(), layout in layout()) {
            verdict(invariants::page_of_anchor_of_is_identity(&lay_out(document, &layout)))?;
        }

        #[test]
        fn anchor_survives_relayout(document in document(), before in layout(), after in layout()) {
            verdict(invariants::anchor_survives_relayout(&lay_out(document, &before), &lay_out(document, &after)))?;
        }

        #[test]
        fn pages_tile_the_chapter(document in document(), layout in layout()) {
            let chapter = lay_out(document, &layout);
            let blocks = ENGINE.with_borrow(|e| e.blocks(doc(&document.bytes), &layout.settings)).unwrap();
            verdict(invariants::pages_tile_the_chapter(&chapter, &blocks))?;
        }

        #[test]
        fn anchor_serialization_round_trips(document in document(), layout in layout()) {
            verdict(invariants::anchor_serialization_round_trips(&lay_out(document, &layout)))?;
        }
    }
}
