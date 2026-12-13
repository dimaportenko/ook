//! The text-anchor invariants (ADR-0003, #13), as properties over the seven XHTML fixtures, every
//! content document of `pg1661.epub` (#61), `se-the-time-machine.epub` and `links.epub` (#181)
//! that has text, every one of `images.epub`'s (#182: image-only pages included),
//! `media-supports/` and the sloppy EPUB 2's chapter, each laid out with its own stylesheets
//! (#156), at viewports
//! 320–1600 × 480–1200 pt, snapped to device pixels at scale 1, 2 or 3, with the typography
//! varied: the font, its size, the line height, the margins and the line length (#204). A
//! restyle of the kept, settings-free blocks lays out the same pages as a fresh layout
//! (`restyled_layout_equals_fresh_layout`, ADR-0002).
//!
//! A plain `cargo test` runs a few cases from a fixed seed, to fit the test budget
//! (CODING_STANDARDS.md), so it covers part of the book on each run; `just soak` runs 4096
//! (`PROPTEST_CASES`), which covers all of it.

use crate::support;

use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

use ook_core::{FontFamily, Publication, TextAnchor, Typography};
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

/// The seven XHTML fixtures, `media-supports/`, then the spine documents with text of pg1661 (all
/// but the cover), The Time Machine (all but the titlepage's image), the sloppy EPUB 2 and
/// `links.epub`, and every spine document of `images.epub`, its cover and plate (no text) too.
static DOCUMENTS: LazyLock<Vec<Document>> = LazyLock::new(|| {
    let mut documents: Vec<Document> = [
        "red-headed-league.xhtml",
        "giant-paragraph.xhtml",
        "lists-and-blockquote.xhtml",
        "table.xhtml",
        "breaks.xhtml",
        "widows-orphans.xhtml",
        "inline.xhtml",
    ]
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
        ("links.epub", 4),
        ("images.epub", 5),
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
            let has_text = engine
                .blocks(document.content(), document.resources(), &Typography::default())
                .is_ok_and(|tree| !tree.text_blocks().is_empty());
            if fixture == "images.epub" || has_text {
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
    settings: Typography,
}

fn layout() -> impl Strategy<Value = Layout> {
    (
        1..=3u32,
        320..=1600u32,
        480..=1200u32,
        0..=1000u32,
        0..=1000u32,
        (3..=10u16, 10..=20u16, 2..=8u16, 9..=20u16, 0..FontFamily::ALL.len()),
    )
        .prop_map(|(scale, w, h, dw, dh, (size, line, margins, length, font))| {
            // A window is a whole number of device pixels, so at scale 2 and 3 its size in
            // points is often fractional.
            let px = |pt: u32, frac: u32| (pt * scale + frac * scale / 1000) as f32 / scale as f32;
            Layout {
                viewport: Viewport {
                    width: px(w, dw),
                    height: px(h, dh),
                },
                settings: Typography {
                    font_family: FontFamily::ALL[font],
                    font_size: size * 25,
                    line_height: line * 10,
                    page_margins: margins * 25,
                    max_line_length: length * 5,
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

/// `document` styled once (parsed and cascaded without the settings), laid out under `before`,
/// then restyled under `after` from the same kept blocks (#204), as the book view's worker does
/// on a typography change or a resize; with how many documents the engine parsed meanwhile.
fn restyled(document: &Document, before: &Layout, after: &Layout) -> (Chapter, u64) {
    ENGINE.with_borrow_mut(|engine| {
        let mut styled = engine
            .style(document.content(), document.resources())
            .unwrap_or_else(|e| panic!("{} parses: {e}", document.name));
        let parsed = engine.parses();
        engine.restyle(&mut styled, &before.settings, before.viewport);
        let chapter = engine.restyle(&mut styled, &after.settings, after.viewport);
        (chapter, engine.parses() - parsed)
    })
}

/// Everything a page's glyph runs draw, in full (`GlyphRun`'s `Debug` leaves out the font and the
/// glyphs, #212's review): each run's font (its data and face index), size, variation
/// coordinates, faux bold and slant, every glyph id and pen position, and its source.
fn runs(page: &ook_layout::Page) -> Vec<String> {
    (page.runs.iter())
        .map(|r| {
            format!(
                "font {} #{} size {:?} coords {:?} embolden {} skew {:?} glyphs {:?} at {:?} {:?}",
                r.font.data.id(),
                r.font.index,
                r.size,
                r.coords,
                r.embolden,
                r.skew,
                r.glyphs,
                r.path,
                r.source
            )
        })
        .collect()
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

        /// ADR-0002's restyle without re-parse (#204): a chapter restyled from its kept blocks,
        /// after a layout under other settings, is page for page the chapter a fresh parse and
        /// cascade lay out under the same key, and the restyles parse nothing. The font always
        /// changes between the two (#205), so a stack or a `ch` kept from the first restyle
        /// would show.
        #[test]
        fn restyled_layout_equals_fresh_layout(
            document in document(),
            before in layout(),
            after in layout(),
            shift in 1..FontFamily::ALL.len(),
        ) {
            let mut after = after;
            let at = FontFamily::ALL.iter().position(|f| *f == before.settings.font_family).unwrap();
            after.settings.font_family = FontFamily::ALL[(at + shift) % FontFamily::ALL.len()];
            let (restyled, parsed) = restyled(document, &before, &after);
            prop_assert_eq!(parsed, 0, "a restyle parsed");
            let fresh = lay_out(document, &after);
            prop_assert_eq!(restyled.pages().len(), fresh.pages().len(), "page counts");
            for (i, (r, f)) in restyled.pages().iter().zip(fresh.pages()).enumerate() {
                prop_assert_eq!(&r.text, &f.text, "page {} text", i);
                prop_assert_eq!(&r.segments, &f.segments, "page {} segments", i);
                prop_assert_eq!(&r.rects, &f.rects, "page {} char rects", i);
                prop_assert_eq!(format!("{:?}", r), format!("{:?}", f), "page {} drawn", i);
                prop_assert_eq!(runs(r), runs(f), "page {} glyph runs", i);
            }
        }

        /// A selection's range (#219, ADR-0003's addendum): from any char of a page to any char
        /// after it, the range's start is that char's anchor and its end is one past the last
        /// one's, so both resolve (`page_of`) to the page they were picked on, and each lies in
        /// the source range of the line its char is on. Two picks in one place are one char.
        #[test]
        fn selection_range_round_trips(
            document in document(),
            layout in layout(),
            (page, a, b) in (any::<prop::sample::Index>(), any::<prop::sample::Index>(), any::<prop::sample::Index>()),
        ) {
            let chapter = lay_out(document, &layout);
            let p = page.index(chapter.pages().len());
            let page = &chapter.pages()[p];
            // Every char of the page's text that isn't a line's end.
            let chars: Vec<(usize, char)> = page.text.char_indices().filter(|&(_, c)| c != '\n').collect();
            prop_assume!(!chars.is_empty());
            let (x, y) = (a.index(chars.len()), b.index(chars.len()));
            let ((from, _), (to, last)) = (chars[x.min(y)], chars[x.max(y)]);
            let (start, end) = page
                .selection_anchors(from, to + last.len_utf8())
                .expect("a range from a char to one after it");
            prop_assert_eq!(chapter.page_of(&start), p, "start {} of {:?}", start, document);
            let last_char = TextAnchor { offset: end.offset - 1, ..end.clone() };
            prop_assert_eq!(chapter.page_of(&last_char), p, "last {} of {:?}", last_char, document);
            for (at, anchor) in [(from, &start), (to, &last_char)] {
                let line = page.segments.iter().find(|s| s.text.contains(&at)).unwrap();
                prop_assert!(
                    *line.path == *anchor.path && line.source.contains(&anchor.offset),
                    "{} outside its line's source {:?} of {:?}", anchor, line.source, document
                );
            }
            if start.path == end.path {
                prop_assert!(start.offset < end.offset, "{} to {}", start, end);
            }
        }

        #[test]
        fn anchor_serialization_round_trips(document in document(), layout in layout()) {
            verdict(invariants::anchor_serialization_round_trips(&lay_out(document, &layout)))?;
        }
    }
}
