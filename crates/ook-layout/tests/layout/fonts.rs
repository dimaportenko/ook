//! A book's embedded fonts (#183), over `fixtures/embedded-font.epub`: one OFL face (Pacifico,
//! subset and renamed "Ook Fixture Script", a script that looks nothing like Literata) as
//! IDPF-obfuscated WOFF2, WOFF, Adobe-obfuscated TTF, a TTF with real small caps ("Ook Fixture
//! Caps"), a corrupt file and one under DRM, named by `@font-face` families in its stylesheets.
//! Each test asserts which face draws the chars of a line: the run's font's own family name. The
//! font choice's tests (#205) are at the end.

use crate::support::{self, BookDocument, VIEWPORT, book_engine, face_of, faces_in_line, faces_of_line, fixture};

use ook_core::{FontFamily, Theme, Typography};
use ook_layout::{
    BookEngine, BookFonts, Chapter, ContentDocument, GlyphRun, NoResources, RasterContext, ReaderEngine, Viewport,
    raster,
};
use ook_testkit::{Image, Tolerance, assert_png_golden};

const SCRIPT: &str = "Ook Fixture Script";
const CAPS: &str = "Ook Fixture Caps";
const LITERATA: &str = "Literata";
const PLEX: &str = "IBM Plex Mono";
/// U+04C3 CYRILLIC CAPITAL LETTER KA WITH HOOK: in the fixture face, not in Literata or Plex Mono.
const KA: char = '\u{04c3}';

const CHAPTER_1: &str = "EPUB/text/chapter-1.xhtml";
const CHAPTER_2: &str = "EPUB/text/chapter-2.xhtml";

fn open(href: &str) -> BookDocument {
    BookDocument::open("embedded-font.epub", href)
}

fn lay_out(engine: &mut ReaderEngine, d: &BookDocument) -> Chapter {
    engine
        .paginate(d.document(), &d.book, &Typography::default(), VIEWPORT)
        .expect("the document parses")
}

/// Chapter 1 laid out by an engine made for the book, its fonts registered at open.
fn chapter_1() -> Chapter {
    let d = open(CHAPTER_1);
    lay_out(&mut book_engine(&d.book), &d)
}

/// The faces the line holding `phrase` is drawn in, each once, in order of first use, spaces
/// aside.
fn faces(chapter: &Chapter, phrase: &str) -> Vec<String> {
    distinct(faces_in_line(chapter, phrase))
}

fn distinct(chars: Vec<(char, String)>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (c, face) in chars {
        if !c.is_whitespace() && !out.contains(&face) {
            out.push(face);
        }
    }
    out
}

/// The face `c` is drawn in, in the line holding `phrase`.
fn face_of_char(chapter: &Chapter, phrase: &str, c: char) -> String {
    let faces = faces_in_line(chapter, phrase);
    let (_, face) = faces.iter().find(|(d, _)| *d == c).expect("the line holds the char");
    face.clone()
}

#[test]
fn font_face_family_sets_text() {
    // The family is the stylesheet's name for it, matched as CSS does, whatever case it's
    // written in; the font file's own name isn't one the book declared, so it sets nothing.
    let d = open(CHAPTER_1);
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p style="font-family: 'fixture woff'">Named in another case.</p>
<p style="font-family: 'Ook Fixture Script'">Named by the file.</p>
</body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml,
    };
    let chapter = book_engine(&d.book)
        .paginate(document, &d.book, &Typography::default(), VIEWPORT)
        .unwrap();
    assert_eq!(faces(&chapter, "another case"), [SCRIPT]);
    assert_eq!(faces(&chapter, "by the file"), [LITERATA]);

    // A family's faces are picked by the rules' `font-style` and `font-weight`, and the list is
    // inherited by the text inside: "Fixture Styled" and "Fixture Weighted" have the script face
    // as their regular and the caps face as their italic and their bold.
    let chapter = chapter_1();
    assert_eq!(face_of_char(&chapter, "Upright", 'U'), SCRIPT);
    assert_eq!(face_of_char(&chapter, "Upright", 's'), CAPS, "in <i>");
    assert_eq!(face_of_char(&chapter, "Regular, but", 'R'), SCRIPT);
    assert_eq!(face_of_char(&chapter, "Regular, but", 'h'), CAPS, "in <b>");
    // A span naming a family, in a paragraph that doesn't.
    assert_eq!(face_of_char(&chapter, "a script span", 'I'), LITERATA);
    assert_eq!(face_of_char(&chapter, "a script span", 'p'), SCRIPT);
    // A list item's marker, drawn but not page text, in its item's family.
    let page = &chapter.pages()[0];
    let item = (page.segments.iter())
        .find(|s| page.text[s.text.clone()].contains("numbered item"))
        .unwrap();
    let marker = (page.runs.iter())
        .find(|r| *r.path == *item.path && r.source.is_empty())
        .expect("the item's marker");
    assert_eq!(face_of(marker), SCRIPT);
}

#[test]
fn obfuscated_font_loads() {
    // `.woff2`: IDPF-obfuscated WOFF2, keyed by the package's unique identifier.
    assert_eq!(faces(&chapter_1(), "truth universally"), [SCRIPT]);
}

