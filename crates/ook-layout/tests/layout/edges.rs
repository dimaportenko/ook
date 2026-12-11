//! Container edges, lists and tables (slice 6, #157): padding and borders drawn as fills, box
//! edges closing and reopening across a page break (#13), list markers drawn beside the text
//! but not in it, and tables linearized row by row (#9). One example per rule; the
//! `lists-and-blockquote` and `table` fixtures' snapshots and golden show them together.

use crate::support;

use ook_layout::blocks::{CELL_GAP, Marker};
use ook_layout::style::ListStyleType;
use ook_layout::{Chapter, PAGE_GUTTER, Page, Viewport};
use support::{VIEWPORT, fixture};

fn xhtml(style: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><style>{style}</style></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// A paragraph of public-domain text (PG #1661), `n` times over.
fn paragraphs(n: usize) -> String {
    "<p>To Sherlock Holmes she is always the woman. I have seldom heard him mention her under any \
     other name. In his eyes she eclipses and predominates the whole of her sex.</p>"
        .repeat(n)
}

/// A box with a 2pt border and 10pt of padding (16pt text) holding twelve paragraphs.
const BOXED: &str = ".box { border: 2px solid; padding: 10px }";

fn boxed(viewport: Viewport) -> Chapter {
    support::chapter(
        &xhtml(BOXED, &format!(r#"<div class="box">{}</div>"#, paragraphs(12))),
        viewport,
    )
}

/// Where page content ends.
fn content_bottom(page: &Page) -> f32 {
    page.height - PAGE_GUTTER
}

/// The fills of `page` that span the box's width: its top and bottom borders, top first.
fn horizontal_borders(page: &Page) -> Vec<[f32; 4]> {
    let widest = page.fills.iter().map(|f| f[2]).fold(0.0, f32::max);
    let mut borders: Vec<[f32; 4]> = page.fills.iter().copied().filter(|f| f[2] == widest).collect();
    borders.sort_by(|a, b| a[1].total_cmp(&b[1]));
    borders
}

/// The top of the page's first line, and the bottom of its last.
fn text_extent(page: &Page) -> (f32, f32) {
    let rects = page.rects.iter().filter(|r| r[2] > 0.0);
    let top = rects.clone().map(|r| r[1]).fold(f32::MAX, f32::min);
    let bottom = rects.map(|r| r[1] + r[3]).fold(0.0, f32::max);
    (top, bottom)
}

#[test]
fn container_edges_reopen_after_break() {
    let chapter = boxed(Viewport {
        width: 400.0,
        height: 500.0,
    });
    let pages = chapter.pages();
    assert!(pages.len() >= 3, "the box crosses pages, got {}", pages.len());
    for (i, page) in pages.iter().enumerate() {
        // Every page shows the box whole: a top and a bottom border, and the sides between.
        let borders = horizontal_borders(page);
        assert_eq!(
            borders.len(),
            2,
            "page {}: top and bottom borders, got {borders:?}",
            i + 1
        );
        let (top, bottom) = (borders[0], borders[1]);
        assert_eq!(top[3], 2.0, "page {}: a 2pt top border", i + 1);
        assert_eq!(bottom[3], 2.0, "page {}: a 2pt bottom border", i + 1);
        let sides = page.fills.iter().filter(|f| f[2] == 2.0 && f[3] > 2.0).count();
        assert_eq!(sides, 2, "page {}: two side borders", i + 1);
        // It opens at the top of the page (the first page too: its margin is dropped there),
        // the text starts below the border and the padding, and it closes under the last line.
        assert_eq!(top[1], PAGE_GUTTER, "page {}: the box reopens at the top", i + 1);
        let (text_top, text_bottom) = text_extent(page);
        assert_eq!(
            text_top,
            PAGE_GUTTER + 2.0 + 10.0,
            "page {}: text under the edge",
            i + 1
        );
        assert!(
            (bottom[1] - (text_bottom + 10.0)).abs() < 0.01,
            "page {}: the bottom border {:?} sits the padding below the last line {text_bottom}",
            i + 1,
            bottom
        );
    }
}

#[test]
fn border_and_padding_reserve_room_before_break() {
    // A deep bottom edge (40pt of padding, a 2pt border) at many page heights: wherever the page
    // breaks, the line before it leaves room for the box's closing edges on the same page. An
    // `hr` at the box's end and one at the chapter's end fit with them or not at all: no fill
    // ever runs past the page's content.
    let style = ".box { border: 2px solid; padding: 4px 4px 40px 4px }";
    let bytes = xhtml(
        style,
        &format!(r#"<div class="box">{}<hr/></div><p>The end.</p><hr/>"#, paragraphs(12)),
    );
    let mut broke = 0;
    for height in (300..420).step_by(3) {
        let viewport = Viewport {
            width: 400.0,
            height: height as f32,
        };
        let chapter = support::chapter(&bytes, viewport);
        for (i, page) in chapter.pages().iter().enumerate() {
            let borders = horizontal_borders(page);
            let bottom = borders.last().expect("a bottom border");
            let (_, text_bottom) = text_extent(page);
            assert!(
                bottom[1] + bottom[3] <= content_bottom(page) + 0.01,
                "height {height}, page {}: the closing border ends at {}, past the content's {}",
                i + 1,
                bottom[1] + bottom[3],
                content_bottom(page)
            );
            assert!(
                bottom[1] >= text_bottom + 40.0 - 0.01 || i + 1 == chapter.pages().len(),
                "height {height}, page {}: the padding under the last line is cut",
                i + 1
            );
            for f in &page.fills {
                assert!(
                    f[1] + f[3] <= content_bottom(page) + 0.01,
                    "height {height}, page {}: a fill {f:?} past the content's end",
                    i + 1
                );
            }
        }
        broke += chapter.pages().len() - 1;
    }
    assert!(broke > 40, "the box crosses many breaks, only {broke}");
}

/// The markers of the text blocks under `body`, in order.
fn markers(bytes: &[u8]) -> Vec<Option<Marker>> {
    fn walk(blocks: &[ook_layout::Block], out: &mut Vec<Option<Marker>>) {
        for b in blocks {
            match b {
                ook_layout::Block::Container(c) => {
                    if c.marker.is_some() {
                        out.push(c.marker.clone());
                    }
                    walk(&c.children, out);
                }
                ook_layout::Block::Text(t) => out.push(t.marker.clone()),
                ook_layout::Block::Replaced(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&support::blocks(bytes).body.children, &mut out);
    out
}

fn text(s: &str) -> Option<Marker> {
    Some(Marker::Text(s.into()))
}

#[test]
fn list_markers_follow_list_style_type() {
    // Each type, nested lists' own types, `start` and `value`, from the fixture's block tree.
    let markers = markers(&fixture("lists-and-blockquote.xhtml"));
    let (disc, circle, square) = (Some(Marker::Disc), Some(Marker::Circle), Some(Marker::Square));
    let expected = [
        None, // the heading
        disc.clone(),
        circle.clone(),
        square.clone(),
        square,
        circle,
        disc.clone(),
        disc,
        text("4."),
        text("5."),
        text("10."),
        text("11."),
        text("a."),
        text("b."),
        text("A."),
        text("B."),
        text("i."),
        text("ii."),
        text("iii."),
        text("iv."),
        text("I."),
        text("II."),
        text("a."),
        text("b."),
        None, // list-style-type: none
        None,
    ];
    // The anonymous text of an item that holds a list has no marker of its own: its item does.
    let markers: Vec<_> = markers.into_iter().take(expected.len() + 3).collect();
    let without_anonymous: Vec<_> = [&markers[..2], &markers[3..4], &markers[5..]].concat();
    assert_eq!(&without_anonymous[..expected.len()], &expected[..]);

    // Counting past the alphabet and the roman numerals, and below one.
    let at = |style, n| Marker::of(style, n);
    assert_eq!(at(ListStyleType::LowerAlpha, 26), text("z."));
    assert_eq!(at(ListStyleType::LowerAlpha, 28), text("ab."));
    assert_eq!(at(ListStyleType::UpperRoman, 1994), text("MCMXCIV."));
    assert_eq!(at(ListStyleType::LowerRoman, 4000), text("4000."));
    assert_eq!(at(ListStyleType::UpperAlpha, 0), text("0."));
    assert_eq!(at(ListStyleType::Decimal, -2), text("-2."));

    // Drawn beside the item's first line, ending left of where its text starts.
    let chapter = support::chapter(&fixture("lists-and-blockquote.xhtml"), VIEWPORT);
    let page = &chapter.pages()[0];
    let line = page.lines().position(|l| l == "The Boscombe Valley Mystery").unwrap();
    let start = page
        .text
        .lines()
        .take(line)
        .map(|l| l.chars().count() + 1)
        .sum::<usize>();
    let [x, y, _, h] = page.rects[start];
    let marker = page
        .runs
        .iter()
        .find(|r| r.source.is_empty() && r.glyphs.iter().all(|g| g.y > y && g.y < y + h))
        .expect("a marker run on the item's first line");
    assert_eq!(marker.glyphs.len(), 2, "“4.”");
    assert!(
        marker.glyphs.iter().all(|g| g.x < x - 4.0),
        "the marker hangs left of the text"
    );
    // And a disc is fills, left of its item's text.
    let line = page.lines().position(|l| l == "The Red-Headed League").unwrap();
    let start = page
        .text
        .lines()
        .take(line)
        .map(|l| l.chars().count() + 1)
        .sum::<usize>();
    let [x, y, _, h] = page.rects[start];
    let disc: Vec<_> = page
        .fills
        .iter()
        .filter(|f| f[0] + f[2] <= x - 4.0 && f[1] > y && f[1] < y + h)
        .collect();
    let left = disc.iter().map(|f| f[0]).fold(f32::MAX, f32::min);
    let right = disc.iter().map(|f| f[0] + f[2]).fold(0.0, f32::max);
    let top = disc.iter().map(|f| f[1]).fold(f32::MAX, f32::min);
    let bottom = disc.iter().map(|f| f[1] + f[3]).fold(0.0, f32::max);
    // A round disc 0.36em across, beside the item: as wide as it's tall.
    assert!((right - left - 0.36 * 16.0).abs() < 0.2, "a disc {} wide", right - left);
    assert!((bottom - top - 0.36 * 16.0).abs() < 0.2, "a disc {} tall", bottom - top);
    // A circle is as big, with a hole: its middle rows are two fills each. A square is a bit
    // smaller, one fill.
    let circle = bullet(page, "Irene Adler");
    assert_eq!(size(&circle), (5.76, 5.76), "a circle 0.36em across");
    let top = circle.iter().map(|f| f[1]).fold(f32::MAX, f32::min);
    let middle = top + 0.36 * 16.0 / 2.0;
    let across = circle.iter().filter(|f| f[1] <= middle && middle < f[1] + f[3]).count();
    assert_eq!(across, 2, "a ring, not a disc: its middle row is two fills");
    let square = bullet(page, "The photograph");
    assert_eq!(square.len(), 1, "one fill");
    assert_eq!(size(&square), (4.9, 4.9), "a square 0.85 of a disc across");
}

/// The fills left of the first char of `line` on `page`, on that line: its bullet.
fn bullet(page: &Page, line: &str) -> Vec<[f32; 4]> {
    let at = page.lines().position(|l| l == line).unwrap();
    let start = page.text.lines().take(at).map(|l| l.chars().count() + 1).sum::<usize>();
    let [x, y, _, h] = page.rects[start];
    page.fills
        .iter()
        .copied()
        .filter(|f| f[0] + f[2] <= x && f[1] > y && f[1] < y + h)
        .collect()
}

/// The width and height of `fills`' bounding box, to a hundredth of a point.
fn size(fills: &[[f32; 4]]) -> (f32, f32) {
    let left = fills.iter().map(|f| f[0]).fold(f32::MAX, f32::min);
    let right = fills.iter().map(|f| f[0] + f[2]).fold(0.0, f32::max);
    let top = fills.iter().map(|f| f[1]).fold(f32::MAX, f32::min);
    let bottom = fills.iter().map(|f| f[1] + f[3]).fold(0.0, f32::max);
    let round = |v: f32| (v * 100.0).round() / 100.0;
    (round(right - left), round(bottom - top))
}

#[test]
fn list_marker_is_not_page_text() {
    // #155's decision 3: the page text, and so copy and anchors, has the items' text only. An
    // item with no text draws no marker (nor lends it to the next line), but counts.
    let bytes = xhtml(
        "",
        "<ol start=\"7\"><li>Seven.</li><li></li><li>Nine.</li></ol><ul><li>Bullet.</li></ul>",
    );
    let chapter = support::chapter(&bytes, VIEWPORT);
    let page = &chapter.pages()[0];
    assert_eq!(page.lines().collect::<Vec<_>>(), ["Seven.", "Nine.", "Bullet."]);
    assert_eq!(page.rects.len(), page.text.chars().count());
    for s in &page.segments {
        assert_eq!(s.source.start, 0, "each line's source starts at its item's text");
    }
    // The numbers are drawn, as runs with no source text.
    let markers: Vec<_> = page.runs.iter().filter(|r| r.source.is_empty()).collect();
    assert_eq!(markers.len(), 2, "“7.” and “9.”");
    assert!(!page.fills.is_empty(), "the bullet");
}

#[test]
fn table_rows_linearize_with_cell_gap() {
    let tree = support::blocks(&fixture("table.xhtml"));
    let rows: Vec<_> = tree.text_blocks().into_iter().filter(|b| b.tag == "tr").collect();
    let texts: Vec<_> = rows.iter().map(|b| b.text.as_str()).collect();
    let gap = CELL_GAP;
    assert_eq!(
        texts,
        [
            format!("No.{gap}Story"),
            format!("I.{gap}A Scandal in Bohemia"),
            format!("II.{gap}The Red-Headed League"),
            // An empty cell adds no second gap.
            format!("III.{gap}A Case of Identity"),
            // The row whose cell holds paragraphs is a container; its first cell is text.
            "IV.".to_owned(),
            format!("XII.{gap}The Adventure of the Copper Beeches"),
        ]
    );
    // The gap maps to the next cell's first source char: in `<td>II.</td><td>The Red…`, the
    // `T` (char 3 of the row's source); in `<td>I.</td>\n<td> A Scandal…`, the space the second
    // cell opens with (after the row's newline, `I.` and the newline between the cells).
    let gap_source = |row: &ook_layout::TextBlock| row.source[row.text.chars().position(|c| c == gap).unwrap()];
    assert_eq!(gap_source(rows[2]), 3);
    assert_eq!(gap_source(rows[1]), 4);
    // A cell that opens with a line break starts on a line of its own: no gap is left waiting
    // to open that line.
    let bytes = xhtml(
        "",
        "<table><tr><td>V.</td><td><br/>The Five Orange Pips</td></tr></table>",
    );
    let br = support::blocks(&bytes);
    assert_eq!(br.text_blocks()[0].text, "V.\nThe Five Orange Pips");
    // The caption comes before the rows.
    assert_eq!(tree.text_blocks()[1].text, "The Adventures of Sherlock Holmes");
}

#[test]
fn float_stays_in_flow() {
    // `float` is ignored (#155): the floated paragraph stays where it is in the text, at the
    // column's left edge like its neighbours, and nothing overlaps.
    let bytes = xhtml(
        "p { text-indent: 0 } .right { float: right; width: 30% } .left { float: left; clear: both }",
        r#"<p>Before.</p><p class="right">Floated right.</p><p class="left">Floated left.</p><p>After.</p>"#,
    );
    let chapter = support::chapter(&bytes, VIEWPORT);
    let page = &chapter.pages()[0];
    assert_eq!(
        page.lines().collect::<Vec<_>>(),
        ["Before.", "Floated right.", "Floated left.", "After."]
    );
    let starts: Vec<[f32; 4]> = page.segments.iter().map(|s| page.rects[s.text.start]).collect();
    assert!(
        starts.iter().all(|r| r[0] == starts[0][0]),
        "all at the left edge: {starts:?}"
    );
    assert!(
        starts.windows(2).all(|w| w[1][1] >= w[0][1] + w[0][3] - 0.01),
        "one under another"
    );
}

/// Every text rect and fill of `chapter` lies inside the page's content area.
fn on_the_page(chapter: &Chapter, what: &str) {
    for (i, page) in chapter.pages().iter().enumerate() {
        let (left, right) = (PAGE_GUTTER, page.width - PAGE_GUTTER);
        let rects = page.rects.iter().filter(|r| r[2] > 0.0);
        for r in rects.chain(&page.fills) {
            assert!(
                r[0] >= left - 0.01
                    && r[0] + r[2] <= right + 0.01
                    && r[1] >= PAGE_GUTTER - 0.01
                    && r[1] + r[3] <= content_bottom(page) + 0.01,
                "{what}, page {}: {r:?} off the content area",
                i + 1
            );
        }
    }
}

#[test]
fn edges_are_clamped_together() {
    // ADR-0002: each side's margin, border and padding, with its ancestors', come to at most a
    // third of the column; and the open boxes' top edges to a third of the page, as do their
    // bottom edges. So text keeps a third of the column and a third of the page, and nothing
    // runs off it.
    let viewport = Viewport {
        width: 600.0,
        height: 600.0,
    };
    let column = 600.0 - 2.0 * PAGE_GUTTER;
    let third_page = (600.0 - 2.0 * PAGE_GUTTER) / 3.0;
    let plain = support::chapter(&xhtml("", "<p>Wide.</p>"), viewport);
    let x0 = plain.pages()[0].rects[0][0];

    // Sideways: a left margin, border and padding of 50em each, nested in a 50em padding.
    let bytes = xhtml(
        ".outer { padding: 0 50em } .wide { margin-left: 50em; border-left: 50em solid; padding: 0 50em }",
        &format!(r#"<div class="outer"><div class="wide">{}</div></div>"#, paragraphs(1)),
    );
    let chapter = support::chapter(&bytes, viewport);
    let page = &chapter.pages()[0];
    let inset = page.rects[0][0] - x0;
    assert!(
        (inset - column / 3.0).abs() < 0.01,
        "inset by {inset}, not a third of {column}"
    );
    on_the_page(&chapter, "sideways");
    let widest = page
        .segments
        .iter()
        .map(|s| page.rects[s.text.end - 1][0] + page.rects[s.text.end - 1][2] - page.rects[s.text.start][0])
        .fold(0.0, f32::max);
    assert!(
        widest > column / 3.0 * 0.8,
        "the text keeps a third of the column: {widest}"
    );
    assert!(
        page.fills.is_empty(),
        "the outer padding took the whole third: no border is left"
    );

    // Down: a page's worth of padding and border, top and bottom.
    let bytes = xhtml(
        ".deep { padding: 100em; border: 100em solid }",
        &format!(r#"<div class="deep">{}</div>"#, paragraphs(3)),
    );
    let chapter = support::chapter(&bytes, viewport);
    let deep = chapter.pages()[0].rects[0][1] - PAGE_GUTTER;
    assert!(
        (deep - third_page).abs() < 0.01,
        "a top edge of {deep}, not a third of the page"
    );
    assert!(
        chapter.pages().len() <= 4,
        "{} pages for three paragraphs",
        chapter.pages().len()
    );
    on_the_page(&chapter, "down");

    // Deep nesting: 25 bordered, padded, spaced blockquotes, whose edges and margins come to
    // more than the page: a fresh page drops the margins above its first line.
    let body = format!(
        "{}{}{}",
        "<blockquote>".repeat(25),
        paragraphs(6),
        "</blockquote>".repeat(25)
    );
    let style = "blockquote { border: 1px solid; padding: 12px 1px; margin: 30px 1px }";
    let viewport = Viewport {
        width: 400.0,
        height: 500.0,
    };
    on_the_page(&support::chapter(&xhtml(style, &body), viewport), "nested");
}

#[test]
fn side_border_keeps_margins_collapsing() {
    // A box with a left border only (a common blockquote style) has no top or bottom edge, so
    // its margins and its first and last children's collapse as they would without the border;
    // the border runs from its first line's top to its last line's bottom.
    let body = |style: &str| {
        format!(
            r#"<p>Before.</p><blockquote style="margin: 1em 0;{style}"><p style="margin: 2em 0">Inside.</p></blockquote><p>After.</p>"#
        )
    };
    let plain = support::chapter(&xhtml("p { margin: 0 }", &body("")), VIEWPORT);
    let bordered = support::chapter(&xhtml("p { margin: 0 }", &body(" border-left: 2px solid")), VIEWPORT);
    let (plain, page) = (&plain.pages()[0], &bordered.pages()[0]);
    let tops = |page: &Page| page.rects.iter().map(|r| r[1]).collect::<Vec<_>>();
    assert_eq!(
        tops(page),
        tops(plain),
        "the lines fall where they do without the border"
    );
    let line = page.lines().position(|l| l == "Inside.").unwrap();
    let start = page
        .text
        .lines()
        .take(line)
        .map(|l| l.chars().count() + 1)
        .sum::<usize>();
    let [_, y, _, h] = page.rects[start];
    assert_eq!(page.fills.len(), 1, "the left border alone");
    let [_, top, width, height] = page.fills[0];
    assert_eq!((top, width), (y, 2.0));
    assert!((height - h).abs() < 0.01, "the border is {height} tall, the line {h}");
}

#[test]
fn box_opens_with_its_first_line() {
    // A bordered box whose content starts with an `hr` keeps its top edge and the `hr` with its
    // first line: wherever the page breaks, no page shows the box with no text in it.
    let style = ".box { border: 2px solid; padding: 6px }";
    let body = format!(r#"{}<div class="box"><hr/><p>Inside the box.</p></div>"#, paragraphs(3));
    let bytes = xhtml(style, &body);
    let mut split = 0;
    for height in (200..420).step_by(2) {
        let viewport = Viewport {
            width: 400.0,
            height: height as f32,
        };
        let chapter = support::chapter(&bytes, viewport);
        for (i, page) in chapter.pages().iter().enumerate() {
            let borders = horizontal_borders(page);
            if borders.is_empty() {
                continue;
            }
            split += usize::from(i > 0);
            let (top, bottom) = (borders[0][1], borders[borders.len() - 1][1]);
            let text_inside = page
                .rects
                .iter()
                .any(|r| r[2] > 0.0 && r[1] > top && r[1] + r[3] < bottom);
            assert!(text_inside, "height {height}, page {}: the box has no text", i + 1);
        }
    }
    assert!(split > 10, "the box starts a later page at many heights, only {split}");
}
