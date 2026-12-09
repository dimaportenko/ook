//! Edge rules from #13 and #14, one example each.

use crate::support;

use ook_core::TextAnchor;
use ook_layout::{PAGE_GUTTER, Viewport};

fn xhtml(doctype: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>{doctype}<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

fn texts(bytes: &[u8]) -> Vec<String> {
    support::blocks(bytes)
        .text_blocks()
        .iter()
        .map(|b| b.text.clone())
        .collect()
}

#[test]
fn entities_decode_before_parse() {
    // HTML's named entities aren't defined in XML; the pre-pass makes them parse.
    let doc = xhtml("", "<p>caf&eacute;&nbsp;&mdash; &ldquo;tea&rdquo; &amp; &#x41;&lt;</p>");
    assert_eq!(texts(&doc), ["caf\u{e9}\u{a0}\u{2014} \u{201c}tea\u{201d} & A<"]);
}

#[test]
fn doctype_is_accepted() {
    // Every Project Gutenberg book has one; roxmltree rejects it unless DTDs are allowed (#14).
    let doctype =
        r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">"#;
    assert_eq!(texts(&xhtml(doctype, "<p>Hello.</p>")), ["Hello."]);
}

#[test]
fn top_margin_dropped_at_page_top() {
    // Headings carry a top margin in the RS defaults. Twenty of them fill several small pages,
    // and every page still starts right at the top gutter.
    let body: String = (1..=20).map(|i| format!("<h2>Part {i}</h2>")).collect();
    let viewport = Viewport {
        width: 400.0,
        height: 300.0,
    };
    let chapter = support::chapter(&xhtml("", &body), viewport);
    let pages = chapter.pages();
    assert!(pages.len() > 2, "the headings span several pages, got {}", pages.len());
    for (i, page) in pages.iter().enumerate() {
        let first_line_top = page.rects[0][1];
        assert_eq!(first_line_top, PAGE_GUTTER, "page {} starts below the gutter", i + 1);
    }
}

/// Twenty headings, each followed by text that's in the source but not rendered, over several
/// small pages; then one more hidden element at the very end.
fn hidden_between_headings() -> ook_layout::Chapter {
    let body: String = (1..=20)
        .map(|i| format!("<h2>Part {i}</h2><noscript>hidden {i}</noscript>"))
        .collect();
    let viewport = Viewport {
        width: 400.0,
        height: 300.0,
    };
    let chapter = support::chapter(&xhtml("", &body), viewport);
    assert!(chapter.pages().len() > 2, "{} pages", chapter.pages().len());
    chapter
}

fn anchor(path: &[u32], offset: usize) -> TextAnchor {
    TextAnchor {
        path: path.to_vec(),
        offset,
    }
}

/// The page whose lines include `line`.
fn page_with(chapter: &ook_layout::Chapter, line: &str) -> usize {
    chapter
        .pages()
        .iter()
        .position(|p| p.lines().any(|l| l == line))
        .unwrap_or_else(|| panic!("no page shows {line:?}"))
}

#[test]
fn anchor_in_non_rendered_content_resolves_forward() {
    let chapter = hidden_between_headings();
    // `<noscript>hidden i</noscript>` is element 2i - 1 (1-based i); its next rendered char
    // starts "Part i+1", wherever that falls, including the top of the next page.
    for i in 1..20u32 {
        let hidden = anchor(&[2 * i - 1], 3);
        let next = page_with(&chapter, &format!("Part {}", i + 1));
        assert_eq!(chapter.page_of(&hidden), next, "{hidden}");
        // So is a char past the end of a heading's own text.
        let past = anchor(&[2 * i - 2], 1_000);
        assert_eq!(chapter.page_of(&past), next, "{past}");
    }
}

#[test]
fn anchor_past_end_is_last_page() {
    let chapter = hidden_between_headings();
    let last = chapter.pages().len() - 1;
    // Past the end of the last heading's text, and in hidden text after the last heading.
    assert_eq!(chapter.page_of(&anchor(&[38], 10_000)), last);
    assert_eq!(chapter.page_of(&anchor(&[39], 2)), last);
}

#[test]
fn unresolvable_anchor_is_chapter_start() {
    let chapter = hidden_between_headings();
    // No element 99 in <body>, and a heading has no child elements.
    for missing in [anchor(&[99], 0), anchor(&[30, 0], 0), anchor(&[4, 2, 57], 153)] {
        assert_eq!(chapter.page_of(&missing), 0, "{missing}");
    }
}

/// pg1661's spine 2, "I. A SCANDAL IN BOHEMIA", laid out at `viewport`.
fn scandal_in_bohemia(viewport: Viewport) -> ook_layout::Chapter {
    let book = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    support::chapter(&book.content_document(2).unwrap(), viewport)
}

#[test]
fn fragment_resolves_to_element_page() {
    // The ToC's "III." under "I. A SCANDAL IN BOHEMIA" points at `#pgepubid00005`, the
    // `<h3>III.</h3>` deep in the story: it lands on the page showing that heading, not the
    // chapter start, at a phone's and a laptop's page.
    let viewports = [
        Viewport {
            width: 390.0,
            height: 844.0,
        },
        Viewport {
            width: 1280.0,
            height: 800.0,
        },
    ];
    let mut pages = Vec::new();
    for viewport in viewports {
        let chapter = scandal_in_bohemia(viewport);
        let anchor = chapter
            .fragment_anchor("pgepubid00005")
            .expect("the id is in the document");
        let page = chapter.page_of(&anchor);
        assert_eq!(page, page_with(&chapter, "III."), "{viewport:?}");
        assert!(page > 0, "{viewport:?}: III. is not the chapter start");
        pages.push((page, chapter.pages().len()));
    }
    assert_ne!(
        pages[0].0, pages[1].0,
        "III. lands on a different page at each viewport"
    );
    assert_ne!(pages[0].1, pages[1].1, "the two viewports paginate differently");
}

#[test]
fn missing_fragment_goes_to_document_start() {
    let chapter = hidden_between_headings();
    assert_eq!(chapter.fragment_anchor("no-such-id"), None);
    // The documented fallback (#17): the document start, page 0.
    let landing = chapter.landing(Some("no-such-id"));
    assert_eq!(landing, TextAnchor::default());
    assert_eq!(chapter.page_of(&landing), 0);
}