#[test]
fn adobe_obfuscated_font_loads() {
    // `.adobe`: a TTF obfuscated with Adobe's scheme, keyed by the identifier's UUID, drawn in
    // the font as it was before (the fixture's `drm.ttf` holds those bytes unobfuscated).
    let d = open(CHAPTER_1);
    let chapter = lay_out(&mut book_engine(&d.book), &d);
    assert_eq!(faces(&chapter, "so well fixed"), [SCRIPT]);
    let plain = d.book.resource("EPUB/fonts/drm.ttf").expect("the plain TTF").bytes;
    let page = &chapter.pages()[0];
    let line = (page.segments.iter())
        .find(|s| page.text[s.text.clone()].contains("so well fixed"))
        .unwrap();
    let run = page.runs.iter().find(|r| *r.path == *line.path).unwrap();
    assert!(run.font.data.data() == &plain[..], "de-obfuscated byte for byte");
}

#[test]
fn woff_and_woff2_load() {
    let chapter = chapter_1();
    assert_eq!(faces(&chapter, "little known"), [SCRIPT], "WOFF");
    assert_eq!(faces(&chapter, "Chapter 1"), [SCRIPT], "WOFF2");
}

#[test]
fn failed_font_falls_back() {
    let d = open(CHAPTER_1);
    let mut engine = ReaderEngine::new();
    let loads = engine.register_book_fonts(&BookFonts::of(&d.book), &d.book);
    let chapter = lay_out(&mut engine, &d);
    // A family whose one source doesn't parse falls back to the reading font.
    assert_eq!(faces(&chapter, "Netherfield Park"), [LITERATA]);
    // One whose first sources fail (a `local()`, a corrupt file, a missing one) takes the next.
    assert_eq!(faces(&chapter, "rightful property"), [SCRIPT]);
    let second: Vec<(&str, Option<&str>)> = (loads.iter())
        .filter(|l| l.family == "Fixture Second Source")
        .map(|l| (l.source.as_str(), l.error.as_deref()))
        .collect();
    assert_eq!(
        second,
        [
            ("EPUB/fonts/broken.ttf", Some("doesn't parse as a font")),
            ("EPUB/fonts/missing.ttf", Some("no such file")),
            ("EPUB/fonts/script.woff", None),
        ]
    );
}

#[test]
fn drm_encrypted_font_is_skipped() {
    // `drm.ttf` is a good TTF, listed in encryption.xml under an algorithm only DRM reads.
    let d = open(CHAPTER_1);
    let mut engine = ReaderEngine::new();
    let loads = engine.register_book_fonts(&BookFonts::of(&d.book), &d.book);
    assert_eq!(faces(&lay_out(&mut engine, &d), "had not"), [LITERATA]);
    let drm = loads.iter().find(|l| l.family == "Fixture DRM").unwrap();
    assert!(
        drm.error
            .as_deref()
            .is_some_and(|e| e.contains("only its DRM can read")),
        "{drm:?}"
    );
}

#[test]
fn font_family_list_is_a_fallback_stack_in_its_order() {
    let chapter = chapter_1();
    // `serif, "Fixture WOFF"`: Latin in the reading font, and the char it lacks from the
    // embedded family after it (#155's Hebrew case: `idpf-israelsailing`).
    assert_eq!(face_of_char(&chapter, "no answer", 'a'), LITERATA);
    assert_eq!(face_of_char(&chapter, "no answer", KA), SCRIPT);
    // `"Times New Roman", Times, "Fixture WOFF", serif`: system fonts are skipped, and the
    // embedded family keeps its place before the generic.
    assert_eq!(faces(&chapter, "Mrs. Long has just"), [SCRIPT]);
}

#[test]
fn generic_families_give_reading_font_at_their_place() {
    let chapter = chapter_1();
    // `serif, "Fixture WOFF"` is in `font_family_list_is_a_fallback_stack_in_its_order`, and
    // `sans-serif` (Source Sans 3 since #205) in `publisher_sans_serif_is_source_sans`.
    // `monospace, "Fixture WOFF"`: Plex Mono at its place.
    assert_eq!(face_of_char(&chapter, "no objection", 'o'), PLEX);
    assert_eq!(face_of_char(&chapter, "hearing it", KA), SCRIPT);
    // `ui-monospace` is `monospace` too.
    let d = open(CHAPTER_1);
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p style="font-family: ui-monospace">A system mono.</p></body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml,
    };
    let chapter = book_engine(&d.book)
        .paginate(document, &d.book, &Typography::default(), VIEWPORT)
        .unwrap();
    assert_eq!(faces(&chapter, "system mono"), [PLEX]);
}

#[test]
fn inline_style_font_face_counts_for_its_document_only() {
    // Chapter 2's own `<style>` declares "Fixture Inline"; chapter 1 names it too.
    let (one, two) = (open(CHAPTER_1), open(CHAPTER_2));
    let mut engine = book_engine(&one.book);
    let second = lay_out(&mut engine, &two);
    let first = lay_out(&mut engine, &one);
    assert_eq!(faces(&second, "earliest of those"), [SCRIPT]);
    assert_eq!(
        faces(&first, "young man of large"),
        [LITERATA],
        "after chapter 2 registered it"
    );
}

