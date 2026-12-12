//! Missing glyphs (#185, #175): a char the book's font lacks is drawn from the bundled faces
//! when they have it (Literata, then IBM Plex Mono; Plex first for `monospace`); a char no face
//! has is a **missing glyph** and draws a placeholder, `�`, not the face's blank `.notdef` box,
//! so the reader notices (the user's decision on #180); invisible formatting chars draw nothing.

use crate::support::{self, BookDocument, VIEWPORT, chapter, face_of, faces_in_line};

use ook_core::{ReadingSettings, Theme};
use ook_layout::{BookEngine, Chapter, Glyph, NoResources, Page, RasterContext, ReaderEngine, raster};
use ook_testkit::{Image, Tolerance, assert_png_golden};

const LITERATA: &str = "Literata";
const PLEX: &str = "IBM Plex Mono";
/// U+21A9 LEFTWARDS ARROW WITH HOOK: Standard Ebooks' back-link (#175). In Plex Mono, not in
/// Literata.
const ARROW: char = '\u{21a9}';
/// U+25A1 WHITE SQUARE: in Literata, not in Plex Mono.
const SQUARE: char = '\u{25a1}';
/// U+05D0 HEBREW LETTER ALEF: in no bundled face.
const ALEF: char = '\u{05d0}';
/// U+FE0E VARIATION SELECTOR-15 (text presentation), and -16 (emoji).
const VS15: char = '\u{fe0e}';
const VS16: char = '\u{fe0f}';
const ZWJ: char = '\u{200d}';
const BOM: char = '\u{feff}';
/// What the placeholder is: Plex Mono's U+FFFD.
const PLACEHOLDER: char = '\u{fffd}';

fn page_of(body: &str) -> Chapter {
    let doc = format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>{body}</body></html>"#);
    chapter(doc.as_bytes(), VIEWPORT)
}

/// The face `c` is drawn in, in the line holding `phrase`.
fn face_of_char(chapter: &Chapter, phrase: &str, c: char) -> String {
    let faces = faces_in_line(chapter, phrase);
    let (_, face) = faces.iter().find(|(d, _)| *d == c).expect("the line holds the char");
    face.clone()
}

/// Every glyph drawn on `page`, with its face.
fn glyphs(page: &Page) -> Vec<(String, Glyph)> {
    (page.runs.iter())
        .flat_map(|r| r.glyphs.iter().map(move |g| (face_of(r), *g)))
        .collect()
}

/// The glyph id `c` has in the bundled face `face` draws.
fn glyph_id(page: &Page, face: &str, c: char) -> u32 {
    let run = (page.runs.iter())
        .find(|r| face_of(r) == face)
        .expect("a run in the face");
    let font = swash::FontRef::from_index(run.font.data.data(), run.font.index as usize).unwrap();
    font.charmap().map(c).into()
}

/// The box of the `n`th `c` in the page's text.
fn rect_of(page: &Page, c: char, n: usize) -> [f32; 4] {
    let i = (page.text.chars().enumerate())
        .filter(|(_, d)| *d == c)
        .nth(n)
        .map(|(i, _)| i)
        .expect("the page holds the char");
    page.rects[i]
}

/// A char the reading font lacks comes from the first bundled face that has it, after the
/// book's families: `↩` from Plex Mono in body text; in `monospace` text, whose stack is Plex
/// Mono first, `□` (which Plex lacks) from Literata after it.
#[test]
fn missing_char_falls_back_to_bundled_face() {
    let chapter = page_of(&format!("<p>back{ARROW}link</p><p><code>box{SQUARE}code</code></p>"));
    assert_eq!(face_of_char(&chapter, "back", 'b'), LITERATA);
    assert_eq!(face_of_char(&chapter, "back", ARROW), PLEX);
    assert_eq!(face_of_char(&chapter, "box", 'b'), PLEX);
    assert_eq!(face_of_char(&chapter, "box", SQUARE), LITERATA);
    let page = &chapter.pages()[0];
    assert!(page.missing.is_empty(), "nothing is missing: {:?}", page.missing);
    assert!(glyphs(page).iter().all(|(_, g)| g.id != 0), "no `.notdef` drawn");
}

