//! A selection as a range of text anchors (#219, slice 9; ADR-0003's addendum): a place in a
//! page's text maps to an anchor through the page's segments, the end is exclusive, and nothing
//! the source doesn't have is counted: a soft wrap, a `<br/>`, the hyphen drawn at a soft-hyphen
//! break. And #167: a justified line's trailing space stays inside the column.

use crate::support;

use ook_core::TextAnchor;
use ook_layout::{Chapter, Page, SOFT_HYPHEN, Viewport};
use support::drawn_hyphen;

/// A column 192 pt wide (the gutter is 24 pt): a paragraph of long words breaks often.
const NARROW: Viewport = Viewport {
    width: 240.0,
    height: 860.0,
};
const COLUMN_RIGHT: f32 = 216.0;

const TEXT: &str = "The Time Traveller (for so it will be convenient to speak of him) was expounding a \
    recondite matter to us. His grey eyes shone and twinkled, and his usually pale face was flushed \
    and animated.";

fn chapter(style: &str, body: &str, viewport: Viewport) -> Chapter {
    let bytes = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en"><head><title>t</title><style>p {{ text-indent: 0 }} {style}</style></head><body>{body}</body></html>"#
    );
    support::chapter(bytes.as_bytes(), viewport)
}

fn anchor(path: &[u32], offset: usize) -> TextAnchor {
    TextAnchor {
        path: path.to_vec(),
        offset,
    }
}

/// The anchors of `from` up to `to`, each the byte where its text starts in `page`.
fn range(page: &Page, from: &str, to: &str) -> (TextAnchor, TextAnchor) {
    let start = page.text.find(from).expect(from);
    let end = start + page.text[start..].find(to).expect(to) + to.len();
    page.selection_anchors(start, end).expect("a range")
}

#[test]
fn offset_maps_to_anchor_through_segments() {
    // Source text of the first paragraph: `Alpha   beta <em>gam  ma</em> delta` (the collapsed
    // runs of spaces keep one space: `Alpha beta gam ma delta`), then a second paragraph with a
    // `<br/>`, in an `h1` before them both.
    let chapter = chapter(
        "",
        "<h1>Title</h1><p>Alpha   beta <em>gam  ma</em> delta</p><p>one<br/>two</p>",
        NARROW,
    );
    let page = &chapter.pages()[0];
    assert!(page.text.contains("Alpha beta gam ma delta"), "{:?}", page.text);
    // A word after collapsed spaces: `b` is the 9th char of the source (offset 8); the end is
    // one past `a`, the source's 13th char.
    assert_eq!(range(page, "beta", "beta"), (anchor(&[1], 8), anchor(&[1], 12)));
    // One char is a range: `b` alone, from its anchor to the next one.
    let b = page.text.find("beta").unwrap();
    assert_eq!(
        page.selection_anchors(b, b + 1),
        Some((anchor(&[1], 8), anchor(&[1], 9)))
    );
    // Through the `em`'s collapsed double space (offsets 16 and 17 hold one space): the last `a`
    // is at 19, so the end after `ma` is 20.
    assert_eq!(range(page, "gam", "ma"), (anchor(&[1], 13), anchor(&[1], 20)));
    // Across blocks: from the heading's `T` to the second paragraph's `o` (its first char's
    // path is `/2`).
    let all = page.selection_anchors(0, page.text.find("one").unwrap() + 1).unwrap();
    assert_eq!(all, (anchor(&[0], 0), anchor(&[2], 1)));
    // A `<br/>` is no source char: starting on it starts at `two`, ending after it ends after
    // `one`.
    let br = page.text.find("one\n").unwrap() + 3;
    let two = page.text.find("two").unwrap();
    assert_eq!(page.selection_anchors(br, two + 3).unwrap().0, anchor(&[2], 3));
    assert_eq!(page.selection_anchors(br - 3, br + 1).unwrap().1, anchor(&[2], 3));
    // Only newlines, or an empty range, hold no char.
    assert_eq!(page.selection_anchors(br, br + 1), None);
    assert_eq!(page.selection_anchors(2, 2), None);
}

#[test]
fn range_skips_soft_breaks_and_drawn_hyphens() {
    let chapter = chapter("p { hyphens: auto }", &format!("<p>{TEXT}</p>"), NARROW);
    let page = &chapter.pages()[0];
    assert!(!page.text.contains(SOFT_HYPHEN));
    let mut hyphenated = 0;
    for (line, pair) in page.segments.windows(2).enumerate() {
        let (a, b) = (&pair[0], &pair[1]);
        // The line's whole text, then the next line's whole text.
        let (_, a_end) = page.selection_anchors(a.text.start, a.text.end).unwrap();
        let (b_start, _) = page.selection_anchors(b.text.start, b.text.end).unwrap();
        // The soft wrap between them isn't counted, either way round: starting on it starts at
        // the next line, ending after it ends at the line's last char.
        assert_eq!(
            page.selection_anchors(a.text.end, b.text.end).unwrap().0,
            b_start,
            "line {line}"
        );
        assert_eq!(
            page.selection_anchors(a.text.start, b.text.start).unwrap().1,
            a_end,
            "line {line}"
        );
        // Nothing falls between the lines: a wrap at a space ends after it, and a wrap at a soft
        // hyphen has no source char for its hyphen, drawn or not.
        assert_eq!(a_end, b_start, "line {line}");
        hyphenated += usize::from(drawn_hyphen(page, a).is_some());
    }
    assert!(hyphenated >= 2, "a hyphen is drawn on {hyphenated} lines");
    // The paragraph, whole: its source's first char to one past its last.
    let (from, to) = page.selection_anchors(0, page.text.len()).unwrap();
    assert_eq!((from, to), (anchor(&[0], 0), anchor(&[0], TEXT.chars().count())));
}

#[test]
fn justified_line_trailing_space_stays_in_column() {
    // #167: on a justified line the trailing space before the wrap started at the column's edge
    // and ran ~3 pt past it, and a selection across such lines painted that box.
    let chapter = chapter("p { text-align: justify }", &format!("<p>{TEXT}</p>"), NARROW);
    let page = &chapter.pages()[0];
    let mut trailing = 0;
    for s in &page.segments {
        let first = page.text[..s.text.start].chars().count();
        let n = page.text[s.text.clone()].chars().count();
        for (c, r) in page.text[s.text.clone()].chars().zip(&page.rects[first..first + n]) {
            assert!(r[0] + r[2] <= COLUMN_RIGHT + 0.01, "{c:?} reaches {}", r[0] + r[2]);
            trailing += usize::from(c == ' ');
        }
    }
    assert!(trailing >= 3, "{trailing} lines wrap at a space");
}

#[test]
fn overlong_word_last_char_box_is_clamped_to_the_column() {
    // A word wider than the column overflows it, so its last char starts past the edge: the
    // clamp leaves it a box on the edge with no width, never a negative one (#167).
    let word = "Supercalifragilisticexpialidocious".repeat(2);
    let chapter = chapter("", &format!("<p>Short {word} end.</p>"), NARROW);
    let page = &chapter.pages()[0];
    let ends: Vec<_> = page
        .segments
        .iter()
        .map(|s| page.rects[page.text[..s.text.end].chars().count() - 1])
        .collect();
    assert!(
        ends.iter().any(|r| r[0] >= COLUMN_RIGHT - 0.01),
        "a last char starts at the edge: {ends:?}"
    );
    for r in ends {
        assert!(r[2] >= 0.0 && r[0] + r[2] <= COLUMN_RIGHT + 0.01, "{r:?}");
    }
}
