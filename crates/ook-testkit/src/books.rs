//! Small EPUBs built in code, for tests that need a shape no committed fixture has.

use std::io::Write;
use std::sync::OnceLock;

/// The id of [`toc_book`]'s paragraph `i` in its long chapter.
fn para_id(i: usize) -> String {
    format!("p{i}")
}

/// How many paragraphs [`toc_book`]'s long chapter has.
const LONG_PARAS: usize = 16;

/// Where [`toc_book`]'s two fragment entries point in its long chapter: a paragraph a page or more
/// in (at a phone's page, its third), and a span two words into it, on the same line.
pub const TOC_BOOK_FRAGMENTS: [&str; 2] = ["p8", "p8-again"];

/// The ToC entry index of each of [`toc_book`]'s entries, by what it is (#374, "Testing
/// Decisions"; one ToC, in reading order):
pub mod toc_book_entry {
    /// "Opening", spine 0, no fragment: the long chapter's start.
    pub const START: usize = 0;
    /// "The middle", spine 0 at `#p8`: a page or more into the long chapter.
    pub const FRAGMENT: usize = 1;
    /// "Still the middle", spine 0 at `#p8-again`: two words into the same paragraph, on its page.
    pub const SAME_PAGE: usize = 2;
    /// "Nowhere", spine 0 at `#gone`, which no element has: lands on the chapter's start (#17).
    pub const MISSING: usize = 3;
    /// "Second", spine 1, no fragment.
    pub const SECOND: usize = 4;
    /// "Second again": the same target as [`SECOND`].
    pub const DUPLICATE: usize = 5;
    /// "Notes", spine 2, `linear="no"`.
    pub const NOTES: usize = 6;
    /// A title long enough to wrap twice in a 304 pt ToC, spine 3.
    pub const LONG_TITLE: usize = 7;
}

/// The long title of [`toc_book_entry::LONG_TITLE`].
pub const TOC_BOOK_LONG_TITLE: &str =
    "An unusually long chapter title that keeps going well past the width of a narrow table of contents";

/// A paragraph of plain prose, about 420 characters, numbered so each is its own.
fn prose(i: usize) -> String {
    format!(
        "Paragraph <span id=\"p{i}-again\">{i}.</span> The lamp on the desk threw a narrow circle of light across the open pages, \
         and the room beyond it stayed dark and still. Somewhere below, a door closed, and the old \
         house settled into the quiet of the late evening. She turned another page and read on, \
         following the long sentences down the column as they wound their way toward the end of \
         the chapter, one careful line after another."
    )
}

fn document(title: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body>{body}</body></html>"#
    )
}

/// The ToC test book (#374, "Testing Decisions"; a few KB, CC0: written for the tests): four
/// content documents.
///
/// - spine 0, `long.xhtml`: [`LONG_PARAS`] paragraphs (`id="p0"`…), several pages at a phone's
///   page; ToC entries at its start, at [`TOC_BOOK_FRAGMENTS`] (two paragraphs on one page, a
///   page or more in) and at a fragment no element has;
/// - spine 1, `second.xhtml`: two entries with the same target;
/// - spine 2, `notes.xhtml`, `linear="no"`, with an entry;
/// - spine 3, `last.xhtml`: an entry titled [`TOC_BOOK_LONG_TITLE`].
///
/// Entry indices are in [`toc_book_entry`]. An EPUB 2 with an NCX, stored uncompressed.
pub fn toc_book() -> &'static [u8] {
    static BOOK: OnceLock<Vec<u8>> = OnceLock::new();
    BOOK.get_or_init(|| build_toc_book(Shape::Plain))
}

/// [`toc_book`] with a fifth content document, spine 4, `broken.xhtml`, that isn't a document at
/// all (it fails to parse, so the book shows its one "couldn't be shown" page), and two more
/// entries naming it: one with no fragment and one at `#somewhere`. For the layout tests of a
/// failed chapter's entries (#376); entries 8 and 9.
pub fn toc_book_with_a_broken_chapter() -> &'static [u8] {
    static BOOK: OnceLock<Vec<u8>> = OnceLock::new();
    BOOK.get_or_init(|| build_toc_book(Shape::Broken))
}

/// [`toc_book`] with [`TOC_BOOK_DEEP`] entries nested under [`toc_book_entry::LONG_TITLE`] (#377):
/// one a level, down to the fifth level (depth 4, the ToC's indent cap), the last with the long
/// title again. Their indices follow [`toc_book_entry::LONG_TITLE`].
pub fn toc_book_deep() -> &'static [u8] {
    static BOOK: OnceLock<Vec<u8>> = OnceLock::new();
    BOOK.get_or_init(|| build_toc_book(Shape::Deep))
}

