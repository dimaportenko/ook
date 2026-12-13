//! Images on the page (#182): replaced blocks and inline images placed, sized and paginated
//! (#13's replaced-block rules), anchored (ADR-0003), and drawn by `raster`. The examples use the
//! smallest document that shows the rule, over `fixtures/images/` (20 × 30 px, red over blue);
//! `images.epub` is the fixture for the snapshots, the anchor properties and the golden.

use crate::support;

use ook_core::Theme;
use ook_layout::{Chapter, ContentDocument, ImageSource, PageImage, RasterContext, raster};
use support::{BookDocument, Folder, VIEWPORT, chapter_with, dump_pages};

/// `body` as a content document at `text/doc.xhtml` of a book whose `images/` are
/// `fixtures/images/`, with `css` as its stylesheet, laid out at the snapshots' viewport.
fn lay_out(css: &str, body: &str) -> Chapter {
    let bytes = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><style>{css}</style></head><body>{body}</body></html>"#
    );
    let document = ContentDocument {
        href: "text/doc.xhtml",
        bytes: bytes.as_bytes(),
    };
    chapter_with(document, &Folder::fixture("."), VIEWPORT)
}

/// `fixtures/images/two-tone.png`, from a document in `text/`.
const PNG: &str = "../images/two-tone.png";

/// Every image on every page, with its page.
fn images(chapter: &Chapter) -> Vec<(usize, &PageImage)> {
    (chapter.pages().iter().enumerate())
        .flat_map(|(i, p)| p.images.iter().map(move |im| (i, im)))
        .collect()
}

/// The one image in `chapter`, and its page.
fn the_image(chapter: &Chapter) -> (usize, &PageImage) {
    let all = images(chapter);
    let [one] = all[..] else {
        panic!("one image: {all:?}");
    };
    one
}

/// The text column at the snapshots' viewport under the default settings: the page less a
/// 24 pt gutter each side (#13).
const COLUMN: (f32, f32) = (ook_layout::PAGE_GUTTER, 600.0 - 2.0 * ook_layout::PAGE_GUTTER);

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// The page's content height at the snapshots' viewport: the page less its gutters (#13).
const CONTENT_HEIGHT: f32 = 860.0 - 2.0 * ook_layout::PAGE_GUTTER;

/// A paragraph before the image.
const LINE: &str = "<p>It is a truth universally acknowledged, that a single man in possession of a good \
    fortune, must be in want of a wife.</p>";

#[test]
fn oversized_image_scaled_to_page() {
    let chapter = lay_out("img { height: 3000px }", &format!("<div><img src='{PNG}'/></div>"));
    let (_, image) = the_image(&chapter);
    let [_, y, w, h] = image.rect;
    assert!(close(h, CONTENT_HEIGHT), "as tall as the page's content: {h}");
    assert!(close(w, h * 20.0 / 30.0), "its aspect kept: {w} × {h}");
    assert!(close(y, ook_layout::PAGE_GUTTER), "at the top of the content: {y}");
}

#[test]
fn image_that_does_not_fit_moves() {
    // One line, then 700 pt of margin: 200 pt more don't fit in the page's 812.
    let chapter = lay_out(
        "img { height: 200px } p.first { margin-bottom: 700px }",
        &format!("<p class='first'>Before it.</p><div><img src='{PNG}'/></div><p>After it.</p>"),
    );
    let pages = chapter.pages();
    assert_eq!(pages[0].text, "Before it.\n", "the first page ends before the image");
    let (page, image) = the_image(&chapter);
    assert_eq!(page, 1, "it moved to the next page whole");
    assert!(close(image.rect[3], 200.0), "unscaled: {:?}", image.rect);
    assert!(
        close(image.rect[1], ook_layout::PAGE_GUTTER),
        "at its top: {:?}",
        image.rect
    );
    assert!(pages[1].text.starts_with("After it."), "the text after it follows it");
}