#[test]
fn fonts_do_not_depend_on_which_chapter_opened_first() {
    let (one, two) = (open(CHAPTER_1), open(CHAPTER_2));
    let mut forwards = book_engine(&one.book);
    let mut backwards = book_engine(&one.book);
    let (one_first, two_second) = (lay_out(&mut forwards, &one), lay_out(&mut forwards, &two));
    let (two_first, one_second) = (lay_out(&mut backwards, &two), lay_out(&mut backwards, &one));
    for (a, b) in [(&one_first, &one_second), (&two_second, &two_first)] {
        let fa: Vec<_> = a.pages()[0]
            .runs
            .iter()
            .map(|r| (face_of(r), r.source.clone()))
            .collect();
        let fb: Vec<_> = b.pages()[0]
            .runs
            .iter()
            .map(|r| (face_of(r), r.source.clone()))
            .collect();
        assert_eq!(fa, fb);
    }
    // "Fixture Late" is declared in a sheet only chapter 2 links: chapter 1 has it either way.
    assert_eq!(faces(&one_first, "you must know"), [SCRIPT]);
}

#[test]
fn manifest_faces_register_at_open() {
    // The faces come from the manifest's stylesheets when the book opens, not from the sheets a
    // chapter links when it's laid out: with no registration, a chapter's own sheet sets none.
    let d = open(CHAPTER_1);
    assert_eq!(
        faces(&lay_out(&mut ReaderEngine::new(), &d), "little known"),
        [LITERATA]
    );
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(&d.book), &d.book);
    let chapter = lay_out(&mut engine, &d);
    assert_eq!(faces(&chapter, "little known"), [SCRIPT]);
    assert_eq!(
        faces(&chapter, "you must know"),
        [SCRIPT],
        "late.css, which chapter 1 doesn't link"
    );
}

#[test]
fn embedded_face_small_caps_real_or_synthesized() {
    let chapter = chapter_1();
    let page = &chapter.pages()[0];
    // Each run of the `k`th line holding "invitation": its face and size.
    let runs = |k: usize| -> Vec<(String, f32)> {
        let mut lines = page
            .segments
            .iter()
            .filter(|s| page.text[s.text.clone()].contains("invitation"));
        let s = lines.nth(k).expect("the line is on page 1");
        (page.runs.iter().filter(|r| *r.path == *s.path))
            .map(|r| (face_of(r), r.size))
            .collect()
    };
    // `font-variant: small-caps` in a face with `smcp`: its own small caps, at full size.
    let real = runs(0);
    assert!(
        real.iter().all(|(face, size)| face == CAPS && *size == 16.0),
        "{real:?}"
    );
    // In a face without (the fixture face, as embedded faces mostly are): capitals at 0.7.
    let synthesized = runs(1);
    assert!(
        synthesized.contains(&(SCRIPT.to_owned(), 16.0 * 0.7)),
        "{synthesized:?}"
    );
    assert!(synthesized.iter().all(|(face, _)| face == SCRIPT), "{synthesized:?}");
}

/// Chapter 1's block tree: each span line names its `font-family` list (#183).
#[test]
fn embedded_font_blocks() {
    let d = open(CHAPTER_1);
    let tree = book_engine(&d.book)
        .blocks(d.document(), &d.book, &Typography::default())
        .unwrap();
    support::snapshot!("embedded_font_blocks", tree.to_string());
}

/// Chapter 1's pages, each line followed by the faces that draw it.
#[test]
fn embedded_font_pages() {
    let chapter = chapter_1();
    let mut out = support::dump_pages(chapter.pages());
    out.push_str("--- faces\n");
    for page in chapter.pages() {
        for s in &page.segments {
            let line: String = page.text[s.text.clone()].chars().take(40).collect();
            let faces = distinct(faces_of_line(page, s));
            out.push_str(&format!("{line:<40} {}\n", faces.join(", ")));
        }
    }
    support::snapshot!("embedded_font_pages", out);
}

/// Chapter 1's page at scale 2 (#183): every line in the script face that should be, the
/// broken, DRM and unnamed families in Literata, the stacks' `Ӄ` in the script face.
#[test]
fn embedded_font_page() {
    let d = open(CHAPTER_1);
    let chapter = lay_out(&mut book_engine(&d.book), &d);
    assert_eq!(chapter.pages().len(), 1, "chapter 1 is one page");
    let r = raster(&chapter.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &d.book);
    let path = "crates/ook-layout/tests/golden/embedded_font_page.png";
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), Tolerance::default());
}