/// Variation selectors, a joiner and a BOM draw nothing: no `.notdef`, no placeholder, no
/// advance (the line is as wide as it is without them); they stay in the page text (so in copies
/// and anchors). A selector after a missing char isn't missing itself.
#[test]
fn variation_selector_never_draws() {
    let with = format!("a{ARROW}{VS15}b i{VS16}j k{BOM}l x{ALEF}{VS16}y c{ZWJ}d");
    let without = format!("a{ARROW}b ij kl x{ALEF}y c{ZWJ}d");
    let chapter = page_of(&format!("<p>{with}</p><p>{without}</p>"));
    let page = &chapter.pages()[0];
    let lines: Vec<&str> = page.lines().collect();
    assert_eq!(lines, [with.as_str(), without.as_str()], "the page text keeps them");
    // The same width up to the joiner. (The joiner draws nothing either, but parley sets the
    // char before it in the first face that has both, Plex Mono: `c` changes face.)
    let right = |n: usize| {
        let r = rect_of(page, 'y', n);
        r[0] + r[2]
    };
    assert!(
        (right(0) - right(1)).abs() < 0.01,
        "no advance: {} vs {}",
        right(0),
        right(1)
    );
    assert!(glyphs(page).iter().all(|(_, g)| g.id != 0), "no `.notdef` drawn");
    // The alefs are the one missing char, and the selector isn't listed with the first.
    assert_eq!(page.missing, [ALEF, ALEF]);
    let placeholders = (glyphs(page).into_iter())
        .filter(|(face, g)| face == PLEX && g.id == glyph_id(page, PLEX, PLACEHOLDER))
        .count();
    assert_eq!(placeholders, 2, "one placeholder for each alef, none for a selector");
}

/// A char no face has draws Plex Mono's `�` at the text's size, centred in the char's box,
/// instead of the face's blank `.notdef` box; the box keeps its width (lines don't move), the
/// char stays in the page text, and the chapter counts it. Pixels: it isn't a box (the control,
/// the same page with the `.notdef` put back, is one), and it looks as the golden does.
#[test]
fn missing_char_draws_a_placeholder() {
    let chapter = page_of(&format!("<p>an {ALEF} and {ALEF}{ALEF} here</p>"));
    let page = &chapter.pages()[0];
    assert_eq!(
        page.lines().next(),
        Some(format!("an {ALEF} and {ALEF}{ALEF} here").as_str())
    );
    assert_eq!(page.missing, [ALEF; 3]);
    assert_eq!(chapter.missing_glyphs().into_iter().collect::<Vec<_>>(), [(ALEF, 3)]);
    assert!(glyphs(page).iter().all(|(_, g)| g.id != 0), "no `.notdef` drawn");

    let id = glyph_id(page, PLEX, PLACEHOLDER);
    let placeholders: Vec<Glyph> = (glyphs(page).into_iter())
        .filter(|(face, g)| face == PLEX && g.id == id)
        .map(|(_, g)| g)
        .collect();
    assert_eq!(placeholders.len(), 3);
    let run = (page.runs.iter())
        .find(|r| r.glyphs.iter().any(|g| g.id == id))
        .unwrap();
    assert_eq!(run.size, 16.0, "at the text's size");
    // Each centred in its char's box (`אא` is right to left: by place, not by order): Plex's `�`
    // is 0.6 em wide. Each box keeps its width, so the line doesn't move.
    let mut centres: Vec<f32> = placeholders.iter().map(|g| g.x + 0.6 * run.size / 2.0).collect();
    let mut boxes: Vec<[f32; 4]> = (0..3).map(|n| rect_of(page, ALEF, n)).collect();
    centres.sort_by(f32::total_cmp);
    boxes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for (centre, rect) in centres.iter().zip(&boxes) {
        assert!(
            (centre - (rect[0] + rect[2] / 2.0)).abs() < 0.01,
            "a placeholder centred at {centre} is centred in {rect:?}"
        );
        assert_eq!(rect[2], 8.0, "the box keeps Literata's `.notdef` width, 0.5 em");
    }

    let first = rect_of(page, ALEF, 0);
    assert!(!is_box(&ink(page, first)), "the placeholder isn't a box");
    let control = with_notdefs(page, id);
    assert!(is_box(&ink(&control, first)), "the control draws `.notdef`'s box");

    // The line's look: `an � and �� here`.
    let line = [first[0] - 20.0, first[1], 160.0, first[3]];
    assert_png_golden(
        "crates/ook-layout/tests/golden/missing_glyph.png",
        &crop(page, line),
        Tolerance::default(),
    );
}