#[test]
fn image_alone_is_a_replaced_block_aligned_by_parent() {
    for (align, at) in [("left", 0.0), ("center", 0.5), ("right", 1.0), ("justify", 0.0)] {
        let chapter = lay_out(
            &format!("div {{ text-align: {align} }}"),
            &format!("{LINE}<div>\n  <img src='{PNG}'/>\n</div>"),
        );
        let (x, width) = COLUMN;
        let (_, image) = the_image(&chapter);
        assert!(image.block, "{align}: a replaced block, not a line's");
        let [ix, _, iw, ih] = image.rect;
        assert!(
            close(iw, 20.0) && close(ih, 30.0),
            "{align}: its own size: {:?}",
            image.rect
        );
        assert!(
            close(ix, x + (width - iw) * at),
            "{align}: at {ix}, the column {x} + {width}"
        );
        assert!(
            chapter.pages()[0].segments.len() >= 2,
            "{align}: the paragraph's lines only"
        );
    }
}

#[test]
fn inline_image_sits_in_its_line() {
    let chapter = lay_out(
        "",
        &format!("<p>A small <img src='{PNG}'/> ornament, and <sup><img src='{PNG}'/></sup> raised.</p>"),
    );
    let page = &chapter.pages()[0];
    let [(_, inline), (_, raised)] = images(&chapter)[..] else {
        panic!("two images: {:?}", images(&chapter));
    };
    assert!(!inline.block, "in the line, not a block");
    assert_eq!(page.lines().count(), 1, "one line: {:?}", page.text);
    // Between "small " and "ornament": after the first word's box, before the second's.
    let char_box = |c: &str| {
        let at = page.text[..page.text.find(c).unwrap()].chars().count();
        page.rects[at]
    };
    let (before, after) = (char_box("small"), char_box("ornament"));
    let [x, y, w, h] = inline.rect;
    assert!(
        x >= before[0] + before[2] && x + w <= after[0],
        "between its words: {:?}",
        inline.rect
    );
    // On the baseline: its bottom where the glyphs sit, and the line grown to hold it.
    let baseline = page.runs[0].glyphs[0].y;
    assert!(
        close(y + h, baseline),
        "its bottom {} on the baseline {baseline}",
        y + h
    );
    assert!(before[3] >= 30.0, "the line grew to hold it: {}", before[3]);
    assert!(
        raised.rect[1] + raised.rect[3] < baseline - 1.0,
        "the superscript's is raised"
    );
}

#[test]
fn floated_image_is_centred_block() {
    let chapter = lay_out(
        "img { float: left }",
        &format!("<p>Before the plate, in the paragraph.<img src='{PNG}'/> After the plate, in the same.</p>"),
    );
    let page = &chapter.pages()[0];
    let (x, width) = COLUMN;
    let (_, image) = the_image(&chapter);
    assert!(image.block, "a block of its own");
    assert!(
        close(image.rect[0], x + (width - 20.0) / 2.0),
        "centred: {:?}",
        image.rect
    );
    let lines: Vec<&str> = page.lines().collect();
    assert_eq!(
        lines,
        ["Before the plate, in the paragraph.", "After the plate, in the same."]
    );
    let below = page.rects[page.text.find("After").unwrap()][1];
    assert!(
        image.rect[1] + image.rect[3] <= below + 0.01,
        "between the paragraph's halves"
    );
    // At the paragraph's start, nothing comes before it: no empty line above the image.
    let chapter = lay_out(
        "img { float: right }",
        &format!("<p><img src='{PNG}'/>The paragraph, after its plate.</p>"),
    );
    let page = &chapter.pages()[0];
    assert_eq!(page.lines().collect::<Vec<_>>(), ["The paragraph, after its plate."]);
    let (_, image) = the_image(&chapter);
    assert!(
        image.block && image.rect[1] < page.rects[0][1],
        "the plate, then the text"
    );
}