/// A family with only a regular face (the fixture's WOFF) set in bold and in italic: parley asks
/// for faux bold and faux italic, and the raster draws them. The same word three times: the bold
/// one carries more ink, and the italic one leans right (its ink sits further right at the top
/// of the line than at the bottom).
#[test]
fn synthetic_bold_and_italic_are_drawn() {
    let d = open(CHAPTER_1);
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p class="woff">Mummy</p><p class="woff"><b>Mummy</b></p><p class="woff"><i>Mummy</i></p>
</body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml,
    };
    let chapter = book_engine(&d.book)
        .paginate(document, &d.book, &Typography::default(), VIEWPORT)
        .unwrap();
    let page = &chapter.pages()[0];
    let r = raster(page, 2.0, Theme::Day, &mut RasterContext::new(), &d.book);
    // Each line's ink: its total, and how far right its top half's ink sits past its bottom
    // half's, in device pixels.
    let paper = Theme::Day.colors().0[0] as f64;
    let ink = |line: usize| {
        let s = &page.segments[line];
        let first = page.text[..s.text.start].chars().count();
        let n = page.text[s.text.clone()].chars().count();
        let rects = &page.rects[first..first + n];
        let (x0, y0) = rects
            .iter()
            .fold((f32::MAX, f32::MAX), |(x, y), r| (x.min(r[0]), y.min(r[1])));
        let (x1, y1) = (rects.iter()).fold((0f32, 0f32), |(x, y), r| (x.max(r[0] + r[2]), y.max(r[1] + r[3])));
        let (x0, x1) = ((x0 - 8.0) * 2.0, (x1 + 8.0) * 2.0);
        let (y0, y1) = (y0 * 2.0, y1 * 2.0);
        let mid = (y0 + y1) / 2.0;
        let (mut total, mut halves) = (0f64, [(0f64, 0f64); 2]);
        for y in y0 as u32..y1 as u32 {
            for x in x0.max(0.0) as u32..(x1 as u32).min(r.width) {
                // Ink is how far a pixel is from the paper (#318's Day paper isn't white).
                let a = (paper - r.rgba[((y * r.width + x) * 4) as usize] as f64).max(0.0);
                total += a;
                let h = &mut halves[usize::from(y as f32 >= mid)];
                (h.0, h.1) = (h.0 + a * x as f64, h.1 + a);
            }
        }
        (total, halves[0].0 / halves[0].1 - halves[1].0 / halves[1].1)
    };
    let ([regular, bold, italic], faces) = (
        [0, 1, 2].map(ink),
        [0, 1, 2].map(|l| distinct(faces_of_line(page, &page.segments[l]))),
    );
    assert!(faces.iter().all(|f| f == &[SCRIPT]), "{faces:?}");
    assert!(
        bold.0 > regular.0 * 1.15,
        "bold ink {} vs regular {}",
        bold.0,
        regular.0
    );
    assert!(
        italic.1 > regular.1 + 3.0,
        "italic lean {} vs regular {}",
        italic.1,
        regular.1
    );
}

/// The book with extra files and `@font-face` rules added to its stylesheet.
struct Patched<'a> {
    book: &'a ook_core::Publication,
    css: &'static str,
    files: Vec<(&'static str, Vec<u8>)>,
}

impl ook_layout::ResourceResolver for Patched<'_> {
    fn resource(&self, href: &str) -> Option<Vec<u8>> {
        if let Some((_, bytes)) = self.files.iter().find(|(h, _)| *h == href) {
            return Some(bytes.clone());
        }
        let mut bytes = ook_layout::ResourceResolver::resource(self.book, href)?;
        if href == "EPUB/css/book.css" {
            bytes.extend_from_slice(self.css.as_bytes());
        }
        Some(bytes)
    }
}

/// A WOFF 1 file of one table whose header claims `claimed` bytes once inflated, holding a small
/// zlib stream: what a zlib bomb looks like before it's inflated.
fn woff_claiming(claimed: u32) -> Vec<u8> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&vec![0u8; 64 * 1024]).unwrap();
    let data = z.finish().unwrap();
    let be32 = |v: u32| v.to_be_bytes();
    let mut out = Vec::new();
    let total = (44 + 20 + data.len()) as u32;
    out.extend(b"wOFF");
    out.extend(be32(0x0001_0000)); // flavor: TrueType
    out.extend(be32(total));
    out.extend(1u16.to_be_bytes()); // one table
    out.extend(0u16.to_be_bytes());
    out.extend(be32(12 + 16 + claimed)); // totalSfntSize
    out.extend([0, 1, 0, 0]); // version
    out.extend([0u8; 20]); // no metadata, no private data
    out.extend(b"glyf");
    out.extend(be32(64)); // offset
    out.extend(be32(data.len() as u32)); // compLength
    out.extend(be32(claimed)); // origLength
    out.extend(be32(0)); // checksum
    out.extend(data);
    out
}

/// A font source over the size limit is refused unread, and a WOFF whose tables claim more than
/// the limit once inflated (a zlib bomb, 1 GiB here) is refused before anything is inflated: on
/// an iPhone either would take the app past its memory limit, which no `catch_unwind` survives.
/// The book opens, and their families fall back to the reading font.
#[test]
fn oversized_and_bomb_fonts_fall_back() {
    let d = open(CHAPTER_1);
    let resources = Patched {
        book: &d.book,
        css: r#"
@font-face { font-family: "Fixture Bomb"; src: url(../fonts/bomb.woff); }
@font-face { font-family: "Fixture Huge"; src: url(../fonts/huge.ttf); }
"#,
        files: vec![
            ("EPUB/fonts/bomb.woff", woff_claiming(1 << 30)),
            ("EPUB/fonts/huge.ttf", vec![0; 33 * 1024 * 1024]),
        ],
    };
    let mut engine = ReaderEngine::new();
    let loads = engine.register_book_fonts(&BookFonts::of(&d.book), &resources);
    let error = |family: &str| {
        let load = loads.iter().find(|l| l.family == family).expect("its source was tried");
        load.error.clone().unwrap_or_default()
    };
    assert!(
        error("Fixture Bomb").contains("tables claim over 33554432 bytes"),
        "{loads:?}"
    );
    assert!(
        error("Fixture Huge").contains("over the 33554432-byte limit"),
        "{loads:?}"
    );
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p style="font-family: 'Fixture Bomb'">A bomb.</p><p style="font-family: 'Fixture Huge'">A huge one.</p>
</body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml,
    };
    let chapter = engine
        .paginate(document, &resources, &Typography::default(), VIEWPORT)
        .unwrap();
    assert_eq!(faces(&chapter, "A bomb"), [LITERATA]);
    assert_eq!(faces(&chapter, "A huge"), [LITERATA]);
}

