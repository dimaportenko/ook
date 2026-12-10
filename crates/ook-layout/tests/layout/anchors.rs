//! The text-anchor invariants (ADR-0003, #13), as properties over the two XHTML fixtures, every
//! content document of `pg1661.epub` (#61) and `se-the-time-machine.epub` that has text,
//! `media-supports/` and the sloppy EPUB 2's chapter, each laid out with its own stylesheets
//! (#156), at viewports
//! 320–1600 × 480–1200 pt, snapped to device pixels at scale 1, 2 or 3, with the font size, line
//! height and margins varied.
//!
//! A plain `cargo test` runs a few cases from a fixed seed, to fit the test budget
//! (CODING_STANDARDS.md), so it covers part of the book on each run; `just soak` runs 4096
//! (`PROPTEST_CASES`), which covers all of it.

use crate::support;

use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

use ook_core::{Publication, ReadingSettings};
use ook_layout::{
    BlockTree, BookEngine, Chapter, ContentDocument, NoResources, ReaderEngine, ResourceResolver, Viewport,
};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};
use support::{fixture, invariants};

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

/// A content document the properties draw from: its name in a failure, its zip path and bytes,
/// and the publication its stylesheets come from.
struct Document {
    name: String,
    href: String,
    bytes: Vec<u8>,
    resources: Resources,
}

enum Resources {
    None,
    Book(Arc<Publication>),
    Folder(support::Folder),
}

impl Document {
    fn content(&self) -> ContentDocument<'_> {
        ContentDocument {
            href: &self.href,
            bytes: &self.bytes,
        }
    }

    fn resources(&self) -> &dyn ResourceResolver {
        match &self.resources {
            Resources::None => &NoResources,
            Resources::Book(book) => &**book,
            Resources::Folder(folder) => folder,
        }
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name) // a failing case names its document, not its bytes
    }
}

/// The two XHTML fixtures, `media-supports/`, then the spine documents with text of pg1661 (all
/// but the cover), The Time Machine (all but the titlepage's image) and the sloppy EPUB 2.
static DOCUMENTS: LazyLock<Vec<Document>> = LazyLock::new(|| {
    let mut documents: Vec<Document> = ["red-headed-league.xhtml", "giant-paragraph.xhtml"]
        .into_iter()
        .map(|name| Document {
            name: name.to_owned(),
            href: name.to_owned(),
            bytes: fixture(name),
            resources: Resources::None,
        })
        .collect();
    let (bytes, folder) = support::media_supports();
    documents.push(Document {
        name: "media-supports".into(),
        href: support::MEDIA_SUPPORTS_HREF.into(),
        bytes,
        resources: Resources::Folder(folder),
    });
    let engine = ReaderEngine::new();
    for (fixture, with_text) in [
        ("pg1661.epub", 14),
        ("se-the-time-machine.epub", 17),
        ("sloppy-epub2.epub", 1),
    ] {
        let book = Arc::new(Publication::open(ook_testkit::fixture(fixture)).expect("the fixture opens"));
        let before = documents.len();
        for (i, href) in book.spine().iter().enumerate() {
            let bytes = book.content_document(i).expect("a spine document");
            let document = Document {
                name: format!("{fixture} spine {i}"),
                href: href.clone(),
                bytes,
                resources: Resources::Book(book.clone()),
            };
            if engine.has_text(document.content(), document.resources()) {
                documents.push(document);
            }
        }
        // A document that stopped parsing would drop out here and leave the properties green.
        assert_eq!(
            documents.len() - before,
            with_text,
            "{fixture}: spine documents with text"
        );
    }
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
            .paginate(
                document.content(),
                document.resources(),
                &layout.settings,
                layout.viewport,
            )
            .unwrap_or_else(|e| panic!("{} parses: {e}", document.name))
    })
}

fn blocks(document: &Document, layout: &Layout) -> BlockTree {
    ENGINE
        .with_borrow(|e| e.blocks(document.content(), document.resources(), &layout.settings))
        .unwrap_or_else(|e| panic!("{} parses: {e}", document.name))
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
            verdict(invariants::pages_tile_the_chapter(&chapter, &blocks(document, &layout)))?;
        }

        /// What `ook-ui` relies on for heading levels (#156): `blocks()` and the pages, given the
        /// same resources, see the same text blocks, by index and element.
        #[test]
        fn blocks_and_pages_agree_on_text_blocks(document in document(), layout in layout()) {
            let chapter = lay_out(document, &layout);
            let mut from_pages: Vec<(usize, Vec<u32>)> = Vec::new();
            for s in chapter.pages().iter().flat_map(|p| &p.segments) {
                if from_pages.last().is_none_or(|(block, _)| *block != s.block) {
                    from_pages.push((s.block, s.path.to_vec()));
                }
            }
            let blocks = blocks(document, &layout);
            let from_blocks: Vec<(usize, Vec<u32>)> =
                blocks.text_blocks().iter().enumerate().map(|(i, b)| (i, b.path.to_vec())).collect();
            prop_assert_eq!(from_pages, from_blocks);
        }

        #[test]
        fn anchor_serialization_round_trips(document in document(), layout in layout()) {
            verdict(invariants::anchor_serialization_round_trips(&lay_out(document, &layout)))?;
        }
    }
}
