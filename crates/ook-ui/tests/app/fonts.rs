//! A book's embedded fonts in the book view (#183): the worker registers them when the book
//! opens, before its first layout, so the first page drawn is already in the book's faces.
//! Outcomes are read where the platform gets them: the page's pixels as drawn.

use ook_core::{Publication, ReadingSettings, Theme};
use ook_layout::{
    BookEngine, BookFonts, ContentDocument, RasterContext, ReaderEngine, StylesheetCache, Viewport, raster,
};
use ook_ui::testing::{self, settle};

/// `embedded-font.epub`'s first chapter, opened in an 800 × 900 window at 2×: the page on
/// screen is the one an engine with the book's fonts registered draws, pixel for pixel, and
/// not the one without them (most of its lines are in the fixture's script face).
#[test]
fn book_fonts_set_the_first_page_drawn() {
    let mut rt = testing::headless(testing::fixture_services("embedded-font.epub"), (800.0, 900.0), 2.0);
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    let current = book.current();
    let page = &book.pages()[current];
    let viewport = Viewport {
        width: page.width,
        height: page.height,
    };
    let pixels = rt
        .capture_subtree_pixels(&format!("page-{current}"))
        .expect("the page draws");
    let (_, _, drawn) = pixels.to_rgba().expect("CPU pixels");

    let publication = Publication::open(ook_testkit::fixture("embedded-font.epub")).expect("the fixture opens");
    let book = StylesheetCache::new(publication);
    let href = book.spine()[0].clone();
    let bytes = book.content_document(0).expect("chapter 1");
    let expected = |registered: bool| {
        let mut engine = ReaderEngine::new();
        if registered {
            engine.register_book_fonts(&BookFonts::of(&book), &book);
        }
        let document = ContentDocument {
            href: &href,
            bytes: &bytes,
        };
        let chapter = engine
            .paginate(document, &book, &ReadingSettings::default(), viewport)
            .expect("chapter 1 lays out");
        raster(&chapter.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &book).rgba
    };
    let differing = |a: &[u8], b: &[u8]| {
        assert_eq!(a.len(), b.len(), "same size");
        a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count()
    };
    let (with, without) = (expected(true), expected(false));
    assert!(differing(&with, &without) > 10_000, "the book's faces change the page");
    assert_eq!(differing(&drawn, &with), 0, "the page is drawn in the book's faces");
}