/// What's drawn for text but isn't its glyphs carries the text's faux bold too: a list marker
/// (in its item's style) and the hyphen drawn at a hyphenated line's end (in its last char's run).
#[test]
fn faux_bold_carries_to_markers_and_hyphens() {
    let d = open(CHAPTER_1);
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml" lang="en"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<ol class="woff" style="font-weight: bold"><li>Mummy</li></ol>
<p class="woff" style="font-weight: bold; hyphens: auto; text-align: justify">However little known the feelings or views of such a man may be on his first entering a neighbourhood, this truth is so well fixed in the minds of the surrounding families, that he is considered as the rightful property of some one or other of their daughters.</p>
</body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml,
    };
    let narrow = ook_layout::Viewport {
        width: 260.0,
        height: 860.0,
    };
    let chapter = book_engine(&d.book)
        .paginate(document, &d.book, &Typography::default(), narrow)
        .unwrap();
    let page = &chapter.pages()[0];
    let item = &page.segments[0];
    let marker = (page.runs.iter())
        .find(|r| *r.path == *item.path && r.source.is_empty())
        .expect("the item's marker");
    assert_eq!((face_of(marker).as_str(), marker.embolden), (SCRIPT, true));
    let hyphens: Vec<_> = page
        .segments
        .iter()
        .filter_map(|s| support::drawn_hyphen(page, s))
        .collect();
    assert!(!hyphens.is_empty(), "a line ends hyphenated");
    assert!(
        hyphens.iter().all(|h| face_of(h) == SCRIPT && h.embolden),
        "{hyphens:?}"
    );
}

// The font choice (#205, ADR-0002's slice-8 addendum): a bundled face leads every non-monospace
// run, the book's embedded families after it per character; monospace text keeps its Publisher
// stack; under Publisher `sans-serif` is Source Sans 3.

const CHARTER: &str = "Charter";
const SOURCE_SANS: &str = "Source Sans 3";
const FIRA: &str = "Fira Sans";

/// Each chosen face and the family that sets it.
const CHOSEN: [(FontFamily, &str); 4] = [
    (FontFamily::OldStyle, LITERATA),
    (FontFamily::Modern, CHARTER),
    (FontFamily::Sans, SOURCE_SANS),
    (FontFamily::Humanist, FIRA),
];

fn under(font_family: FontFamily) -> Typography {
    Typography {
        font_family,
        ..Typography::default()
    }
}

/// A content document on its own (no book), laid out under `typography`.
fn alone(xhtml: &[u8], typography: &Typography) -> Chapter {
    ReaderEngine::new()
        .paginate(support::doc(xhtml), &NoResources, typography, VIEWPORT)
        .expect("the document parses")
}

/// `xhtml` as a document of the embedded-font book (its stylesheet linked), laid out under
/// `typography` by an engine with the book's fonts registered.
fn in_book(xhtml: &str, typography: &Typography) -> Chapter {
    let d = open(CHAPTER_1);
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml.as_bytes(),
    };
    book_engine(&d.book)
        .paginate(document, &d.book, typography, VIEWPORT)
        .expect("the document parses")
}

/// Chapter 1 of the embedded-font book under `typography`.
fn chapter_1_under(typography: &Typography) -> Chapter {
    let d = open(CHAPTER_1);
    book_engine(&d.book)
        .paginate(d.document(), &d.book, typography, VIEWPORT)
        .expect("the document parses")
}

/// Each source char the chapter's runs draw (by its element and offset), with its face.
fn char_faces(chapter: &Chapter) -> Vec<(String, (String, usize))> {
    (chapter.pages().iter())
        .flat_map(|p| &p.runs)
        .flat_map(|r| {
            r.source
                .clone()
                .map(move |at| (face_of(r), (format!("{:?}", r.path), at)))
        })
        .collect()
}

/// The source chars set in Plex Mono.
fn plex_chars(chapter: &Chapter) -> std::collections::BTreeSet<(String, usize)> {
    (char_faces(chapter).into_iter())
        .filter(|(f, _)| f == PLEX)
        .map(|(_, at)| at)
        .collect()
}

#[test]
fn chosen_face_sets_every_non_monospace_run() {
    // `inline.xhtml`: headings, small caps, figures, sub- and superscripts, right-to-left
    // blocks, and `pre`, `code` and a `monospace` list (Plex Mono, below). Its `.notmono` code
    // names `Georgia, serif`: the chosen face sets it too.
    let xhtml = fixture("inline.xhtml");
    let mono = plex_chars(&alone(&xhtml, &Typography::default()));
    assert!(!mono.is_empty());
    for (choice, face) in CHOSEN {
        let chars = char_faces(&alone(&xhtml, &under(choice)));
        let other: Vec<_> = (chars.iter())
            .filter(|(f, at)| f != face && !(f == PLEX && mono.contains(at)))
            .collect();
        assert!(other.is_empty(), "{choice:?}: chars not in {face}: {other:?}");
        assert!(chars.iter().any(|(f, _)| f == face), "{choice:?}");
    }
    // In a book: a run whose list names an embedded family (`"Times New Roman", Times,
    // "Fixture WOFF", serif`) is set in the chosen face, not the family.
    for (choice, face) in CHOSEN {
        let chapter = chapter_1_under(&under(choice));
        assert_eq!(faces(&chapter, "Mrs. Long has just"), [face], "{choice:?}");
        assert_eq!(faces(&chapter, "truth universally"), [face], "{choice:?}");
    }
}

