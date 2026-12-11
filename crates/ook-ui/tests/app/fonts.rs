//! A book's embedded fonts in the book view (#183): the worker registers them when the book
//! opens, before its first layout, so the first page drawn is already in the book's faces.
//! Outcomes are read where the platform gets them: the page's pixels as drawn.

use ook_core::{Publication, ReadingSettings, Theme};
use ook_layout::{
    BookEngine, BookFonts, ContentDocument, RasterContext, ReaderEngine, StylesheetCache, Viewport, raster,
};
use ook_ui::testing::{self, settle};
use ook_ui::{Services, Status};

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

/// An EPUB of one chapter, `a.xhtml` (which links `book.css`), and `files` beside it.
fn epub(identifier: &str, files: Vec<(&str, Vec<u8>)>) -> &'static [u8] {
    use std::io::Write;
    let manifest: String = (files.iter())
        .enumerate()
        .map(|(i, (href, _))| {
            let kind = if href.ends_with(".xhtml") {
                "application/xhtml+xml"
            } else if href.ends_with(".css") {
                "text/css"
            } else {
                "font/ttf"
            };
            format!(r#"<item id="i{i}" href="{href}" media-type="{kind}"/>"#)
        })
        .collect();
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">{identifier}</dc:identifier><dc:title>{identifier}</dc:title><dc:language>en</dc:language></metadata><manifest>{manifest}</manifest><spine><itemref idref="i0"/></spine></package>"#
    );
    let container = br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let mut all = vec![
        ("META-INF/container.xml", container.to_vec()),
        ("content.opf", opf.into_bytes()),
    ];
    all.extend(files);
    for (name, body) in all {
        zip.start_file(name, stored).unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap().into_inner().leak()
}

/// A chapter, `a.xhtml`, of `body` under `book.css`.
fn chapter(body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><link rel="stylesheet" href="book.css"/></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// A book of one chapter with two `@font-face` families: one whose font panics its loader (a
/// test-only trailer, `ook_layout::PANICS_THE_FONT_LOADER`), and one in the fixture's WOFF.
fn book_with_a_panicking_font() -> &'static [u8] {
    let fixture = Publication::open(ook_testkit::fixture("embedded-font.epub")).expect("the fixture opens");
    let woff = fixture.resource("EPUB/fonts/script.woff").expect("the WOFF").bytes;
    let panics = [
        b"\x00\x01\x00\x00".to_vec(),
        ook_layout::PANICS_THE_FONT_LOADER.to_vec(),
    ]
    .concat();
    let css = "@font-face { font-family: Panics; src: url(panics.ttf) } @font-face { font-family: Good; src: url(script.woff) } .p { font-family: Panics } .g { font-family: Good }";
    epub(
        "panicking-font",
        vec![
            (
                "a.xhtml",
                chapter(r#"<p class="p">In the reading font.</p><p class="g">In the script face.</p>"#),
            ),
            ("book.css", css.as_bytes().to_vec()),
            ("panics.ttf", panics),
            ("script.woff", woff),
        ],
    )
}

/// One font's loader panicking (#183) costs that source only: the book opens and stays Ready, its
/// family falls back to the reading font, and the book's other family, registered after it,
/// still sets its text. Each source loads under its own `catch_unwind`.
#[test]
fn panicking_font_falls_back_and_the_book_opens() {
    let bytes = book_with_a_panicking_font();
    let mut rt = testing::headless(Services::compiled_in(bytes), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    assert!(matches!(book.status(), Status::Ready), "{:?}", book.status());
    let current = book.current();
    let pixels = rt
        .capture_subtree_pixels(&format!("page-{current}"))
        .expect("the page draws");
    let (_, _, drawn) = pixels.to_rgba().expect("CPU pixels");

    let book = StylesheetCache::new(Publication::from_bytes(bytes).expect("it opens"));
    let mut engine = ReaderEngine::new();
    let loads = engine.register_book_fonts(&BookFonts::of(&book), &book);
    let errors: Vec<_> = loads.iter().map(|l| (l.family.as_str(), l.error.is_some())).collect();
    assert_eq!(errors, [("Panics", true), ("Good", false)]);
    let page = &rt.state.book().unwrap().pages()[current];
    let viewport = Viewport {
        width: page.width,
        height: page.height,
    };
    let bytes = book.content_document(0).unwrap();
    let document = ContentDocument {
        href: "a.xhtml",
        bytes: &bytes,
    };
    let chapter = engine
        .paginate(document, &book, &ReadingSettings::default(), viewport)
        .unwrap();
    let expected = raster(&chapter.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &book).rgba;
    assert!(drawn == expected, "the page is drawn with the good family registered");
    let bare = ReaderEngine::new()
        .paginate(document, &book, &ReadingSettings::default(), viewport)
        .unwrap();
    let without = raster(&bare.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &book).rgba;
    assert!(drawn != without, "and the good family sets its paragraph");
}

/// `bytes`' first chapter drawn at `viewport` and scale 2 by an engine made for it, which has
/// registered another book's fonts first when `fonts` is given (what a shared engine would do).
fn drawn_by(bytes: &'static [u8], viewport: Viewport, fonts: Option<&StylesheetCache<Publication>>) -> Vec<u8> {
    let book = StylesheetCache::new(Publication::from_bytes(bytes).expect("it opens"));
    let mut engine = ReaderEngine::new();
    if let Some(other) = fonts {
        engine.register_book_fonts(&BookFonts::of(other), other);
    }
    engine.register_book_fonts(&BookFonts::of(&book), &book);
    let chapter_bytes = book.content_document(0).unwrap();
    let document = ContentDocument {
        href: "a.xhtml",
        bytes: &chapter_bytes,
    };
    let chapter = engine
        .paginate(document, &book, &ReadingSettings::default(), viewport)
        .unwrap();
    raster(&chapter.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &book).rgba
}

/// A finger tap, then the worker's work settled.
fn tap(rt: &mut rune::Runtime<ook_ui::State>, key: &str) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen"));
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, rune::TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

/// Two books opened one after the other in one session (#183): the second names the first's
/// family ("Fixture WOFF") but doesn't embed it, and its page is drawn in the reading font, as by
/// an engine made for it alone, not as by one that still holds the first book's faces. Each
/// book's fonts live in its own engine, which ends with it.
#[test]
fn a_second_book_never_sees_the_first_books_fonts() {
    let library = testing::TestLibrary::new();
    let first_bytes = std::fs::read(ook_testkit::fixture("embedded-font.epub")).expect("the fixture");
    let first = library.seed("fonts", &first_bytes);
    let second_bytes = epub(
        "names-a-family",
        vec![
            ("a.xhtml", chapter("<p>Named, but not embedded here.</p>")),
            ("book.css", br#"p { font-family: "Fixture WOFF", serif }"#.to_vec()),
        ],
    );
    let second = library.seed("plain", second_bytes);
    let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    tap(&mut rt, &format!("cover-{first}"));
    assert!(rt.state.book().is_some(), "the first book opened");
    tap(&mut rt, "book");
    tap(&mut rt, "chrome-close");
    assert!(rt.state.book().is_none(), "Close left the book open");
    tap(&mut rt, &format!("cover-{second}"));
    let book = rt.state.book().expect("the second book opened");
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

    let first_book = StylesheetCache::new(Publication::open(ook_testkit::fixture("embedded-font.epub")).unwrap());
    assert!(
        drawn == drawn_by(second_bytes, viewport, None),
        "drawn as by its own engine"
    );
    assert!(
        drawn != drawn_by(second_bytes, viewport, Some(&first_book)),
        "not in the first book's face"
    );
}
