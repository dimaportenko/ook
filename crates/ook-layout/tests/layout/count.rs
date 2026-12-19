//! The book's page count (#360, ADR-0008): the counter's path, a second engine of its own, gives
//! the pages the book view's worker lays out under the same key.

use ook_core::{FontFamily, Publication, Typography};
use ook_layout::{BookFonts, ContentDocument, LayoutKey, ReaderEngine, StylesheetCache, Viewport, count_pages};

fn key(width: f32, height: f32, typography: Typography) -> LayoutKey {
    LayoutKey {
        typography,
        viewport: Viewport { width, height },
        scale: 2.0,
        font_set: 0,
    }
}

fn open(name: &str) -> StylesheetCache<Publication> {
    StylesheetCache::new(Publication::open(ook_testkit::fixture(name)).expect("the fixture opens"))
}

fn engine(book: &StylesheetCache<Publication>) -> ReaderEngine {
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(book), book);
    engine
}

/// The worker's way (`book.rs`): each chapter styled once and kept, restyled under one key and
/// then another (a resize, a typography change), in its own engine, with the chapter laid out
/// before it in that engine's history.
fn laid_out(book: &StylesheetCache<Publication>, before: &LayoutKey, key: &LayoutKey) -> Vec<u32> {
    let mut engine = engine(book);
    (0..book.spine().len())
        .map(|i| {
            let bytes = book.content_document(i).unwrap_or_default();
            let document = ContentDocument {
                href: &book.spine()[i],
                bytes: &bytes,
            };
            let mut styled = engine.style_or_failed(document, book);
            engine.restyle(&mut styled, &before.typography, before.viewport);
            engine.restyle(&mut styled, &key.typography, key.viewport).pages().len() as u32
        })
        .collect()
}

/// The counter's count equals the pages the worker lays out, chapter by chapter, over the EPUB
/// fixtures but the two long books, at a phone's page and a Mac window's, under the default
/// settings and a larger Sans: the two engines see the same faces and the layout is deterministic
/// (#359 §1). A failing chapter counts as the page the strip shows for it (`sloppy-epub2`'s).
#[test]
fn a_count_equals_the_laid_out_chapters() {
    let sans = Typography {
        font_family: FontFamily::Sans,
        font_size: 150,
        ..Typography::default()
    };
    let keys = [key(390.0, 707.0, Typography::default()), key(1280.0, 760.0, sans)];
    for name in ["links.epub", "images.epub", "embedded-font.epub", "sloppy-epub2.epub"] {
        let book = open(name);
        for (k, key) in keys.iter().enumerate() {
            let counted = count_pages(&mut engine(&book), &book, key, |_| true).expect("not cancelled");
            let other = &keys[1 - k];
            assert_eq!(counted, laid_out(&book, other, key), "{name} at {:?}", key.viewport);
            assert_eq!(counted.len(), book.spine().len(), "{name}: one count a spine item");
        }
    }
}

/// A count asks before each chapter whether to go on (#360): told to stop, it stops there and
/// gives nothing, so a new key or a closed book costs at most the chapter under way.
#[test]
fn a_count_stops_between_chapters() {
    let book = open("links.epub");
    let mut asked = Vec::new();
    let counted = count_pages(
        &mut engine(&book),
        &book,
        &key(390.0, 707.0, Typography::default()),
        |i| {
            asked.push(i);
            i < 2
        },
    );
    assert_eq!(counted, None);
    assert_eq!(asked, [0, 1, 2]);
}