#[test]
fn embedded_families_follow_a_chosen_face_per_character() {
    // `serif, "Fixture WOFF"`, and `"Fixture Nowhere", sans-serif, "Fixture WOFF"`: Ӄ is in
    // the fixture face, not in Literata or Charter, so under Old style and Modern it comes from
    // the embedded family after the chosen face. Source Sans 3 and Fira Sans have it: the
    // chosen face sets it.
    for (choice, face) in CHOSEN {
        let chapter = chapter_1_under(&under(choice));
        for line in ["no answer", "who has taken"] {
            assert_eq!(face_of_char(&chapter, line, 'a'), face, "{choice:?}: {line}");
            let ka = if matches!(choice, FontFamily::Sans | FontFamily::Humanist) {
                face
            } else {
                SCRIPT
            };
            assert_eq!(face_of_char(&chapter, line, KA), ka, "{choice:?}: {line}");
        }
    }
    // Only the run's own list: a family the book embeds but the run doesn't name never fills in,
    // and Literata does (after it, Plex Mono).
    let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p style="font-family: serif">Not named Ӄ.</p>
<p style="font-family: 'Fixture Nowhere', 'Fixture WOFF', 'Fixture Late', serif">Named twice Ӄ ж ↗.</p>
</body></html>"#;
    let chapter = in_book(xhtml, &under(FontFamily::Modern));
    assert!(
        chapter.missing_glyphs().contains_key(&KA),
        "a missing glyph in the run that doesn't name the family"
    );
    let named = faces_in_line(&chapter, "Named twice");
    let face = |c: char| named.iter().find(|(d, _)| *d == c).unwrap().1.clone();
    assert_eq!(face('N'), CHARTER);
    assert_eq!(face(KA), SCRIPT, "the first embedded family in the list");
    assert_eq!(face('ж'), LITERATA, "Charter and the fixture face lack it");
    assert_eq!(face('↗'), PLEX, "Literata lacks it");
}

#[test]
fn monospace_stays_plex_under_every_choice() {
    // `inline.xhtml`'s `pre`, `code`, `kbd` and `"Courier New", Courier, monospace` span: the
    // same runs in Plex Mono as under Publisher, whatever the choice.
    let xhtml = fixture("inline.xhtml");
    let publisher = plex_chars(&alone(&xhtml, &Typography::default()));
    assert!(publisher.len() >= 40, "{publisher:?}");
    for (choice, _) in CHOSEN {
        assert_eq!(plex_chars(&alone(&xhtml, &under(choice))), publisher, "{choice:?}");
    }
    // A monospace list keeps its whole Publisher stack: `monospace, "Fixture WOFF"` is Plex
    // Mono, then the fixture face for the Ӄ Plex Mono lacks, under every choice.
    for (choice, _) in CHOSEN {
        let chapter = chapter_1_under(&under(choice));
        assert_eq!(face_of_char(&chapter, "no objection", 'o'), PLEX, "{choice:?}");
        assert_eq!(face_of_char(&chapter, "hearing it", KA), SCRIPT, "{choice:?}");
    }
}

#[test]
fn publisher_sans_serif_is_source_sans() {
    // #201's decision 3: under Publisher the generic `sans-serif` (and `system-ui`,
    // `ui-sans-serif`) is Source Sans 3 at its place, as WebKit gave ook-reader the system
    // sans; `serif`, `cursive` and `fantasy` stay Literata.
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
<p style="font-family: sans-serif">A sans line.</p>
<p style="font-family: system-ui">A system line.</p>
<p style="font-family: ui-sans-serif">A ui sans line.</p>
<p style="font-family: Helvetica, Arial, sans-serif">A named sans line.</p>
<p style="font-family: serif">A serif line.</p>
<p style="font-family: cursive">A cursive line.</p>
<p style="font-family: fantasy">A fantasy line.</p>
</body></html>"#;
    let chapter = alone(xhtml, &Typography::default());
    for line in ["A sans line", "A system line", "A ui sans line", "A named sans line"] {
        assert_eq!(faces(&chapter, line), [SOURCE_SANS], "{line}");
    }
    for line in ["A serif line", "A cursive line", "A fantasy line"] {
        assert_eq!(faces(&chapter, line), [LITERATA], "{line}");
    }
    // At its place in a book's list: `"Fixture Nowhere", sans-serif, "Fixture WOFF"` is Source
    // Sans 3, which has Ӄ too, before the embedded family.
    let chapter = chapter_1();
    assert_eq!(faces(&chapter, "who has taken"), [SOURCE_SANS]);
    // And a char it lacks goes on down the list: `sans-serif, "Fixture WOFF"`.
    let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p style="font-family: sans-serif, 'Fixture WOFF'">Sans first ↗.</p>
</body></html>"#;
    let chapter = in_book(xhtml, &Typography::default());
    assert_eq!(face_of_char(&chapter, "Sans first", 'S'), SOURCE_SANS);
}

