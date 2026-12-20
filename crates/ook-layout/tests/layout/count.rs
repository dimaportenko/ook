//! The book's page count (#360, ADR-0008): the counter's path, a second engine of its own, gives
//! the pages the book view's worker lays out under the same key.

use ook_core::{FontFamily, LinkTarget, Publication, Typography};
use ook_layout::{
    BookFonts, Chapter, ContentDocument, LayoutKey, ReaderEngine, StylesheetCache, Viewport, count_pages,
};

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

/// The ToC's targets, in entry order, as the book view gives them to its counter.
fn toc(book: &StylesheetCache<Publication>) -> Vec<LinkTarget> {
    book.toc().iter().map(|e| e.target.clone()).collect()
}

fn engine(book: &StylesheetCache<Publication>) -> ReaderEngine {
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(book), book);
    engine
}

/// Chapter `i` laid out the worker's way (`book.rs`): styled once and kept, restyled under
/// `before` (a resize, a typography change) and then under `key`, in `engine`.
fn worker_chapter(
    engine: &mut ReaderEngine,
    book: &StylesheetCache<Publication>,
    i: usize,
    before: &LayoutKey,
    key: &LayoutKey,
) -> Chapter {
    let bytes = book.content_document(i).unwrap_or_default();
    let document = ContentDocument {
        href: &book.spine()[i],
        bytes: &bytes,
    };
    let mut styled = engine.style_or_failed(document, book);
    engine.restyle(&mut styled, &before.typography, before.viewport);
    engine.restyle(&mut styled, &key.typography, key.viewport)
}

/// The worker's way (`book.rs`): each chapter styled once and kept, restyled under one key and
/// then another (a resize, a typography change), in its own engine, with the chapter laid out
/// before it in that engine's history.
fn laid_out(book: &StylesheetCache<Publication>, before: &LayoutKey, key: &LayoutKey) -> Vec<u32> {
    let mut engine = engine(book);
    (0..book.spine().len())
        .map(|i| worker_chapter(&mut engine, book, i, before, key).pages().len() as u32)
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
            let counted = count_pages(&mut engine(&book), &book, key, &[], |_| true)
                .expect("not cancelled")
                .pages;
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
        &[],
        |i| {
            asked.push(i);
            i < 2
        },
    );
    assert_eq!(counted, None);
    assert_eq!(asked, [0, 1, 2]);
}

/// Each ToC entry's page in its chapter, as the counter records it, is where the navigator's jump
/// to it lands (#374 §1): the shared rule ([`Chapter::target_page`]) on the chapter the worker lays
/// out (styled once, restyled under the other viewport, then the key), over the ToC test book (a
/// fragment a page or more in, a second on the same page, a missing one, a duplicate, a
/// `linear="no"` document) at a phone's page and a Mac window's. So the number the ToC shows is
/// where a tap lands. Real books are `just corpus`'s (`corpus_count_matches_the_worker`, #376):
/// pg1661 here cost the loop 0.35 s for no shape the test book lacks.
#[test]
fn a_toc_target_s_page_is_where_its_jump_lands() {
    use ook_testkit::toc_book_entry as entry;
    let keys = [
        key(390.0, 707.0, Typography::default()),
        key(1280.0, 760.0, Typography::default()),
    ];
    let book = StylesheetCache::new(Publication::from_bytes(ook_testkit::toc_book()).expect("the test book opens"));
    let targets = toc(&book);
    // The worker's way at each key, from one styling of a chapter: restyled at the Mac's, the
    // phone's (after the Mac's), then the Mac's again (after the phone's).
    let mut worker = engine(&book);
    let mut chapters: Vec<Option<Vec<Chapter>>> = vec![None; book.spine().len()];
    for target in &targets {
        chapters[target.spine_index].get_or_insert_with(|| {
            let i = target.spine_index;
            let bytes = book.content_document(i).unwrap_or_default();
            let document = ContentDocument {
                href: &book.spine()[i],
                bytes: &bytes,
            };
            let mut styled = worker.style_or_failed(document, &book);
            worker.restyle(&mut styled, &keys[1].typography, keys[1].viewport);
            (keys.iter())
                .map(|key| worker.restyle(&mut styled, &key.typography, key.viewport))
                .collect()
        });
    }
    for (k, key) in keys.iter().enumerate() {
        let count = count_pages(&mut engine(&book), &book, key, &targets, |_| true).expect("not cancelled");
        assert_eq!(count.toc.len(), targets.len(), "one page an entry");
        for (i, target) in targets.iter().enumerate() {
            let chapter = &chapters[target.spine_index].as_ref().expect("laid out above")[k];
            assert_eq!(
                count.toc[i] as usize,
                chapter.target_page(target.fragment.as_deref()),
                "at {:?}: entry {i} ({target:?})",
                key.viewport
            );
        }
        if k == 0 {
            // The book has the shapes the test is for: a fragment a page or more in, a second on
            // its page, a missing one at the chapter's start, and a duplicate.
            assert!(count.toc[entry::FRAGMENT] >= 1, "{count:?}");
            assert_eq!(count.toc[entry::SAME_PAGE], count.toc[entry::FRAGMENT]);
            assert_eq!(count.toc[entry::MISSING], 0);
            assert_eq!(count.toc[entry::DUPLICATE], count.toc[entry::SECOND]);
        }
    }
}

/// A chapter that fails to parse is the one "couldn't be shown" page in the count (#374 §2), and
/// its entries, with a fragment or without, show that page: the count records 0 for each, which is
/// where a tap lands on it (the page saying so), and the chapter's neighbours count as before.
#[test]
fn a_failed_chapter_s_entries_show_its_one_page() {
    let book = StylesheetCache::new(
        Publication::from_bytes(ook_testkit::toc_book_with_a_broken_chapter()).expect("the test book opens"),
    );
    let targets = toc(&book);
    assert_eq!(targets.len(), 10);
    let other = key(1280.0, 760.0, Typography::default());
    let key = key(390.0, 707.0, Typography::default());
    let count = count_pages(&mut engine(&book), &book, &key, &targets, |_| true).expect("not cancelled");
    assert_eq!(count.pages.len(), 5);
    assert_eq!(count.pages[4], 1, "the failed chapter is one page: {count:?}");
    assert_eq!(&count.toc[8..], [0, 0], "its entries land on that page");
    // The jump lands where the count says, on the chapter the worker lays out: styled, restyled
    // under the other viewport first, then the key. And it really is the failure page.
    let chapter = worker_chapter(&mut engine(&book), &book, 4, &other, &key);
    assert_eq!(chapter.pages().len(), 1);
    let bytes = book.content_document(4).unwrap_or_default();
    let document = ContentDocument {
        href: &book.spine()[4],
        bytes: &bytes,
    };
    assert!(
        engine(&book).style(document, &book).is_err(),
        "broken.xhtml parses: this isn't a failed chapter"
    );
    assert_eq!(chapter.target_page(Some("somewhere")), 0);
    assert_eq!(chapter.target_page(None), 0);
}