#[test]
fn author_image_width_and_height_kept_within_page() {
    let size = |css: &str, attributes: &str| {
        let chapter = lay_out(css, &format!("{LINE}<div><img src='{PNG}' {attributes}/></div>"));
        let column = COLUMN.1;
        let [_, _, w, h] = the_image(&chapter).1.rect;
        (column, w, h)
    };
    let (column, w, h) = size("img { width: 50% }", "");
    assert!(
        close(w, column / 2.0) && close(h, w * 1.5),
        "half the column, aspect kept: {w} × {h}"
    );
    let (_, w, h) = size("img { width: 3em }", "");
    assert!(close(w, 48.0) && close(h, 72.0), "3em of 16pt: {w} × {h}");
    let (_, w, h) = size("img { height: 60px }", "");
    assert!(close(w, 40.0) && close(h, 60.0), "the width follows: {w} × {h}");
    let (_, w, h) = size("", "width='40' height='50'");
    assert!(close(w, 40.0) && close(h, 50.0), "the attributes: {w} × {h}");
    let (_, w, h) = size("img { width: 10px }", "width='40' height='50'");
    assert!(
        close(w, 10.0) && close(h, 50.0),
        "the CSS beats the width attribute: {w} × {h}"
    );
    let (_, w, h) = size("img { width: 50%; max-width: 30px }", "");
    assert!(close(w, 30.0) && close(h, 45.0), "max-width: {w} × {h}");
    let (column, w, h) = size("img { width: 5000px; height: 100px }", "");
    assert!(
        close(w, column) && close(h, column / 50.0),
        "never wider than the column: {w} × {h}"
    );
    let (_, w, h) = size("img { width: 100px; height: 5000px }", "");
    let shrunk = 100.0 * CONTENT_HEIGHT / 5000.0;
    assert!(
        close(h, CONTENT_HEIGHT) && close(w, shrunk),
        "never taller than the page: {w} × {h}"
    );
}

/// The cover idiom (#182): an inline SVG whose only drawing is one `<image>` draws that image,
/// its href resolved against the SVG's (here its document's).
#[test]
fn svg_wrapping_one_image_draws_that_image() {
    let chapter = lay_out(
        "",
        &format!(
            r#"<div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 200 300"><title>Cover</title><image width="200" height="300" xlink:href="{PNG}"/></svg></div>"#
        ),
    );
    let (_, image) = the_image(&chapter);
    assert_eq!(image.source, ImageSource::Href("images/two-tone.png".into()));
    assert!(
        close(image.rect[2], 200.0) && close(image.rect[3], 300.0),
        "the SVG's size: {:?}",
        image.rect
    );
    // Drawn: red over blue, where an SVG with a raster image inside draws nothing.
    let r = draw(&chapter, 0, &Folder::fixture("."));
    let [x, y, w, h] = image.rect;
    assert_eq!(pixel(&r, x + w / 2.0, y + h / 4.0), [255, 0, 0], "red at its top");
    assert_eq!(pixel(&r, x + w / 2.0, y + h * 0.75), [0, 0, 255], "blue at its bottom");
}

/// An `img` naming an SVG file that wraps one image draws that image, its href resolved against
/// the SVG file's (`images.epub`'s plate: `images/plate.svg` wraps `plate.jpg`, teal).
#[test]
fn svg_file_wrapping_one_image_draws_that_image() {
    let d = BookDocument::open("images.epub", "epub/text/plate.xhtml");
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    let (_, image) = the_image(&chapter);
    assert_eq!(image.source, ImageSource::Href("epub/images/plate.jpg".into()));
    let r = draw(&chapter, 0, &d.book);
    let [x, y, w, h] = image.rect;
    assert_near(pixel(&r, x + w / 2.0, y + h / 2.0), [0, 128, 128], "teal in the plate");
}