/// How many entries [`toc_book_deep`] nests under [`toc_book_entry::LONG_TITLE`].
pub const TOC_BOOK_DEEP: usize = 4;

/// Which of the ToC test books to build.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// [`toc_book`].
    Plain,
    /// [`toc_book_deep`].
    Deep,
    /// [`toc_book_with_a_broken_chapter`].
    Broken,
}

fn build_toc_book(shape: Shape) -> Vec<u8> {
    let broken = shape == Shape::Broken;
    let long: String = (0..LONG_PARAS)
        .map(|i| format!(r#"<p id="{}">{}</p>"#, para_id(i), prose(i)))
        .collect();
    let long = document("Opening", &format!("<h1>Opening</h1>{long}"));
    let second = document("Second", "<h1>Second</h1><p>A short chapter of its own.</p>");
    let notes = document("Notes", "<h1>Notes</h1><p>Notes outside the reading order.</p>");
    let last = document("Last", "<h1>Last</h1><p>The last chapter, with a long title.</p>");
    let [a, b] = TOC_BOOK_FRAGMENTS;
    let mut entries = vec![
        ("Opening", "long.xhtml".to_owned()),
        ("The middle", format!("long.xhtml#{a}")),
        ("Still the middle", format!("long.xhtml#{b}")),
        ("Nowhere", "long.xhtml#gone".to_owned()),
        ("Second", "second.xhtml".to_owned()),
        ("Second again", "second.xhtml".to_owned()),
        ("Notes", "notes.xhtml".to_owned()),
        (TOC_BOOK_LONG_TITLE, "last.xhtml".to_owned()),
    ];
    if broken {
        entries.push(("Broken", "broken.xhtml".to_owned()));
        entries.push(("Broken, somewhere", "broken.xhtml#somewhere".to_owned()));
    }
    let point = |i: usize, label: &str, src: &str, inside: &str| {
        format!(
            r#"<navPoint id="n{i}" playOrder="{}"><navLabel><text>{label}</text></navLabel><content src="{src}"/>{inside}</navPoint>"#,
            i + 1
        )
    };
    // The long title's descendants, innermost first: the deepest has the long title again.
    let tail = toc_book_entry::LONG_TITLE;
    let nested = if shape == Shape::Deep {
        (1..=TOC_BOOK_DEEP).rev().fold(String::new(), |inside, level| {
            let label = if level == TOC_BOOK_DEEP {
                TOC_BOOK_LONG_TITLE.to_owned()
            } else {
                format!("Level {level}")
            };
            point(tail + level, &label, "last.xhtml", &inside)
        })
    } else {
        String::new()
    };
    let points: String = entries
        .iter()
        .enumerate()
        .map(|(i, (label, src))| point(i, label, src, if i == tail { &nested } else { "" }))
        .collect();
    let ncx = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="toc-book"/></head><docTitle><text>ToC book</text></docTitle><navMap>{points}</navMap></ncx>"#
    );
    let opf = r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">toc-book</dc:identifier><dc:title>ToC book</dc:title><dc:language>en</dc:language></metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="long" href="long.xhtml" media-type="application/xhtml+xml"/><item id="second" href="second.xhtml" media-type="application/xhtml+xml"/><item id="notes" href="notes.xhtml" media-type="application/xhtml+xml"/><item id="last" href="last.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="long"/><itemref idref="second"/><itemref idref="notes" linear="no"/><itemref idref="last"/>BROKEN_ITEMREF</spine></package>"#
        .replace(
            "BROKEN_ITEMREF",
            if broken { r#"<itemref idref="broken"/>"# } else { "" },
        )
        .replace(
            "</manifest>",
            if broken {
                r#"<item id="broken" href="broken.xhtml" media-type="application/xhtml+xml"/></manifest>"#
            } else {
                "</manifest>"
            },
        );
    let mut files = vec![
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        ("content.opf", opf),
        ("toc.ncx", ncx),
        ("long.xhtml", long),
        ("second.xhtml", second),
        ("notes.xhtml", notes),
        ("last.xhtml", last),
    ];
    if broken {
        files.push(("broken.xhtml", "this is not a document <<<".to_owned()));
    }
    zipped(&files)
}

/// A one-chapter EPUB 2 for the language tests (slice 16, #387; CC0: written for the tests): its
/// OPF names each of `dc_languages` in order (none gives no `dc:language`), and its one content
/// document has `html_attrs` on `<html>` (`xml:lang="en"`) and `body` inside `<body>`.
pub fn language_book(dc_languages: &[&str], html_attrs: &str, body: &str) -> Vec<u8> {
    let languages: String = dc_languages
        .iter()
        .map(|l| format!("<dc:language>{l}</dc:language>"))
        .collect();
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">language-book</dc:identifier><dc:title>Language book</dc:title>{languages}</metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="c"/></spine></package>"#
    );
    let ncx = r#"<?xml version="1.0" encoding="utf-8"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="language-book"/></head><docTitle><text>Language book</text></docTitle><navMap><navPoint id="n0" playOrder="1"><navLabel><text>One</text></navLabel><content src="c.xhtml"/></navPoint></navMap></ncx>"#;
    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" {html_attrs}><head><title>One</title></head><body>{body}</body></html>"#
    );
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        ("content.opf", opf),
        ("toc.ncx", ncx.to_owned()),
        ("c.xhtml", chapter),
    ];
    zipped(&files)
}