/// #175: `links.epub`'s endnotes end in Standard Ebooks' back-link `↩︎` (U+21A9 U+FE0E). Each
/// draws the arrow from Plex Mono, not a box, and the selector draws nothing.
#[test]
fn back_link_arrow_draws_a_glyph_not_a_box() {
    let d = BookDocument::open("links.epub", "epub/text/endnotes.xhtml");
    let chapter = ReaderEngine::new()
        .paginate(d.document(), &d.book, &ReadingSettings::default(), VIEWPORT)
        .expect("the document parses");
    let page = (chapter.pages().iter())
        .find(|p| p.text.contains(ARROW))
        .expect("a page with a back-link");
    assert!(page.missing.is_empty(), "nothing is missing: {:?}", page.missing);
    let arrow = glyph_id(page, PLEX, ARROW);
    assert_ne!(arrow, 0);
    let arrows = (glyphs(page).into_iter())
        .filter(|(face, g)| face == PLEX && g.id == arrow)
        .count();
    assert_eq!(
        arrows,
        page.text.matches(ARROW).count(),
        "every back-link draws Plex's arrow"
    );

    let rect = rect_of(page, ARROW, 0);
    let ink = ink(page, rect);
    assert!(ink.iter().flatten().filter(|&&i| i).count() > 20, "the arrow has ink");
    assert!(!is_box(&ink), "the arrow isn't a box");
    let around = [rect[0] - 40.0, rect[1], 80.0, rect[3]];
    assert_png_golden(
        "crates/ook-layout/tests/golden/fallback_arrow.png",
        &crop(page, around),
        Tolerance::default(),
    );
}

/// The placeholder matches its neighbours: in bold or italic text it's Plex Mono's bold or
/// italic face (read off the run's font), and it carries more ink in bold than in regular.
#[test]
fn placeholder_matches_its_runs_weight_and_style() {
    let chapter = page_of(&format!(
        "<p>{ALEF}</p><p><b>{ALEF}</b></p><p><i>{ALEF}</i></p><p><b><i>{ALEF}</i></b></p>"
    ));
    let page = &chapter.pages()[0];
    let id = glyph_id(page, PLEX, PLACEHOLDER);
    let attributes: Vec<(u16, bool)> = (page.runs.iter())
        .filter(|r| r.source.is_empty() && r.glyphs.iter().any(|g| g.id == id))
        .map(|r| {
            let font = swash::FontRef::from_index(r.font.data.data(), r.font.index as usize).unwrap();
            assert!(!r.embolden && r.skew.is_none(), "real faces, not synthesis");
            (
                font.attributes().weight().0,
                font.attributes().style() != swash::Style::Normal,
            )
        })
        .collect();
    assert_eq!(attributes, [(400, false), (700, false), (400, true), (700, true)]);
}

/// A missing combining mark is listed alone, not with the letter it sits on, which draws (the
/// report says which code point a font would have to add): Ulysses' `h̸` (U+0338, in no
/// bundled face).
#[test]
fn missing_mark_is_listed_without_its_letter() {
    let chapter = page_of("<p>the h\u{0338} here</p>");
    let page = &chapter.pages()[0];
    assert_eq!(page.missing, ['\u{0338}']);
    let h = glyph_id(page, LITERATA, 'h');
    let hs = (glyphs(page).into_iter())
        .filter(|(face, g)| face == LITERATA && g.id == h)
        .count();
    assert_eq!(hs, 3, "every `h` draws, the one under the mark too");
}

/// Each page lists the missing glyphs it draws, and only those: lines the paginator takes back
/// to move to the next page (widows and orphans, six here so it does) take their missing chars
/// with them, so the chapter counts each placeholder once.
#[test]
fn missing_glyphs_are_listed_by_the_page_that_draws_them() {
    let paragraph = format!(
        "<p>{}</p>",
        format!("a word {ALEF} and more words to fill the line. ").repeat(10)
    );
    let small = ook_layout::Viewport {
        width: 320.0,
        height: 400.0,
    };
    let doc = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><style>p {{ orphans: 6; widows: 6 }}</style></head>
        <body>{}</body></html>"#,
        paragraph.repeat(6)
    );
    let chapter = chapter(doc.as_bytes(), small);
    assert!(chapter.pages().len() > 3, "several pages");
    for (i, page) in chapter.pages().iter().enumerate() {
        let drawn = page.text.matches(ALEF).count();
        assert_eq!(
            page.missing.len(),
            drawn,
            "page {} lists the {drawn} alefs it draws",
            i + 1
        );
    }
    assert_eq!(chapter.missing_glyphs()[&ALEF], 10 * 6);
}