/// An image is decoded at the size it's drawn in device pixels (#182), not smaller and grown:
/// 40 px of 1 px stripes drawn 20 pt wide at scale 2 come out pixel for pixel, not a grey.
#[test]
fn image_decoded_at_its_drawn_size() {
    let stripes = image::RgbaImage::from_fn(40, 40, |x, _| {
        if x % 2 == 0 {
            image::Rgba([0, 0, 0, 255])
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(stripes)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    struct One(Vec<u8>);
    impl ook_layout::ResourceResolver for One {
        fn resource(&self, href: &str) -> Option<Vec<u8>> {
            (href == "stripes.png").then(|| self.0.clone())
        }
    }
    let book = One(png);
    let bytes = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><div><img src="stripes.png" width="20"/></div></body></html>"#;
    let document = ContentDocument {
        href: "doc.xhtml",
        bytes: bytes.as_bytes(),
    };
    let chapter = chapter_with(document, &book, VIEWPORT);
    let (_, image) = the_image(&chapter);
    let r = raster(&chapter.pages()[0], 2.0, Theme::Day, &mut RasterContext::new(), &book);
    let [x, y, _, _] = image.rect.map(|v| v * 2.0);
    let row: Vec<u8> = (0..8)
        .map(|k| r.rgba[(((y as u32 + 10) * r.width + x as u32 + k) * 4) as usize])
        .collect();
    assert_eq!(
        row,
        [0, 255, 0, 255, 0, 255, 0, 255],
        "each stripe a device pixel, crisp"
    );
}

#[test]
fn inline_svg_draws() {
    let chapter = lay_out(
        "",
        r##"<div><svg xmlns="http://www.w3.org/2000/svg" width="80" height="40" viewBox="0 0 80 40"><rect width="80" height="40" fill="#ff8000"/></svg></div>"##,
    );
    let (_, image) = the_image(&chapter);
    assert!(matches!(image.source, ImageSource::Svg(_)), "{:?}", image.source);
    assert!(
        close(image.rect[2], 80.0) && close(image.rect[3], 40.0),
        "{:?}",
        image.rect
    );
    let r = draw(&chapter, 0, &Folder::fixture("."));
    let [x, y, w, h] = image.rect;
    assert_eq!(pixel(&r, x + w / 2.0, y + h / 2.0), [255, 128, 0]);
}

/// A file whose size reads but whose pixels don't keeps its box, empty: the page's paper (#17).
/// A file that isn't there has no size, so it lays out as nothing.
#[test]
fn broken_image_leaves_its_box_empty() {
    let d = BookDocument::open("images.epub", "epub/text/figures.xhtml");
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    let all = images(&chapter);
    let broken = |name: &str| {
        all.iter()
            .find(|(_, i)| i.source == ImageSource::Href(format!("epub/images/{name}")))
            .copied()
    };
    let (page, image) = broken("broken.png").expect("the broken image has a box");
    assert!(
        close(image.rect[2], 120.0) && close(image.rect[3], 80.0),
        "its header's size: {:?}",
        image.rect
    );
    assert!(broken("missing.png").is_none(), "a missing file lays out as nothing");
    let r = draw(&chapter, page, &d.book);
    let (paper, _) = Theme::Day.colors();
    let [x, y, w, h] = image.rect;
    for (fx, fy) in [(0.1, 0.1), (0.5, 0.5), (0.9, 0.9)] {
        assert_eq!(pixel(&r, x + w * fx, y + h * fy), paper[..3], "paper in its box");
    }
}

#[test]
fn video_and_audio_show_nothing() {
    let chapter = lay_out(
        "",
        r#"<p>Before.</p><video src="clip.mp4"><p>Your reader can't play this video.</p></video><audio src="clip.mp3">No sound.</audio><p>After.</p>"#,
    );
    let page = &chapter.pages()[0];
    assert_eq!(
        page.lines().collect::<Vec<_>>(),
        ["Before.", "After."],
        "no fallback text"
    );
    assert!(page.images.is_empty(), "no box: {:?}", page.images);
}

/// A page that starts with a replaced block anchors to `path:0` of its element, and `page_of`
/// that anchor is the page (ADR-0003, #13).
#[test]
fn page_starting_with_image_anchors_to_its_path() {
    let d = BookDocument::open("images.epub", "epub/text/tall.xhtml");
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    let (page, image) = the_image(&chapter);
    assert_eq!(page, 1, "the tall plate starts the second page");
    let anchor = chapter.anchor_of(page);
    assert_eq!((anchor.path.as_slice(), anchor.offset), (&*image.path, 0));
    assert_eq!(anchor.to_string(), "1/0:0");
    assert_eq!(chapter.page_of(&anchor), page);
}

/// An image in a line of text too wide to share it has a line of its own, holding no text
/// (parley gives such a line no text range; `pgimg-1342`'s chapter 1 panicked on it): the pages
/// still tile the text and keep their anchors.
#[test]
fn inline_image_on_a_line_of_its_own_lays_out() {
    let body = format!("<p>Before the plate <img src='{PNG}' style='width: 100%'/></p><p>After it.</p>");
    let chapter = lay_out("", &body);
    let (_, image) = the_image(&chapter);
    assert!(!image.block, "in the paragraph's lines");
    let lines: Vec<&str> = chapter
        .pages()
        .iter()
        .flat_map(|p| p.lines())
        .map(str::trim_end)
        .collect();
    assert_eq!(lines, ["Before the plate", "", "After it."], "its line has no text");
    let blocks = support::blocks_with(
        ContentDocument {
            href: "text/doc.xhtml",
            bytes: format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>{body}</body></html>"#).as_bytes(),
        },
        &Folder::fixture("."),
    );
    support::invariants::pages_tile_the_chapter(&chapter, &blocks).unwrap();
    support::invariants::page_of_anchor_of_is_identity(&chapter).unwrap();
}

/// A selection over a line that holds only an image (#219): the line has a segment with no text, so
/// a range that starts on the wrap before it starts at the next line with text, and the whole
/// page is one range.
#[test]
fn selection_range_passes_an_image_only_line() {
    // Short, so the line with the image shares the page with the text.
    let body = format!("<p>Before the plate <img src='{PNG}' style='width: 100%; height: 20px'/></p><p>After it.</p>");
    let chapter = lay_out("", &body);
    let page = &chapter.pages()[0];
    assert!(page.segments.iter().any(|s| s.text.is_empty()), "a line with no text");
    let wrap = page.text.find('\n').unwrap();
    let after = page.text.find("After").unwrap();
    let anchor = |path: &[u32], offset| ook_core::TextAnchor {
        path: path.to_vec(),
        offset,
    };
    assert_eq!(
        page.selection_anchors(wrap, page.text.len()),
        Some((anchor(&[1], 0), anchor(&[1], "After it.".len())))
    );
    assert_eq!(
        page.selection_anchors(0, after).map(|(_, end)| end),
        Some(anchor(&[0], 17))
    );
    assert!(page.selection_anchors(0, page.text.len()).is_some());
}

/// A page whose first line holds only an image (and the `<br>` after it) anchors to the image:
/// the line's source range is empty, so its first char's anchor named the next page's first char
/// (`pgimg-1342`'s illustration wrappers: the plate, a `<br>`, a "back" link).
#[test]
fn page_starting_with_an_image_line_anchors_to_the_image() {
    let chapter = lay_out(
        "img { height: 3000px }",
        &format!("<div><img src='{PNG}'/><br/><a href='#back'>back</a></div>"),
    );
    let (page, image) = the_image(&chapter);
    assert_eq!(
        (page, chapter.pages().len()),
        (0, 2),
        "the plate's line fills the first page"
    );
    assert!(!image.block);
    let anchor = chapter.anchor_of(0);
    assert_eq!(anchor.path.as_slice(), &*image.path);
    support::invariants::page_of_anchor_of_is_identity(&chapter).unwrap();
}

/// A page whose first line is blank (a `<br>`) anchors to its text, not to an image further
/// down it, inline or a block: a relayout would otherwise land past that text (ADR-0003).
#[test]
fn page_starting_with_a_blank_line_anchors_to_its_text() {
    for (body, want) in [
        (
            format!(
                "<p style='margin-bottom:790px'>Before it.</p><p><br/>Then text, and <img src='{PNG}'/> inline.</p>"
            ),
            "1:0",
        ),
        (
            format!(
                "<p style='margin-bottom:790px'>Before it.</p><p><br/><br/>Then text.</p><div><img src='{PNG}'/></div>"
            ),
            "1:0",
        ),
    ] {
        let chapter = lay_out("", &body);
        assert_eq!(chapter.pages().len(), 2, "{body}");
        assert_eq!(chapter.anchor_of(1).to_string(), want, "{body}");
        support::invariants::page_of_anchor_of_is_identity(&chapter).unwrap();
    }
}

/// The `avoid`s count against a break before an image that doesn't fit (#13, #182): a heading
/// with `break-after: avoid`, and a caption in a `break-inside: avoid` block, move to the next
/// page with their image.
#[test]
fn image_that_does_not_fit_takes_what_avoids_a_break_before_it() {
    for (css, body, first) in [
        (
            "h2 { break-after: avoid } img { height: 200px }",
            format!("<p style='margin-bottom:600px'>Before it.</p><h2>The plate</h2><div><img src='{PNG}'/></div>"),
            "The plate",
        ),
        (
            "div.kept { break-inside: avoid } img { height: 200px }",
            format!(
                "<p style='margin-bottom:600px'>Before it.</p><div class='kept'><p>Its caption.</p><img src='{PNG}'/></div>"
            ),
            "Its caption.",
        ),
    ] {
        let chapter = lay_out(css, &body);
        let (page, _) = the_image(&chapter);
        assert_eq!(page, 1, "{body}: the image moved");
        assert_eq!(chapter.pages()[0].text, "Before it.\n", "{body}");
        assert!(
            chapter.pages()[1].text.starts_with(first),
            "{body}: {:?}",
            chapter.pages()[1].text
        );
    }
}

/// An image in a line is never taller than the page's content either (#182), even a narrow one.
#[test]
fn tall_inline_image_clamped_to_page() {
    let chapter = lay_out(
        "img { width: 10px; height: 3000px }",
        &format!("<p>Text <img src='{PNG}'/> more.</p>"),
    );
    let (_, image) = the_image(&chapter);
    assert!(!image.block);
    let [_, _, w, h] = image.rect;
    assert!(close(h, CONTENT_HEIGHT), "as tall as the page's content: {h}");
    assert!(close(w, 10.0 * CONTENT_HEIGHT / 3000.0), "shrunk with it: {w}");
}

/// An image whose box has another aspect (both `width` and `height` given) is drawn contained in
/// it, centred, its aspect kept: paper either side, not stretched (#182).
#[test]
fn image_drawn_contained_in_its_box() {
    let chapter = lay_out("", &format!("<div><img src='{PNG}' width='60' height='30'/></div>"));
    let (_, image) = the_image(&chapter);
    let [x, y, w, h] = image.rect;
    assert!(close(w, 60.0) && close(h, 30.0), "{:?}", image.rect);
    let r = draw(&chapter, 0, &Folder::fixture("."));
    let (paper, _) = Theme::Day.colors();
    // Drawn 20 × 30 in the middle third: red over blue there, paper in the outer thirds.
    assert_eq!(pixel(&r, x + 30.0, y + 5.0), [255, 0, 0], "red at its middle's top");
    assert_eq!(
        pixel(&r, x + 30.0, y + 25.0),
        [0, 0, 255],
        "blue at its middle's bottom"
    );
    assert_eq!(pixel(&r, x + 5.0, y + 15.0), paper[..3], "paper left of it");
    assert_eq!(pixel(&r, x + 55.0, y + 15.0), paper[..3], "paper right of it");
}

/// A document with nothing but an image (a cover, a plate) lays out to a page holding it, so a
/// turn lands on it (#182).
#[test]
fn image_only_document_lays_out() {
    let d = BookDocument::open("images.epub", "epub/text/cover.xhtml");
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    assert_eq!(chapter.pages().len(), 1);
    let (_, image) = the_image(&chapter);
    assert!(image.block && chapter.pages()[0].text.is_empty());
    assert_eq!(image.source, ImageSource::Href("epub/images/cover.jpg".into()));
    assert_eq!(chapter.anchor_of(0).to_string(), "0/0:0", "anchored to the cover's svg");
    let r = draw(&chapter, 0, &d.book);
    let [x, y, w, h] = image.rect;
    assert_near(
        pixel(&r, x + w / 2.0, y + h / 2.0),
        [230, 120, 20],
        "the cover's orange",
    );
}

/// `images.epub`'s documents' pages with their images: where each falls, its kind and what it
/// draws are a reviewable text diff.
#[test]
fn images_epub() {
    let mut out = String::new();
    for href in ["cover", "figures", "tall", "bottom", "plate"] {
        let d = BookDocument::open("images.epub", &format!("epub/text/{href}.xhtml"));
        let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
        out.push_str(&format!("=== {href}\n{}", dump_pages(chapter.pages())));
    }
    support::snapshot!("images_epub", out);
}

/// Page `page` of `chapter` drawn at scale 1 in Day.
fn draw(chapter: &Chapter, page: usize, resources: &dyn ook_layout::ResourceResolver) -> ook_layout::Raster {
    raster(
        &chapter.pages()[page],
        1.0,
        Theme::Day,
        &mut RasterContext::new(),
        resources,
    )
}

/// The RGB at page point `(x, y)` of a scale-1 raster.
fn pixel(r: &ook_layout::Raster, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * r.width + x as u32) * 4) as usize;
    [r.rgba[i], r.rgba[i + 1], r.rgba[i + 2]]
}

/// Within 12 a channel of `want`: a JPEG's colour moves a little.
fn assert_near(got: [u8; 3], want: [u8; 3], what: &str) {
    assert!(
        got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 12),
        "{what}: {got:?}, want {want:?}"
    );
}