/// An EPUB holding `files` (zip path and content), stored uncompressed.
fn zipped(files: &[(&str, String)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).expect("a zip entry");
    zip.write_all(b"application/epub+zip").expect("written");
    for (name, body) in files {
        zip.start_file(name, stored).expect("a zip entry");
        zip.write_all(body.as_bytes()).expect("written");
    }
    zip.finish().expect("the zip finishes").into_inner()
}

/// A small EPUB of a shape the caller gives (#427): the tests of books nested too deeply build
/// theirs with it, so no such book is ever a file.
#[derive(Clone, Debug, Default)]
pub struct SmallBook {
    /// Put into the OPF's `<metadata>`, after its title and language.
    pub metadata: String,
    /// The `navPoint`s of its NCX.
    pub nav_points: String,
    /// The `<nav>`s of its EPUB 3 navigation document; blank has none.
    pub navs: String,
    /// Each content document's `<body>`: `c0.xhtml`, `c1.xhtml`, …
    pub chapters: Vec<String>,
    /// Its cover, an SVG (`cover.svg`); blank has none.
    pub cover: String,
    /// Text of its OPF and its NCX, and what's there instead: for one written unusually.
    pub instead: Vec<(&'static str, &'static str)>,
}

impl SmallBook {
    /// The EPUB's bytes.
    pub fn build(&self) -> Vec<u8> {
        let (mut items, mut spine, mut files) = (String::new(), String::new(), Vec::new());
        let names: Vec<String> = (0..self.chapters.len()).map(|i| format!("c{i}.xhtml")).collect();
        for (i, body) in self.chapters.iter().enumerate() {
            let name = &names[i];
            items += &format!(r#"<item id="c{i}" href="{name}" media-type="application/xhtml+xml"/>"#);
            spine += &format!(r#"<itemref idref="c{i}"/>"#);
            files.push((name.as_str(), document("Chapter", body)));
        }
        let mut meta = String::new();
        if !self.cover.is_empty() {
            meta += r#"<meta name="cover" content="cover"/>"#;
            items += r#"<item id="cover" href="cover.svg" media-type="image/svg+xml" properties="cover-image"/>"#;
            files.push(("cover.svg", self.cover.clone()));
        }
        if !self.navs.is_empty() {
            items += r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#;
            let nav = document("Contents", &self.navs);
            files.push((
                "nav.xhtml",
                nav.replace("<html ", r#"<html xmlns:epub="http://www.idpf.org/2007/ops" "#),
            ));
        }
        let (metadata, points) = (&self.metadata, &self.nav_points);
        files.push((
            "content.opf",
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">small-book</dc:identifier><dc:title id="title">Small book</dc:title><dc:language>en</dc:language>{meta}{metadata}</metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>{items}</manifest><spine toc="ncx">{spine}</spine></package>"#
            ),
        ));
        files.push((
            "toc.ncx",
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="small-book"/></head><docTitle><text>Small book</text></docTitle><navMap>{points}</navMap></ncx>"#
            ),
        ));
        files.push((
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ));
        for (name, text) in &mut files {
            if matches!(*name, "content.opf" | "toc.ncx") {
                for (was, now) in &self.instead {
                    *text = text.replacen(was, now, 1);
                }
            }
        }
        zipped(&files)
    }
}

/// `depth` elements one inside another (`open` and `close` are their tags) around `inside`.
pub fn nested(open: &str, close: &str, depth: usize, inside: &str) -> String {
    format!("{}{inside}{}", open.repeat(depth), close.repeat(depth))
}