/// Debug builds log a chapter's missing code points once (#185): its first layout, not again at
/// another size.
#[test]
fn missing_glyphs_are_logged_once_per_chapter() {
    let doc = format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>{ALEF}{ALEF} x</p></body></html>"#);
    let mut engine = ReaderEngine::new();
    let settings = ReadingSettings::default();
    let logs = support::capture_logs(|| {
        for width in [600.0, 400.0] {
            let viewport = ook_layout::Viewport { width, ..VIEWPORT };
            engine
                .paginate(support::doc(doc.as_bytes()), &NoResources, &settings, viewport)
                .unwrap();
        }
    });
    let missing: Vec<&String> = logs.iter().filter(|l| l.contains("no face has")).collect();
    assert_eq!(missing.len(), 1, "logged once: {logs:#?}");
    assert!(
        missing[0].contains("test.xhtml") && missing[0].contains("U+05D0"),
        "{}",
        missing[0]
    );
}

/// The debug log names at most 20 code points, then how many more.
#[test]
fn missing_glyph_log_is_capped() {
    let chars: String = ('\u{05d0}'..='\u{05ea}').take(25).collect();
    let doc = format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>{chars}</p></body></html>"#);
    let logs = support::capture_logs(|| {
        let mut engine = ReaderEngine::new();
        let settings = ReadingSettings::default();
        engine
            .paginate(support::doc(doc.as_bytes()), &NoResources, &settings, VIEWPORT)
            .unwrap();
    });
    let line = logs.iter().find(|l| l.contains("no face has")).expect("logged");
    assert_eq!(line.matches("U+05").count(), 20, "{line}");
    assert!(line.contains("and 5 more"), "{line}");
}

/// The page at scale 2.
fn draw(page: &Page) -> Image {
    let r = raster(page, 2.0, Theme::Day, &mut RasterContext::new(), &NoResources);
    Image::new(r.width, r.height, r.rgba)
}

/// `rect` (page points) of the page drawn at scale 2.
fn crop(page: &Page, rect: [f32; 4]) -> Image {
    let full = draw(page);
    let [x, y, w, h] = rect.map(|v| (v * 2.0).round() as u32);
    Image::from_fn(w, h, |i, j| full.pixel(x + i, y + j))
}

/// Which pixels of `rect` (page points) at scale 2 are ink, rows of columns.
fn ink(page: &Page, rect: [f32; 4]) -> Vec<Vec<bool>> {
    let image = crop(page, rect);
    let (w, h) = (rect[2] * 2.0, rect[3] * 2.0);
    (0..h.round() as u32)
        .map(|j| (0..w.round() as u32).map(|i| image.pixel(i, j)[0] < 128).collect())
        .collect()
}

/// Whether `ink` draws a box: each side of its ink's bounding box is inked along most of its
/// length (a `.notdef` box is an outlined rectangle; a glyph's sides touch its bounds at a few
/// points).
fn is_box(ink: &[Vec<bool>]) -> bool {
    let rows: Vec<usize> = (0..ink.len()).filter(|&j| ink[j].iter().any(|&i| i)).collect();
    let cols: Vec<usize> = (0..ink[0].len()).filter(|&i| ink.iter().any(|row| row[i])).collect();
    let (Some(&top), Some(&bottom), Some(&left), Some(&right)) = (rows.first(), rows.last(), cols.first(), cols.last())
    else {
        return false;
    };
    let covered = |n: usize, total: usize| n * 10 >= total * 8;
    let across = |j: usize| (left..=right).filter(|&i| ink[j][i]).count();
    let down = |i: usize| (top..=bottom).filter(|&j| ink[j][i]).count();
    let (w, h) = (right - left + 1, bottom - top + 1);
    covered(across(top), w) && covered(across(bottom), w) && covered(down(left), h) && covered(down(right), h)
}

/// `page` as it would be drawn without the placeholder: each `�` (glyph `id`) back as glyph 0
/// in the face the run before it is in, at the same place.
fn with_notdefs(page: &Page, id: u32) -> Page {
    let mut page = page.clone();
    let mut runs = Vec::new();
    for run in page.runs.drain(..) {
        if run.glyphs.iter().any(|g| g.id == id) && face_of(&run) == PLEX && run.source.is_empty() {
            let face: &mut ook_layout::GlyphRun = runs.last_mut().expect("a run before it");
            // Literata's `.notdef` is 0.5 em wide, the `�` 0.6 em: back at the char's left edge.
            let x = |g: &Glyph| g.x + 0.05 * run.size;
            face.glyphs
                .extend(run.glyphs.iter().map(|g| Glyph { id: 0, x: x(g), y: g.y }));
        } else {
            runs.push(run);
        }
    }
    page.runs = runs;
    page
}
