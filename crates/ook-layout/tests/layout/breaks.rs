//! Where pages break (#13, slice 6's #158): `orphans` and `widows`, forced breaks
//! (`break-before`/`-after` and the legacy `page-break-*`), `avoid` (headings keep with their
//! text), `break-inside: avoid`, and no empty page. One example per rule, mostly on the
//! `breaks` and `widows-orphans` fixtures, whose paragraphs are sized to land on the page edges
//! at the snapshot viewport; then every rule's invariants at many page heights.

use crate::support;

use ook_layout::style::Break;
use ook_layout::{Chapter, PAGE_GUTTER, Page, Viewport};
use support::{VIEWPORT, fixture, invariants};

fn xhtml(style: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><style>{style}</style></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// `bytes` with `style` added after its own styles, so it wins over them.
fn restyled(bytes: &[u8], style: &str) -> Vec<u8> {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("</head>", &format!("<style>{style}</style></head>"))
        .into_bytes()
}

/// A paragraph of public-domain text (PG #1661): eight lines on a 400pt-wide page.
const PARAGRAPH: &str = "<p>To Sherlock Holmes she is always the woman. I have seldom heard him mention her under \
    any other name. In his eyes she eclipses and predominates the whole of her sex. It was not that he felt any \
    emotion akin to love for Irene Adler. All emotions, and that one particularly, were abhorrent to his cold, \
    precise but admirably balanced mind.</p>";

/// The same text, abridged: seven lines on a 400pt-wide page.
const SEVEN: &str = "<p>To Sherlock Holmes she is always the woman. I have seldom heard him mention her under \
    any other name. In his eyes she eclipses and predominates the whole of her sex. It was not that he felt any \
    emotion akin to love for Irene Adler. All emotions were abhorrent to him.</p>";

/// A three-line paragraph on a 400pt-wide page: too short to split under the RS defaults.
const SHORT: &str = "<p>He was, I take it, the most perfect reasoning and observing machine that the world has \
    seen.</p>";

fn at(height: u32) -> Viewport {
    Viewport {
        width: 400.0,
        height: height as f32,
    }
}

/// Where a text block is split across a page break: the page it starts on (0-based), its
/// index, and how many of its lines are at that page's foot and at the next page's top.
#[derive(Debug, PartialEq)]
struct Split {
    page: usize,
    block: usize,
    foot: usize,
    top: usize,
}

fn splits(chapter: &Chapter) -> Vec<Split> {
    let pages = chapter.pages();
    let mut out = Vec::new();
    for (i, pair) in pages.windows(2).enumerate() {
        let block = pair[0].segments.last().unwrap().block;
        let top = pair[1].segments.iter().take_while(|s| s.block == block).count();
        if top > 0 {
            let foot = pair[0].segments.iter().rev().take_while(|s| s.block == block).count();
            out.push(Split {
                page: i,
                block,
                foot,
                top,
            });
        }
    }
    out
}

/// The page whose first line is `line`.
fn page_starting(chapter: &Chapter, line: &str) -> usize {
    chapter
        .pages()
        .iter()
        .position(|p| p.lines().next() == Some(line))
        .unwrap_or_else(|| panic!("no page starts with {line:?}"))
}

/// The pages that show lines of text block `block`.
fn pages_of(chapter: &Chapter, block: usize) -> Vec<usize> {
    let pages = chapter.pages().iter().enumerate();
    pages
        .filter(|(_, p)| p.segments.iter().any(|s| s.block == block))
        .map(|(i, _)| i)
        .collect()
}

/// Each page's lines.
fn lines(chapter: &Chapter) -> Vec<Vec<String>> {
    let pages = chapter.pages().iter();
    pages.map(|p| p.lines().map(str::to_owned).collect()).collect()
}

/// The index of the first text block whose text starts with `start`.
fn block_starting(bytes: &[u8], start: &str) -> usize {
    let tree = support::blocks(bytes);
    tree.text_blocks()
        .iter()
        .position(|b| b.text.starts_with(start))
        .unwrap_or_else(|| panic!("no block starts with {start:?}"))
}

#[test]
fn widows_and_orphans_respected() {
    // At the snapshot viewport, a greedy break would leave one line of a paragraph at the foot
    // of page 1 and one at the top of page 4; under the RS defaults every split paragraph has at
    // least two lines on each side.
    let bytes = fixture("widows-orphans.xhtml");
    let greedy = support::chapter(&restyled(&bytes, "html { orphans: 1; widows: 1 }"), VIEWPORT);
    let greedy = splits(&greedy);
    assert!(greedy.iter().any(|s| s.page == 0 && s.foot == 1), "{greedy:?}");
    assert!(greedy.iter().any(|s| s.page == 2 && s.top == 1), "{greedy:?}");
    let chapter = support::chapter(&bytes, VIEWPORT);
    let split = splits(&chapter);
    assert!(!split.is_empty());
    for s in &split {
        assert!(s.foot >= 2 && s.top >= 2, "{s:?}");
    }
    // The paragraph left with one line on page 1 moves whole to page 2: it has three.
    let orphan = &greedy[0];
    assert_eq!(pages_of(&chapter, orphan.block), [1], "{orphan:?}");

    // At many page heights, every split keeps two lines a side, so a paragraph of three lines
    // never splits.
    let bytes = xhtml("", &format!("{PARAGRAPH}{SHORT}").repeat(6));
    let mut checked = 0;
    for height in (150..700).step_by(7) {
        let chapter = support::chapter(&bytes, at(height));
        for s in splits(&chapter) {
            assert!(s.foot >= 2 && s.top >= 2, "height {height}: {s:?}");
            assert!(s.block % 2 == 0, "height {height}: a three-line paragraph split: {s:?}");
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} splits");
}

#[test]
fn author_orphans_override_rs_default() {
    // The fixture's `p.three { orphans: 3 }` paragraph: the RS defaults alone leave two of its
    // lines at the foot of page 2; its own rule moves it whole to page 3.
    let bytes = fixture("widows-orphans.xhtml");
    let three = block_starting(&bytes, "“My dear fellow, I know you well");
    assert_eq!(support::blocks(&bytes).text_blocks()[three].style.orphans, 3);
    let default = support::chapter(&restyled(&bytes, "p.three { orphans: 2 }"), VIEWPORT);
    let split = splits(&default);
    assert!(
        split.contains(&Split {
            page: 1,
            block: three,
            foot: 2,
            top: split.iter().find(|s| s.block == three).map_or(0, |s| s.top),
        }),
        "{split:?}"
    );
    let chapter = support::chapter(&bytes, VIEWPORT);
    assert_eq!(pages_of(&chapter, three), [2]);

    // A count of no lines isn't one: `orphans: 0` is dropped, and the inherited 2 stands.
    let tree = support::blocks(&xhtml("p { orphans: 0; widows: 0 }", SHORT));
    let style = &tree.text_blocks()[0].style;
    assert_eq!((style.orphans, style.widows), (2, 2));

    // Both inherit, and both are the book's to set: at many heights, no split leaves fewer.
    let bytes = xhtml("body { orphans: 3; widows: 4 }", &PARAGRAPH.repeat(8));
    let mut checked = 0;
    for height in (150..700).step_by(7) {
        for s in splits(&support::chapter(&bytes, at(height))) {
            assert!(s.foot >= 3 && s.top >= 4, "height {height}: {s:?}");
            checked += 1;
        }
    }
    assert!(checked > 50, "only {checked} splits");
}

#[test]
fn orphans_count_the_lines_on_their_page() {
    // `orphans` counts a block's lines on the page the break ends, not since the block began.
    // On pages two lines tall, a seven-line paragraph under `orphans: 3; widows: 2` can't keep
    // either rule everywhere: each page is filled, and only the last line is left alone. (Were
    // the lines on earlier pages counted, every break but the last would keep `orphans`, and
    // the third page would be left with one line to keep `widows`.)
    let bytes = xhtml("p { orphans: 3; widows: 2 }", SEVEN);
    assert_eq!(support::chapter(&bytes, at(400)).pages()[0].segments.len(), 7);
    let chapter = support::chapter(&bytes, at(100));
    let counts: Vec<usize> = chapter.pages().iter().map(|p| p.segments.len()).collect();
    assert_eq!(counts, [2, 2, 2, 1]);
}

#[test]
fn break_after_avoid_on_headings() {
    // The RS defaults keep each heading with the first two lines of the text after it: no page
    // ends with a heading, and the heading's page shows those lines. Without the rule, some
    // heights would end a page with one.
    let body: String = (1..=8)
        .map(|i| format!("<h3>Part {i}</h3>{PARAGRAPH}{SHORT}"))
        .collect();
    let bytes = xhtml("", &body);
    let free = restyled(&bytes, "h3 { break-after: auto }");
    let mut stranded = 0;
    for height in (150..700).step_by(5) {
        let ends_with_heading = |chapter: &Chapter| {
            let pages = chapter.pages();
            pages[..pages.len() - 1]
                .iter()
                .filter(|p| p.lines().last().unwrap().starts_with("Part "))
                .count()
        };
        stranded += ends_with_heading(&support::chapter(&free, at(height)));
        let chapter = support::chapter(&bytes, at(height));
        assert_eq!(ends_with_heading(&chapter), 0, "height {height}");
        for page in chapter.pages() {
            let lines: Vec<&str> = page.lines().collect();
            if let Some(h) = lines.iter().position(|l| l.starts_with("Part ")) {
                assert!(lines.len() >= h + 3, "height {height}: {lines:?}");
            }
        }
    }
    assert!(stranded > 10, "only {stranded} pages would end with a heading");
}

#[test]
fn forced_break_starts_new_page() {
    // In the fixture, `.end { break-after: page }` ends page 1, and the heading after it starts
    // page 2 at the top, its margin dropped.
    let bytes = fixture("breaks.xhtml");
    let chapter = support::chapter(&bytes, VIEWPORT);
    let part = page_starting(&chapter, "I.");
    assert_eq!(part, 1);
    let page = &chapter.pages()[part];
    assert_eq!(page.rects[0][1], PAGE_GUTTER, "the heading's top margin is dropped");
    let end = block_starting(&bytes, "“A certain selection");
    assert_eq!(chapter.pages()[0].segments.last().unwrap().block, end);

    // Every page value forces one break, before or after.
    for value in ["page", "left", "right", "recto", "verso", "always"] {
        for (before, after) in [
            (format!("break-before: {value}"), String::new()),
            (String::new(), format!("break-after: {value}")),
        ] {
            let body = format!(r#"<p style="{after}">One.</p><p style="{before}">Two.</p><p>Three.</p>"#);
            let chapter = support::chapter(&xhtml("", &body), VIEWPORT);
            assert_eq!(
                lines(&chapter),
                [vec!["One."], vec!["Two.", "Three."]],
                "{before}{after}"
            );
        }
    }
}

#[test]
fn legacy_page_break_properties_map() {
    // `page-break-*` computes to the `break-*` value it maps to, and breaks the same way.
    let pairs = [
        ("page-break-before: always", "break-before: page"),
        ("page-break-before: left", "break-before: page"),
        ("page-break-before: right", "break-before: page"),
        ("page-break-before: avoid", "break-before: avoid"),
        ("page-break-after: always", "break-after: page"),
        ("page-break-after: avoid", "break-after: avoid"),
        ("page-break-inside: avoid", "break-inside: avoid"),
        ("page-break-before: auto", "break-before: auto"),
    ];
    for (legacy, modern) in pairs {
        let doc = |style: &str| {
            xhtml(
                &format!("div {{ {style} }} h3 {{ break-after: auto }}"),
                &format!("{PARAGRAPH}<div>{SHORT}{SHORT}</div>{PARAGRAPH}"),
            )
        };
        let (old, new) = (doc(legacy), doc(modern));
        assert_eq!(
            support::blocks(&old).to_string(),
            support::blocks(&new).to_string(),
            "{legacy}"
        );
        for height in [200, 300] {
            let (a, b) = (support::chapter(&old, at(height)), support::chapter(&new, at(height)));
            assert_eq!(lines(&a), lines(&b), "{legacy} at {height}");
        }
    }
    let tree = support::blocks(&xhtml("p { page-break-after: always }", "<p>One.</p>"));
    assert_eq!(tree.text_blocks()[0].style.break_after, Break::Page);

    // In the fixture: `page-break-before: always` starts page 4, and `page-break-after: always`
    // ends it.
    let bytes = fixture("breaks.xhtml");
    let chapter = support::chapter(&bytes, VIEWPORT);
    let two = page_starting(&chapter, "II.");
    assert_eq!(two, 3);
    let after = block_starting(&bytes, "“I have seen those symptoms");
    assert_eq!(chapter.pages()[two].segments.last().unwrap().block, after);
}

#[test]
fn break_inside_avoid_moves_block_when_it_fits() {
    // In the fixture, the kept block (four short paragraphs) would cross from page 2 to 3; it
    // moves whole to page 3.
    let bytes = fixture("breaks.xhtml");
    let first = block_starting(&bytes, "He held out his snuffbox");
    let kept = first..first + 4;
    let free = support::chapter(&restyled(&bytes, ".kept { break-inside: auto }"), VIEWPORT);
    assert_eq!(pages_of(&free, kept.start), [1]);
    assert_eq!(pages_of(&free, kept.end - 1), [2]);
    let chapter = support::chapter(&bytes, VIEWPORT);
    for block in kept {
        assert_eq!(pages_of(&chapter, block), [2], "block {block}");
    }

    // At many heights: a kept paragraph, and a kept box of three, are on one page whenever they
    // fit on one.
    let body = format!(
        r#"{PARAGRAPH}<p class="kept">{}</p>{SHORT}<div class="kept">{SHORT}{SHORT}{SHORT}</div>{PARAGRAPH}"#,
        &PARAGRAPH[3..PARAGRAPH.len() - 4]
    );
    let bytes = xhtml(".kept { break-inside: avoid; border: 1px solid; padding: 4px }", &body);
    let mut moved = 0;
    for height in (150..700).step_by(5) {
        let chapter = support::chapter(&bytes, at(height));
        let free = support::chapter(&restyled(&bytes, ".kept { break-inside: auto }"), at(height));
        for kept in [1..2, 3..6] {
            let mut pages: Vec<usize> = kept.clone().flat_map(|b| pages_of(&chapter, b)).collect();
            pages.dedup();
            let alone = support::chapter(
                &xhtml(
                    ".kept { border: 1px solid; padding: 4px }",
                    if kept.len() == 1 {
                        &body[PARAGRAPH.len()..body.find(SHORT).unwrap()]
                    } else {
                        &body[body.find("<div").unwrap()..body.rfind(PARAGRAPH).unwrap()]
                    },
                ),
                at(height),
            );
            if alone.pages().len() == 1 {
                assert_eq!(pages.len(), 1, "height {height}: blocks {kept:?} on pages {pages:?}");
                let mut was: Vec<usize> = kept.clone().flat_map(|b| pages_of(&free, b)).collect();
                was.dedup();
                moved += usize::from(was.len() > 1);
            }
        }
    }
    assert!(moved > 10, "the rule moved a kept block at only {moved} heights");
}

#[test]
fn break_inside_avoid_splits_block_taller_than_page() {
    // In the fixture, the letter (`page-break-inside: avoid`, taller than a page) splits where
    // it stands, as it would without the rule.
    let bytes = fixture("breaks.xhtml");
    let free = restyled(&bytes, ".letter { page-break-inside: auto }");
    let chapter = support::chapter(&bytes, VIEWPORT);
    assert_eq!(lines(&chapter), lines(&support::chapter(&free, VIEWPORT)));
    let letter = block_starting(&bytes, "“To the Leadenhall Street");
    let pages = pages_of(&chapter, letter);
    assert!(
        chapter.pages()[pages[0]].segments[0].block < letter,
        "the letter starts below other text"
    );

    // At many heights, a kept box three pages tall lays out as an unkept one, the anonymous text
    // it opens with too: `break-inside` isn't inherited.
    let body = format!(
        r#"{PARAGRAPH}<div class="kept">{}{}</div>{PARAGRAPH}"#,
        &PARAGRAPH[3..PARAGRAPH.len() - 4],
        PARAGRAPH.repeat(12)
    );
    let bytes = xhtml(".kept { break-inside: avoid }", &body);
    let free = restyled(&bytes, ".kept { break-inside: auto }");
    for height in (150..700).step_by(9) {
        let (kept, free) = (
            support::chapter(&bytes, at(height)),
            support::chapter(&free, at(height)),
        );
        assert!(kept.pages().len() >= 3, "height {height}");
        assert_eq!(lines(&kept), lines(&free), "height {height}");
    }

    // So does a kept box shorter than a page but not with the edges of the box around it,
    // which reopen on every page it's on: here a padded quote's take a quarter of the page, and
    // the kept box more than the rest.
    let mut beside = 0;
    for height in (330..700).step_by(9) {
        // Three-line paragraphs, 67.2pt each, past three quarters of the page.
        let content = height as f32 - 2.0 * PAGE_GUTTER;
        let rows = (0.75 * content / 67.2) as usize + 1;
        let body = format!(
            r#"<blockquote style="padding: {}px 0">{SHORT}<div class="kept">{}</div></blockquote>"#,
            0.125 * content,
            SHORT.repeat(rows)
        );
        let bytes = xhtml(".kept { break-inside: avoid }", &body);
        let free = restyled(&bytes, ".kept { break-inside: auto }");
        let (kept, free) = (
            support::chapter(&bytes, at(height)),
            support::chapter(&free, at(height)),
        );
        assert_eq!(lines(&kept), lines(&free), "height {height}");
        // Were the edges left out, it would fit, and move off the page it starts on.
        let start = pages_of(&kept, 1)[0];
        beside += usize::from(kept.pages()[start].segments.iter().any(|s| s.block == 0));
    }
    assert!(
        beside > 10,
        "the kept box starts beside the text before it at only {beside} heights"
    );
}

#[test]
fn marker_moves_with_its_item() {
    // An item moved to the next page by a break rule takes its marker along: each item's first
    // line has its bullet beside it, and every bullet is beside a line of its page.
    let item = format!("<li>{}</li>", &SHORT[3..SHORT.len() - 4]);
    let bytes = xhtml("", &format!("<ul>{}</ul>", item.repeat(12)));
    let greedy = restyled(&bytes, "html { orphans: 1; widows: 1 }");
    let mut moved = 0;
    for height in (150..500).step_by(7) {
        let chapter = support::chapter(&bytes, at(height));
        // Where a greedy break would split a three-line item, the rules move it whole.
        moved += splits(&support::chapter(&greedy, at(height))).len();
        for (i, page) in chapter.pages().iter().enumerate() {
            let beside = |f: &[f32; 4], r: &[f32; 4]| f[1] >= r[1] && f[1] + f[3] <= r[1] + r[3];
            for f in &page.fills {
                let line = page.rects.iter().any(|r| r[3] > 0.0 && beside(f, r));
                assert!(line, "height {height}, page {}: a bullet {f:?} beside no line", i + 1);
            }
            for s in page.segments.iter().filter(|s| s.source.start == 0) {
                let r = page.rects[s.text.start];
                let bullet = page.fills.iter().any(|f| beside(f, &r));
                assert!(bullet, "height {height}, page {}: an item with no bullet", i + 1);
            }
        }
    }
    assert!(moved > 10, "items moved at only {moved} breaks");
}

#[test]
fn empty_page_from_forced_breaks_skipped() {
    // A break before the chapter's first line, two meeting (after one block, before the next,
    // and before a box and its first child), and one after the last line: no page is empty. A
    // box's `break-after` is its own, not its children's.
    let body = r#"<p style="break-before: page">A</p><p style="break-after: page">B</p><p style="break-before: page">C</p><div style="break-before: page; border: 1px solid"><p style="page-break-before: always">D</p></div><div style="break-after: page"><p>E</p><p>F</p></div><p style="break-after: page">G</p>"#;
    let chapter = support::chapter(&xhtml("", body), VIEWPORT);
    assert_eq!(
        lines(&chapter),
        [vec!["A", "B"], vec!["C"], vec!["D", "E", "F"], vec!["G"]]
    );
    // The box opens at the top of its page.
    let page = &chapter.pages()[2];
    assert_eq!(page.fills.iter().map(|f| f[1]).fold(f32::MAX, f32::min), PAGE_GUTTER);

    // Nor are a box's forced breaks the anonymous text's beside its blocks.
    let tree = support::blocks(&xhtml(
        "",
        r#"<div style="break-before: page; break-after: page">Before.<p>Inside.</p>After.</div>"#,
    ));
    for block in tree.text_blocks() {
        let style = &block.style;
        assert_eq!(
            (style.break_before, style.break_after),
            (Break::Auto, Break::Auto),
            "{}",
            block.text
        );
    }

    // In the fixture: the story's `break-before` at the chapter's start adds no page, and the
    // `break-after`/`break-before` pair breaks once.
    let chapter = support::chapter(&fixture("breaks.xhtml"), VIEWPORT);
    assert_eq!(chapter.pages()[0].lines().next(), Some("III."));
    assert_eq!(page_starting(&chapter, "I."), 1);
}

#[test]
fn avoid_yields_rather_than_empty_page() {
    // Forty headings in a row, each kept with the next, are taller than a page: the avoids
    // yield where the page is full, so the pages fill as if there were none, and no page is
    // empty.
    let headings: String = (1..=40).map(|i| format!("<h3>Part {i}</h3>")).collect();
    let bytes = xhtml("", &headings);
    let free = restyled(&bytes, "h3 { break-after: auto }");
    for height in (120..700).step_by(11) {
        let chapter = support::chapter(&bytes, at(height));
        assert!(chapter.pages().len() > 1, "height {height}");
        invariants::pages_tile_the_chapter(&chapter, &support::blocks(&bytes)).unwrap();
        assert_eq!(
            lines(&chapter),
            lines(&support::chapter(&free, at(height))),
            "height {height}"
        );
    }

    // Twenty kept three-line paragraphs, each kept with the next, then a paragraph. The chain's
    // avoids yield where its pages are full, so those pages are as they'd be with no avoid. When
    // no break keeps every rule, `orphans` yields before an `avoid` (CSS Fragmentation 3 §4.4),
    // so the chain's last `avoid` holds: its page ends on the chain's last line only when the
    // paragraph's first line doesn't fit under it.
    let chain = format!(r#"<p class="chain">{}</p>"#, &SHORT[3..SHORT.len() - 4]).repeat(20);
    let bytes = xhtml(
        ".chain { break-after: avoid; break-inside: avoid }",
        &format!("{chain}{PARAGRAPH}"),
    );
    let free = restyled(&bytes, ".chain { break-after: auto; break-inside: auto }");
    let mut held = 0;
    for height in (120..700).step_by(11) {
        let chapter = support::chapter(&bytes, at(height));
        invariants::pages_tile_the_chapter(&chapter, &support::blocks(&bytes)).unwrap();
        let last = pages_of(&chapter, 19)[0];
        let unkept = support::chapter(&free, at(height));
        let (kept, free_lines) = (lines(&chapter), lines(&unkept));
        assert_eq!(kept[..last], free_lines[..last], "height {height}");
        let page = &chapter.pages()[last];
        if page.segments.last().unwrap().block == 19 {
            let bottom = page.rects.iter().map(|r| r[1] + r[3]).fold(0.0, f32::max);
            assert!(
                bottom + 22.4 > page.height - PAGE_GUTTER,
                "height {height}: the chain ends its page with room for a line under it"
            );
        } else {
            // With no avoid, this page would end on the chain.
            held += usize::from(unkept.pages()[last].segments.last().unwrap().block == 19);
        }
    }
    assert!(held > 5, "the last avoid held over a lone line at only {held} heights");
}

/// Every visible char's rect and every fill of `page` is inside its content area. (A justified
/// line's trailing space has a rect just past the column's end: it draws nothing.)
fn on_the_page(page: &Page) -> bool {
    let (left, right) = (PAGE_GUTTER - 0.01, page.width - PAGE_GUTTER + 0.01);
    let (top, bottom) = (PAGE_GUTTER - 0.01, page.height - PAGE_GUTTER + 0.01);
    let chars = page.text.chars().zip(&page.rects);
    let rects = chars.filter(|(c, r)| !c.is_whitespace() && r[2] > 0.0).map(|(_, r)| r);
    rects
        .chain(&page.fills)
        .all(|r| r[0] >= left && r[0] + r[2] <= right && r[1] >= top && r[1] + r[3] <= bottom)
}

#[test]
fn break_rules_hold_at_every_page_height() {
    // Both fixtures, and every rule at once inside bordered, padded boxes (forced breaks inside
    // and around boxes, kept boxes, headings kept with boxed text, rules no page can satisfy),
    // at page heights from one line up: the walk ends, no page is empty, the pages tile the
    // chapter and map to their anchors, and nothing runs off a page but a line alone on it.
    let boxed = xhtml(
        "blockquote { border: 2px solid; padding: 6px; margin: 1em 1em } .kept { break-inside: avoid } \
         .forced { break-before: page } .after { break-after: page } body { orphans: 3; widows: 3 }",
        &format!(
            r#"<h2>One</h2><blockquote><h3>Inside</h3>{PARAGRAPH}<p class="forced">{}</p>{SHORT}<hr/></blockquote>
            <div class="kept"><blockquote>{SHORT}{PARAGRAPH}</blockquote><h3 class="after">Kept heading</h3></div>
            <h3>Two</h3><h3>Three</h3><blockquote class="kept"><p style="break-before: avoid">{}</p>{SHORT}</blockquote>
            <blockquote class="forced after"><blockquote class="forced">{SHORT}</blockquote></blockquote><hr/>"#,
            &SHORT[3..SHORT.len() - 4],
            &PARAGRAPH[3..PARAGRAPH.len() - 4]
        ),
    );
    let documents = [
        ("breaks", fixture("breaks.xhtml")),
        ("widows-orphans", fixture("widows-orphans.xhtml")),
        ("boxed", boxed),
    ];
    for (name, bytes) in &documents {
        let blocks = support::blocks(bytes);
        // Densely where pages are a few lines tall, then sparsely.
        for height in (60..300).step_by(11).chain((300..1000).step_by(47)) {
            // A narrow and a wide column, in turn.
            let width = if height % 2 == 0 { 300.0 } else { 600.0 };
            let viewport = Viewport {
                width,
                height: height as f32,
            };
            let chapter = support::chapter(bytes, viewport);
            let what = format!("{name} at {width}×{height}");
            invariants::pages_tile_the_chapter(&chapter, &blocks).unwrap_or_else(|e| panic!("{what}: {e}"));
            invariants::page_of_anchor_of_is_identity(&chapter).unwrap_or_else(|e| panic!("{what}: {e}"));
            // Only a line taller than what's left of the page (the open boxes' edges take up to
            // two thirds) can run off it, and then it's alone there.
            for (i, page) in chapter.pages().iter().enumerate() {
                let alone = page.segments.len() == 1;
                assert!(on_the_page(page) || alone, "{what}: page {} runs off", i + 1);
            }
        }
    }
}