/// The advance of `0` in `run`'s face, in ems.
fn zero_em(run: &GlyphRun) -> f32 {
    let font = swash::FontRef::from_index(run.font.data.data(), run.font.index as usize).unwrap();
    let glyph = font.charmap().map('0');
    assert_ne!(glyph, 0, "{} has a 0", face_of(run));
    font.glyph_metrics(&[]).advance_width(glyph) / f32::from(font.metrics(&[]).units_per_em)
}

/// The room each side of the column keeps for a hanging hyphen is the body face's hyphen, but
/// never narrower than Literata's (#205): under Publisher with a body in an embedded face whose
/// hyphen is narrower (Charter's bytes, 0.32 em to Literata's 0.35 em), at 250 % and margins
/// ×0.50 the gutter is still Literata's hyphen at the body size and a point.
#[test]
fn hanging_room_is_never_narrower_than_literatas() {
    let d = open(CHAPTER_1);
    let fonts = ook_testkit::workspace_root().join("crates/ook-layout/fonts");
    let charter = std::fs::read(fonts.join("Charter-Regular.ttf")).unwrap();
    let book = Patched {
        book: &d.book,
        css: r#"@font-face { font-family: "Fixture Narrow"; src: url(../fonts/narrow.ttf); }"#,
        files: vec![("EPUB/fonts/narrow.ttf", charter)],
    };
    let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body style="font-family: 'Fixture Narrow', serif"><p style="text-align: left; text-indent: 0">Narrow.</p></body></html>"#;
    let document = ContentDocument {
        href: CHAPTER_1,
        bytes: xhtml.as_bytes(),
    };
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(&d.book), &book);
    let settings = Typography {
        font_size: 250,
        page_margins: 50,
        ..Typography::default()
    };
    let chapter = engine.paginate(document, &book, &settings, VIEWPORT).unwrap();
    assert_eq!(faces(&chapter, "Narrow"), [CHARTER]);
    let literata = std::fs::read(fonts.join("Literata-Regular.ttf")).unwrap();
    let font = swash::FontRef::from_index(&literata, 0).unwrap();
    let hyphen = font.glyph_metrics(&[]).advance_width(font.charmap().map('\u{2010}'))
        / f32::from(font.metrics(&[]).units_per_em);
    let gutter = chapter.pages()[0].rects[0][0];
    let room = hyphen * 40.0 + 1.0;
    assert!((gutter - room).abs() < 0.01, "gutter {gutter}, Literata's room {room}");
}

#[test]
fn line_length_measures_in_the_body_face() {
    // A window wide enough that the line length sets the column: its width is 70 `ch` of the
    // face the body is set in (#18's "`ch` of the resolved body font"), and the column is
    // centred, so a left-aligned line starts at (width − column) / 2.
    let wide = Viewport {
        width: 1600.0,
        height: 860.0,
    };
    let column = |chapter: &Chapter| {
        let page = &chapter.pages()[0];
        wide.width - 2.0 * page.rects[0][0]
    };
    // The face the line's `0` is drawn in (parley's per-char fallback finds the same first face
    // with a `0` as `ch` does), and 70 of its `0`s.
    let expect = |chapter: &Chapter| {
        let (_, face) = faces_in_line(chapter, "Plain text")
            .into_iter()
            .find(|(c, _)| *c == '0')
            .unwrap();
        let run = chapter.pages()[0].runs.iter().find(|r| face_of(r) == face).unwrap();
        (face, 70.0 * 16.0 * zero_em(run))
    };
    let plain = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p style="text-align: left; text-indent: 0">Plain text 0123.</p></body></html>"#;
    let lay = |xhtml: &[u8], t: &Typography| -> Chapter {
        ReaderEngine::new()
            .paginate(support::doc(xhtml), &NoResources, t, wide)
            .unwrap()
    };
    let mut widths = Vec::new();
    for (choice, face) in [(FontFamily::Publisher, LITERATA)].into_iter().chain(CHOSEN) {
        let chapter = lay(plain, &under(choice));
        let (drawn, ch70) = expect(&chapter);
        assert_eq!(drawn, face, "{choice:?}");
        let got = column(&chapter);
        assert!(
            (got - ch70).abs() < 0.01,
            "{choice:?}: column {got}, 70 ch of {face} {ch70}"
        );
        widths.push(got);
    }
    // Each face's `0` differs, so each column does.
    widths.sort_by(f32::total_cmp);
    widths.dedup();
    assert_eq!(widths.len(), 4, "{widths:?}: Old style is Publisher's Literata");
    // Under Publisher, a body set in an embedded family (or the generic `sans-serif`) measures in
    // that face. The fixture's faces have no `0`, so the book here also embeds Charter's bytes
    // as "Fixture Digits"; a body in the script face measures in the next face with a `0`,
    // Literata.
    let d = open(CHAPTER_1);
    let digits =
        std::fs::read(ook_testkit::workspace_root().join("crates/ook-layout/fonts/Charter-Regular.ttf")).unwrap();
    // "Fixture Weights" declares Fira Sans Bold first and Charter as its regular: `ch` is the
    // regular face's.
    let bold = std::fs::read(ook_testkit::workspace_root().join("crates/ook-layout/fonts/FiraSans-Bold.ttf")).unwrap();
    let book = Patched {
        book: &d.book,
        css: r#"@font-face { font-family: "Fixture Digits"; src: url(../fonts/digits.ttf); }
@font-face { font-family: "Fixture Weights"; font-weight: bold; src: url(../fonts/bold.ttf); }
@font-face { font-family: "Fixture Weights"; src: url(../fonts/digits.ttf); }"#,
        files: vec![("EPUB/fonts/digits.ttf", digits), ("EPUB/fonts/bold.ttf", bold)],
    };
    let bodies = [
        ("'Fixture Digits', serif", CHARTER),
        ("'Fixture Weights', serif", CHARTER),
        ("'Fixture WOFF', serif", LITERATA),
        ("sans-serif", SOURCE_SANS),
    ];
    for (body, face) in bodies {
        let xhtml = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body style="font-family: {body}"><p style="text-align: left; text-indent: 0">Plain text 0123.</p></body></html>"#
        );
        let document = ContentDocument {
            href: CHAPTER_1,
            bytes: xhtml.as_bytes(),
        };
        let mut engine = ReaderEngine::new();
        engine.register_book_fonts(&BookFonts::of(&d.book), &book);
        let chapter = engine.paginate(document, &book, &Typography::default(), wide).unwrap();
        let (drawn, ch70) = expect(&chapter);
        assert_eq!(drawn, face, "{body}");
        let got = column(&chapter);
        assert!(
            (got - ch70).abs() < 0.01,
            "{body}: column {got}, 70 ch of {face} {ch70}"
        );
    }
}