/// An image inside `a[href]` is a link region (#184): a piece with the image's box and no text,
/// whether it's a replaced block (alone in its paragraph, or `display: block` itself) or in a
/// line with the link's text (then a piece of the same region as the text). An image outside a
/// link is no region.
#[test]
fn image_in_link_is_link_region() {
    let chapter = lay_out(
        "",
        &format!(
            "<p><a href='plate.xhtml'><img src='{PNG}' alt='A plate'/></a></p>\
             <p><a href='notes.xhtml#n1'>See the note<img src='{PNG}' alt=''/></a>, or \
             <img src='{PNG}'/> nothing.</p>\
             <a href='display.xhtml'><img src='{PNG}' style='display: block'/></a>"
        ),
    );
    let page = &chapter.pages()[0];
    let [(_, block), (_, linked), (_, unlinked), (_, display)] = images(&chapter)[..] else {
        panic!("four images: {:?}", images(&chapter));
    };
    assert!(block.block && !linked.block && !unlinked.block && display.block);
    let [plate, note, displayed] = &page.links[..] else {
        panic!("three link regions: {:?}", page.links);
    };
    assert_eq!((displayed.href.as_str(), &*displayed.path), ("display.xhtml", &[2][..]));
    assert_eq!(
        displayed.fragments[..],
        [ook_layout::LinkFragment {
            rect: display.rect,
            text: None
        }]
    );
    assert_eq!(plate.href, "plate.xhtml");
    assert_eq!(*plate.path, [0, 0], "the `a`'s path");
    let [piece] = &plate.fragments[..] else {
        panic!("one piece: {plate:?}");
    };
    assert_eq!((piece.rect, &piece.text), (block.rect, &None));
    // The inline one: the link's text on its line, then the image's piece.
    let [text, image] = &note.fragments[..] else {
        panic!("a text piece and an image piece: {note:?}");
    };
    assert_eq!(&page.text[text.text.clone().unwrap()], "See the note");
    assert_eq!((image.rect, &image.text), (linked.rect, &None));
    // What a screen reader reads: the `alt`, none for an empty one or none at all.
    assert_eq!(block.alt.as_deref(), Some("A plate"));
    assert_eq!((linked.alt.as_deref(), unlinked.alt.as_deref()), (None, None));
}
