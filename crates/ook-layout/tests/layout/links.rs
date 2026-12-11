//! Link regions (#181): an `a[href]` marks its text, and each page gets one region per link on
//! it, a piece per line it covers there.

use crate::support;

use ook_layout::{LinkRegion, Page, Viewport};
use support::{BookDocument, VIEWPORT, chapter, chapter_with, dump_pages};

/// The text of each of `region`'s pieces on `page`.
fn pieces<'p>(page: &'p Page, region: &LinkRegion) -> Vec<&'p str> {
    region
        .fragments
        .iter()
        .map(|f| &page.text[f.text.clone().expect("a text link has a text range")])
        .collect()
}

/// A narrow page, for links that wrap.
const NARROW: Viewport = Viewport {
    width: 320.0,
    height: 600.0,
};

/// A link that wraps has one piece per line, each its line's part of the link's text, with its
/// rect around that part's chars: the half on the second line isn't dead.
#[test]
fn link_regions_cover_each_line_of_a_wrapped_link() {
    let doc = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
        <p>He said that<a href="notes.xhtml#n1"> the strangest and most unique things are very
        often connected not with the larger but with the smaller crimes</a>, and so on: <a
        href="notes.xhtml#n1">a second link</a>.</p>
        </body></html>"#;
    let chapter = chapter(doc, NARROW);
    let page = &chapter.pages()[0];
    // Two links to one place are two regions: a region is one `a`.
    let [region, second] = &page.links[..] else {
        panic!("two link regions: {:?}", page.links);
    };
    assert_eq!(pieces(page, second), ["a second link"]);
    assert_eq!(*second.path, [0, 1]);
    assert_eq!(region.href, "notes.xhtml#n1");
    assert_eq!(*region.path, [0, 0]);
    let lines: Vec<&str> = page.lines().collect();
    let pieces = pieces(page, region);
    assert!(pieces.len() >= 3, "the link wraps over three lines or more: {lines:#?}");
    assert_eq!(
        pieces.join(" "),
        "the strangest and most unique things are very often connected not with the larger but with \
         the smaller crimes"
    );
    for (k, (piece, f)) in pieces.iter().zip(&region.fragments).enumerate() {
        let text = f.text.clone().unwrap();
        let line = page
            .segments
            .iter()
            .find(|s| s.text.contains(&text.start))
            .expect("its line");
        assert!(line.text.end >= text.end, "piece {k} stays on its line");
        assert!(page.text[line.text.clone()].contains(piece));
        // Its rect is the union of its chars' boxes.
        let first = page.text[..text.start].chars().count();
        let boxes = &page.rects[first..first + piece.chars().count()];
        let left = boxes.iter().map(|b| b[0]).fold(f32::MAX, f32::min);
        let right = boxes.iter().map(|b| b[0] + b[2]).fold(f32::MIN, f32::max);
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let rect = [f.rect[0], f.rect[0] + f.rect[2]];
        assert!(
            near(rect, [left, right]),
            "piece {k}'s rect: {rect:?}, its chars' {:?}",
            [left, right]
        );
        let rows = [f.rect[1], f.rect[3]];
        assert!(
            near(rows, [boxes[0][1], boxes[0][3]]),
            "piece {k} is its line tall: {rows:?}"
        );
    }
    // The pieces stack, a line apart.
    assert!(
        region
            .fragments
            .windows(2)
            .all(|w| w[1].rect[1] >= w[0].rect[1] + w[0].rect[3] - 0.01)
    );
}

/// A break rule that moves the break back a line (`widows`) moves that line's link pieces with
/// it: a link across the moved line keeps only its earlier piece on the first page, and a link
/// on the moved line alone has no region there.
#[test]
fn link_pieces_move_with_a_line_a_break_rule_moves() {
    // Six lines; a page holds five, and `widows: 2` moves the fifth to the next page.
    let doc = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>One<br/>Two<br/>Three<br/>
        <a href="across.xhtml">Four<br/>Five</a> <a href="moved.xhtml">and more</a><br/>Six</p>
        </body></html>"#;
    let short = Viewport {
        width: 320.0,
        height: 170.0,
    };
    let chapter = chapter(doc, short);
    let [first, second] = chapter.pages() else {
        panic!(
            "two pages: {:?}",
            chapter.pages().iter().map(|p| &p.text).collect::<Vec<_>>()
        );
    };
    assert_eq!(second.lines().collect::<Vec<_>>(), ["Five and more", "Six"]);
    let regions = |page: &Page| -> Vec<(String, String)> {
        page.links
            .iter()
            .map(|r| (r.href.clone(), pieces(page, r).join("|")))
            .collect()
    };
    let region = |href: &str, text: &str| (href.to_owned(), text.to_owned());
    assert_eq!(regions(first), [region("across.xhtml", "Four")]);
    assert_eq!(
        regions(second),
        [region("across.xhtml", "Five"), region("moved.xhtml", "and more")]
    );
}

/// An `a` around blocks, or one that is a block, links all of their text (a contents list's
/// rows often are).
#[test]
fn link_around_blocks_links_their_text() {
    let doc = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
        <a href="one.xhtml"><p>Chapter One</p><p>Chapter Two</p></a>
        <a href="three.xhtml" style="display: block">Chapter Three</a>
        </body></html>"#;
    let chapter = chapter(doc, NARROW);
    let page = &chapter.pages()[0];
    let regions: Vec<(&str, Vec<&str>)> = page.links.iter().map(|r| (r.href.as_str(), pieces(page, r))).collect();
    assert_eq!(
        regions,
        [
            ("one.xhtml", vec!["Chapter One", "Chapter Two"]),
            ("three.xhtml", vec!["Chapter Three"])
        ]
    );
}

/// A link a page break cuts has a region on each page, with the same target, and its pieces
/// there are the link's text in order. The page is 30 pt taller than the snapshots' since the
/// chapter's ornament draws (#182): its 30 pt pushed the break a line up, past the link.
#[test]
fn link_split_across_pages_has_a_region_on_each() {
    let d = BookDocument::open("links.epub", "epub/text/chapter-1.xhtml");
    let viewport = Viewport {
        height: VIEWPORT.height + 30.0,
        ..VIEWPORT
    };
    let chapter = chapter_with(d.document(), &d.book, viewport);
    let pages = chapter.pages();
    let regions: Vec<(usize, &LinkRegion)> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.links.iter().map(move |r| (i, r)))
        .filter(|(_, r)| r.href == "endnotes.xhtml#note-3")
        .collect();
    let [(before, first), (after, second)] = regions[..] else {
        panic!("the link has a region on each of two pages: {regions:?}");
    };
    assert_eq!(after, before + 1);
    assert_eq!(first.path, second.path);
    let text: Vec<&str> = pieces(&pages[before], first)
        .into_iter()
        .chain(pieces(&pages[after], second))
        .collect();
    assert_eq!(
        text.join(" "),
        "the strangest and most unique things are very often connected not with the larger but with \
         the smaller crimes"
    );
}

/// `links.epub`'s documents' pages with their link regions: where each link's pieces fall is a
/// reviewable text diff.
#[test]
fn links_epub() {
    let mut out = String::new();
    for href in ["contents", "chapter-1", "chapter-2", "endnotes"] {
        let d = BookDocument::open("links.epub", &format!("epub/text/{href}.xhtml"));
        let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
        out.push_str(&format!("=== {href}\n{}", dump_pages(chapter.pages())));
    }
    support::snapshot!("links_epub", out);
}
