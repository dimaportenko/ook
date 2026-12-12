//! Golden page PNGs at scale 2, in Day colours but for the themes' own (#21 Q3, #203): the
//! raster, the bundled face and its colours, which the text snapshots can't see. `OOK_BLESS=1`
//! rewrites them.

use crate::support;

use ook_core::{FontFamily, Theme, Typography};
use ook_layout::{BookEngine, NoResources, RasterContext, ReaderEngine, raster};
use ook_testkit::{Image, Tolerance, assert_png_golden};
use support::{VIEWPORT, chapter, fixture};

fn check(fixture_name: &str, page: usize, golden: &str) {
    check_in(fixture_name, page, Theme::Day, golden);
}

fn check_in(fixture_name: &str, page: usize, theme: Theme, golden: &str) {
    check_under(fixture_name, page, theme, &Typography::default(), golden);
}

fn check_under(fixture_name: &str, page: usize, theme: Theme, typography: &Typography, golden: &str) {
    let bytes = fixture(fixture_name);
    let chapter = ReaderEngine::new()
        .paginate(support::doc(&bytes), &NoResources, typography, VIEWPORT)
        .expect("the fixture parses");
    let r = raster(
        &chapter.pages()[page - 1],
        2.0,
        theme,
        &mut RasterContext::new(),
        &NoResources,
    );
    let path = format!("crates/ook-layout/tests/golden/{golden}");
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), Tolerance::default());
}

#[test]
fn red_headed_league_p1_day() {
    check("red-headed-league.xhtml", 1, "red_headed_league_p1_day.png");
}

/// The Red-Headed League's first page under Night (#203): Night's ink on Night's paper, laid
/// out exactly as under Day (the theme is the raster's alone), in Literata (the Publisher font of
/// a book that embeds none).
#[test]
fn p1_night_literata() {
    check_in("red-headed-league.xhtml", 1, Theme::Night, "p1_night_literata.png");
}

/// The Red-Headed League's first page in Humanist under Sepia (#205): Fira Sans, upright and its
/// bold heading, Sepia's ink on Sepia's paper; the page is narrower than 70 of Fira's `0`s, so
/// the margins set the column.
#[test]
fn p1_sepia_fira() {
    let typography = Typography {
        font_family: FontFamily::Humanist,
        ..Typography::default()
    };
    check_under(
        "red-headed-league.xhtml",
        1,
        Theme::Sepia,
        &typography,
        "p1_sepia_fira.png",
    );
}

/// The Red-Headed League's first page in Modern at 200 % (#205): Charter, its regular and its
/// bold heading, large and justified under Day.
#[test]
fn p1_day_charter_large() {
    let typography = Typography {
        font_family: FontFamily::Modern,
        font_size: 200,
        ..Typography::default()
    };
    check_under(
        "red-headed-league.xhtml",
        1,
        Theme::Day,
        &typography,
        "p1_day_charter_large.png",
    );
}

#[test]
fn giant_paragraph_p3_day() {
    check("giant-paragraph.xhtml", 3, "giant_paragraph_p3_day.png");
}

/// Every page of `lists-and-blockquote.xhtml`, side by side (#157): the list markers of each
/// type on page 1, the blockquote's borders closing at the foot of page 2 and reopening at the
/// top of page 3, and the `hr` above it.
#[test]
fn lists_and_blockquote() {
    let chapter = chapter(&fixture("lists-and-blockquote.xhtml"), VIEWPORT);
    let mut cx = RasterContext::new();
    let pages: Vec<_> = chapter
        .pages()
        .iter()
        .map(|p| raster(p, 2.0, Theme::Day, &mut cx, &NoResources))
        .collect();
    assert_eq!(pages.len(), 3, "the blockquote crosses from page 2 to page 3");
    let (w, h) = (pages[0].width, pages[0].height);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize * pages.len());
    for row in 0..h as usize {
        for page in &pages {
            let stride = w as usize * 4;
            rgba.extend_from_slice(&page.rgba[row * stride..(row + 1) * stride]);
        }
    }
    let image = Image::new(w * pages.len() as u32, h, rgba);
    let path = "crates/ook-layout/tests/golden/lists_and_blockquote.png";
    assert_png_golden(path, &image, Tolerance::default());
}

/// `inline.xhtml`'s page (#159): real small caps on the heading and in the first paragraph,
/// synthesized ones in Plex Mono (`eclipses`), old-style and tabular figures, the spaced
/// paragraph, sub- and superscripts, underlines and line-throughs, the two right-to-left blocks
/// set from the right, and the `pre` and `code` in Plex Mono.
///
/// Tighter than the default tolerance: a decoration or a shifted superscript is a few hundred
/// pixels of a 1200 × 1720 page, under the default's 0.1 %. Raster and layout are deterministic
/// f32 code, so no machine should differ by more than antialiasing's rounding.
#[test]
fn inline_features() {
    let chapter = chapter(&fixture("inline.xhtml"), VIEWPORT);
    assert_eq!(chapter.pages().len(), 1, "every feature on one page");
    let r = raster(
        &chapter.pages()[0],
        2.0,
        Theme::Day,
        &mut RasterContext::new(),
        &NoResources,
    );
    let tolerance = Tolerance {
        channel: 2,
        max_fraction: 0.00001,
    };
    let path = "crates/ook-layout/tests/golden/inline_features.png";
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), tolerance);
}

/// The Time Machine's first page (#160): justified under Standard Ebooks' own `hyphens: auto`,
/// in English (the book's `xml:lang`), with hyphens drawn at the hyphenated line ends, hanging
/// into the right margin (#155's decision 2). As tight as `inline_features`: a hyphen is about
/// 30 pixels of the page.
#[test]
fn standard_ebooks_justified_hyphenated() {
    let d = support::time_machine_chapter_1();
    let chapter = support::chapter_with(d.document(), &d.book, VIEWPORT);
    let page = &chapter.pages()[0];
    let hyphens = page
        .segments
        .iter()
        .filter(|s| support::drawn_hyphen(page, s).is_some())
        .count();
    assert!(hyphens >= 2, "{hyphens} hyphenated line ends");
    let r = raster(page, 2.0, Theme::Day, &mut RasterContext::new(), &d.book);
    let tolerance = Tolerance {
        channel: 2,
        max_fraction: 0.00001,
    };
    let path = "crates/ook-layout/tests/golden/standard_ebooks_justified_hyphenated.png";
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), tolerance);
}

/// `images.epub`'s first page of figures (#182): a centred PNG alone in its paragraph, a small
/// inline PNG in a line, a floated PNG centred between its paragraph's halves, a PNG at half the
/// column, one sized by its attributes and set right, an SVG file and an inline SVG drawing, each
/// decoded at its drawn size in device pixels. As tight as `inline_features`.
#[test]
fn image_page() {
    let d = support::BookDocument::open("images.epub", "epub/text/figures.xhtml");
    let chapter = support::chapter_with(d.document(), &d.book, VIEWPORT);
    let page = &chapter.pages()[0];
    assert_eq!(page.images.len(), 7, "every figure on the first page");
    let r = raster(page, 2.0, Theme::Day, &mut RasterContext::new(), &d.book);
    let tolerance = Tolerance {
        channel: 2,
        max_fraction: 0.00001,
    };
    let path = "crates/ook-layout/tests/golden/image_page.png";
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), tolerance);
}
