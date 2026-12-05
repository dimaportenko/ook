//! Edge rules from #13 and #14, one example each.

mod support;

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
    let pages = support::pages(&xhtml("", &body), viewport);
    assert!(pages.len() > 2, "the headings span several pages, got {}", pages.len());
    for (i, page) in pages.iter().enumerate() {
        let first_line_top = page.rects[0][1];
        assert_eq!(first_line_top, PAGE_GUTTER, "page {} starts below the gutter", i + 1);
    }
}