#[test]
fn every_bundled_face_has_four_styles() {
    // Regular, italic, bold and bold italic, each its own face, none synthesized.
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
<p>Upright one.</p><p><i>Italic two.</i></p><p><b>Bold three.</b></p><p><b><i>Both four.</i></b></p>
</body></html>"#;
    for (choice, face) in CHOSEN {
        let chapter = alone(xhtml, &under(choice));
        let page = &chapter.pages()[0];
        let mut fonts = Vec::new();
        for line in ["Upright", "Italic", "Bold", "Both"] {
            let s = (page.segments.iter())
                .find(|s| page.text[s.text.clone()].contains(line))
                .unwrap();
            let runs: Vec<&GlyphRun> = page.runs.iter().filter(|r| *r.path == *s.path).collect();
            assert!(!runs.is_empty());
            for r in &runs {
                assert_eq!(face_of(r), face, "{choice:?} {line}");
                assert!(!r.embolden && r.skew.is_none(), "{choice:?} {line}: synthesized");
            }
            fonts.push(runs[0].font.data.id());
        }
        fonts.dedup();
        assert_eq!(fonts.len(), 4, "{choice:?}: four faces");
    }
}

#[test]
fn small_caps_real_or_synthesized_per_face() {
    // `font-variant: small-caps` is the face's own `smcp` where the face that sets the run has
    // it, read per face: Literata's and Fira Sans's every face do, Source Sans 3's uprights do
    // but its italics don't, and Charter has none. Synthesized ones are capitals at 0.7 of the
    // size (#159).
    let xhtml = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
<p style="font-variant: small-caps">Upright caps.</p>
<p style="font-variant: small-caps"><i>Italic caps.</i></p>
<p style="font-variant: small-caps"><b>Bold caps.</b></p>
</body></html>"#;
    let synthesized = |chapter: &Chapter, line: &str| {
        let page = &chapter.pages()[0];
        let s = (page.segments.iter())
            .find(|s| page.text[s.text.clone()].contains(line))
            .unwrap();
        (page.runs.iter())
            .filter(|r| *r.path == *s.path)
            .any(|r| (r.size - 16.0 * 0.7).abs() < 0.001)
    };
    let expected = [
        (FontFamily::OldStyle, [false, false, false]),
        (FontFamily::Modern, [true, true, true]),
        (FontFamily::Sans, [false, true, false]),
        (FontFamily::Humanist, [false, false, false]),
    ];
    for (choice, want) in expected {
        let chapter = alone(xhtml, &under(choice));
        let got = ["Upright", "Italic", "Bold"].map(|l| synthesized(&chapter, l));
        assert_eq!(got, want, "{choice:?}: synthesized upright, italic, bold");
    }
    // An embedded family's faces too, under Publisher: "Fixture Styled" is the script face
    // (no `smcp`) upright and the caps face (with it) italic; "Fixture Weighted" the script face
    // regular and the caps face bold, so its bold italic, with no italic face, is the caps face.
    let xhtml = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="../css/book.css"/></head><body>
<p class="styled" style="font-variant: small-caps">Upright caps.</p>
<p class="styled" style="font-variant: small-caps"><i>Italic caps.</i></p>
<p class="weighted" style="font-variant: small-caps"><b><i>Bold caps.</i></b></p>
</body></html>"#;
    let chapter = in_book(xhtml, &Typography::default());
    let got = ["Upright", "Italic", "Bold"].map(|l| synthesized(&chapter, l));
    assert_eq!(
        got,
        [true, false, false],
        "embedded: synthesized upright, italic, bold italic"
    );
}
