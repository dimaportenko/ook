//! Author styles (slice 6, #156): where a book's styles come from, the #14 pre-passes, and the
//! cascade's origins under the reading settings (ADR-0002). One example per rule; the fixtures'
//! snapshots (`block_tree`, `pages`) show them together on real sheets.

use crate::support;

use ook_core::{ReadingSettings, Theme};
use ook_layout::prepass::{FontFaceRule, font_faces, prepass};
use ook_layout::style::{ComputedStyle, TextAlign};
use ook_layout::{
    BlockTree, ContentDocument, NoResources, Page, RasterContext, ReaderEngine, ResourceResolver, Stylesheet, raster,
};
use support::Files;

/// A content document at `text/chapter.xhtml` with `head` and `body`.
fn xhtml(head: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title>{head}</head><body>{body}</body></html>"#
    )
    .into_bytes()
}

fn tree(bytes: &[u8], resources: &dyn ResourceResolver, settings: &ReadingSettings) -> BlockTree {
    let document = ContentDocument {
        href: "text/chapter.xhtml",
        bytes,
    };
    ReaderEngine::new()
        .blocks(document, resources, settings)
        .expect("the document parses")
}

/// The styles of the text blocks, by their text.
fn styles(bytes: &[u8], resources: &dyn ResourceResolver) -> Vec<(String, ComputedStyle)> {
    styles_under(bytes, resources, &ReadingSettings::default())
}

fn styles_under(
    bytes: &[u8],
    resources: &dyn ResourceResolver,
    settings: &ReadingSettings,
) -> Vec<(String, ComputedStyle)> {
    tree(bytes, resources, settings)
        .text_blocks()
        .iter()
        .map(|b| (b.text.clone(), b.style.clone()))
        .collect()
}

fn style_of(styles: &[(String, ComputedStyle)], text: &str) -> ComputedStyle {
    styles
        .iter()
        .find(|(t, _)| t == text)
        .unwrap_or_else(|| panic!("no block {text:?}"))
        .1
        .clone()
}

/// One sheet at `css/style.css`, linked from the document.
fn sheet(css: &str) -> Files {
    Files(vec![("css/style.css", css.to_owned())])
}

const LINK: &str = r#"<link rel="stylesheet" type="text/css" href="../css/style.css"/>"#;

/// Whitespace collapsed, for comparing the pre-passes' output.
fn squeeze(css: &str) -> String {
    css.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn author_important_loses_to_reading_settings() {
    // A book that sets its own body size, even `!important`, and an absolute heading size:
    // the reader's size wins on both, and the heading keeps only the RS defaults' 1.6em of it.
    let files = sheet(
        "p { font-size: 3em !important } h1 { font-size: 40px !important } html, body { font-size: 10px !important }",
    );
    let settings = ReadingSettings {
        font_size: 150,
        line_height: 180,
        ..ReadingSettings::default()
    };
    let styles = styles_under(&xhtml(LINK, "<h1>Title</h1><p>Text.</p>"), &files, &settings);
    let body = 16.0 * 1.5;
    let (p, h1) = (style_of(&styles, "Text."), style_of(&styles, "Title"));
    assert_eq!((p.font_size, p.line_height), (body, 1.8));
    assert_eq!((h1.font_size, h1.line_height), (1.6 * body, 1.8));
}

#[test]
fn author_styles_cascade_in_origin_order() {
    let files = sheet(
        // An author rule beats an RS default however specific: `*` over the RS defaults' `h1`
        // and `p`.
        "* { font-weight: 300; text-indent: 0 }
         /* Author !important beats a more specific author rule, before it or after. */
         p { text-align: center !important }
         p.right { text-align: right }
         p.later { font-style: normal !important }
         p.later { font-style: italic }",
    );
    let body = r#"<h1>Heading</h1><p class="right">Right?</p><p class="later">Later?</p>"#;
    let styles = styles(&xhtml(LINK, body), &files);
    let (h1, right, later) = (
        style_of(&styles, "Heading"),
        style_of(&styles, "Right?"),
        style_of(&styles, "Later?"),
    );
    assert_eq!(h1.font_weight, 300, "author `*` beats the RS defaults' h1");
    assert_eq!(right.text_indent, 0.0, "author `*` beats the RS defaults' p");
    assert_eq!(
        right.text_align,
        TextAlign::Center,
        "author !important beats a more specific rule"
    );
    assert!(!later.italic, "author !important beats a later rule");
    // Same origin and importance: specificity, then source order.
    let files = sheet("p.tie { text-align: right } p.tie { text-align: center } p { text-align: end }");
    let tie = style_of(&styles_for(&files, r#"<p class="tie">Tie?</p>"#), "Tie?");
    assert_eq!(tie.text_align, TextAlign::Center, "the later of two equal rules wins");
    // Specificity counts across sheets: a linked `p.x` beats a later `<style>`'s `p`.
    let files = sheet("p.x { text-align: right }");
    let head = format!("{LINK}<style>p {{ text-align: center }}</style>");
    let x = style_of(
        &styles_under(
            &xhtml(&head, r#"<p class="x">X</p>"#),
            &files,
            &ReadingSettings::default(),
        ),
        "X",
    );
    assert_eq!(
        x.text_align,
        TextAlign::Right,
        "a more specific rule in an earlier sheet"
    );
}

fn styles_for(files: &Files, body: &str) -> Vec<(String, ComputedStyle)> {
    styles(&xhtml(LINK, body), files)
}

#[test]
fn link_style_and_import_all_apply() {
    let files = Files(vec![
        (
            "css/linked.css",
            "@import url(\"imported.css\"); p.a { text-align: center } p.d { text-align: right }".into(),
        ),
        (
            "css/imported.css",
            "p.b { font-style: italic } p.a { text-align: right }".into(),
        ),
        ("css/late.css", "p.d { text-align: center }".into()),
    ]);
    let head = r#"<link rel="stylesheet" href="../css/linked.css"/>
        <style type="text/css">p.c { font-weight: bold } p.d { text-align: justify }</style>
        <link rel="stylesheet" href="../css/late.css"/>"#;
    let body = r#"<p class="a">A</p><p class="b">B</p><p class="c">C</p><p class="d">D</p>"#;
    let styles = styles(&xhtml(head, body), &files);
    // The importing sheet's own rules come after the imported ones'.
    assert_eq!(style_of(&styles, "A").text_align, TextAlign::Center);
    assert!(style_of(&styles, "B").italic, "the @import applies");
    assert_eq!(style_of(&styles, "C").font_weight, 700, "the <style> applies");
    // Links and <style>s cascade in document order.
    assert_eq!(style_of(&styles, "D").text_align, TextAlign::Center);
}

#[test]
fn import_is_one_level_deep() {
    let files = Files(vec![
        ("css/style.css", "@import \"one.css\";".into()),
        (
            "css/one.css",
            "@import \"two.css\"; p.one { font-style: italic }".into(),
        ),
        ("css/two.css", "p { font-weight: bold }".into()),
    ]);
    let styles = styles_for(&files, r#"<p class="one">One</p>"#);
    let one = style_of(&styles, "One");
    assert!(one.italic, "the import applies");
    assert_eq!(one.font_weight, 400, "the import's own import doesn't");
}

#[test]
fn import_after_a_rule_is_ignored() {
    // CSS reads an @import only before any rule (@charset aside).
    let files = Files(vec![
        (
            "css/style.css",
            "@charset \"utf-8\"; @import \"early.css\"; p.a { font-weight: bold } @import \"late.css\";".into(),
        ),
        ("css/early.css", "p.a { font-style: italic }".into()),
        ("css/late.css", "p.a { text-align: center }".into()),
    ]);
    let a = style_of(&styles_for(&files, r#"<p class="a">A</p>"#), "A");
    assert!(a.italic, "the import before the rule applies");
    assert_ne!(a.text_align, TextAlign::Center, "the import after it doesn't");
}

#[test]
fn style_attribute_beats_author_sheets() {
    let files = sheet(
        "html body p#x.y { text-align: right }
         p.strong { text-align: right !important }
         p.both { text-align: right !important }",
    );
    let body = r#"<p id="x" class="y" style="text-align: center">Attribute</p>
        <p class="strong" style="text-align: center">Sheet important</p>
        <p class="both" style="text-align: center !important">Both important</p>"#;
    let styles = styles_for(&files, body);
    assert_eq!(style_of(&styles, "Attribute").text_align, TextAlign::Center);
    assert_eq!(style_of(&styles, "Sheet important").text_align, TextAlign::Right);
    assert_eq!(style_of(&styles, "Both important").text_align, TextAlign::Center);
}

#[test]
fn media_screen_unwrapped_and_print_dropped() {
    let css = "@media screen { p { a: 1 } }
        @media all { p { b: 2 } }
        @media print, screen { p { c: 3 } }
        @media SCREEN { p { d: 4 } }
        @media print { p { x: 1 } }
        @media all and (prefers-color-scheme: dark) { p { x: 2 } }
        @media screen and (min-width: 30em) { p { x: 3 } }
        @media only screen { p { f: 6 } }
        @media only print { p { x: 4 } }
        @media all and (prefers-color-scheme: dark) { @supports (display: block) { p { x: 5 } } }
        @media screen { @media print { p { x: 6 } } @supports (font-style: italic) { p { e: 5 } } }";
    assert_eq!(
        squeeze(&prepass(css)),
        "p{a: 1 ;} p{b: 2 ;} p{c: 3 ;} p{d: 4 ;} p{f: 6 ;} p{e: 5 ;}"
    );
}

#[test]
fn simple_supports_unwrapped() {
    let css = "@supports (font-size: 0) { h1 { a: 1 } }
        @supports(text-indent: 1em) { h1 { b: 2 } }
        @supports (DISPLAY: block) { h1 { c: 3 } }
        @supports not (display: grid) { h1 { x: 1 } }
        @supports (display: block) and (font-style: italic) { h1 { x: 2 } }
        @supports (display: block) or (font-style: italic) { h1 { x: 3 } }
        @supports (filter: invert(100%)) { h1 { x: 4 } }
        @supports selector(p > q) { h1 { x: 5 } }
        @namespace epub \"http://www.idpf.org/2007/ops\";
        @charset \"utf-8\";
        @import url(\"x.css\");
        @page { margin: 0 }
        @font-face { font-family: X; src: url(\"x.otf\") }
        @keyframes spin { from { a: b } }";
    assert_eq!(squeeze(&prepass(css)), "h1{a: 1 ;} h1{b: 2 ;} h1{c: 3 ;}");
}

/// #183: the pre-pass reads `@font-face` rules (and still drops them from the CSS): the family
/// unquoted, `src`'s `url(…)`s in order (`local()` and `format()` dropped), the weight (a range
/// takes its first value) and the style; at the top level and inside an `@media` or `@supports`
/// it unwraps. A rule with no family or no `url(…)` is dropped.
#[test]
fn font_face_rules_are_read() {
    let css = r#"@font-face { font-family: "Old Standard"; src: local("Old Standard"), url(fonts/a.woff2) format("woff2"), url('fonts/a.otf'); font-weight: bold; font-style: italic; unicode-range: U+0-7F; font-display: swap }
        @font-face { font-family: Plain; src: url( b.ttf ); font-weight: 300 700; font-style: oblique 10deg }
        @media screen { @font-face { font-family: 'In Media'; src: url(c.ttf) } }
        @media print { @font-face { font-family: Printed; src: url(d.ttf) } }
        @supports (font-size: 0) { @font-face { font-family: Supported; src: url(e.ttf) } }
        @font-face { font-family: Local; src: local(Arial) }
        @font-face { src: url(f.ttf) }
        p { font-family: Plain }"#;
    let face = |family: &str, sources: &[&str], weight: u16, italic: bool| FontFaceRule {
        family: family.to_owned(),
        sources: sources.iter().map(|s| s.to_string()).collect(),
        weight,
        italic,
    };
    assert_eq!(
        font_faces(css),
        [
            face("Old Standard", &["fonts/a.woff2", "fonts/a.otf"], 700, true),
            face("Plain", &["b.ttf"], 300, true),
            face("In Media", &["c.ttf"], 400, false),
            face("Supported", &["e.ttf"], 400, false),
        ]
    );
    assert_eq!(squeeze(&prepass(css)), "p{font-family: Plain ;}");
}

/// #183: a sheet's `@font-face` sources are zip paths, resolved against the sheet's own href
/// (percent-decoded); a web or `data:` URL drops out.
#[test]
fn font_face_sources_resolve_against_the_sheet() {
    let css = "@font-face { font-family: A; src: url(../fonts/My%20Face.otf), url(https://example.com/a.woff), url(data:font/woff2;base64,AAAA), url(/root.ttf) }";
    let sheet = Stylesheet::read("OEBPS/css/book.css", css.as_bytes());
    assert_eq!(sheet.faces()[0].sources, ["OEBPS/fonts/My Face.otf", "root.ttf"]);
}

#[test]
fn property_and_type_names_lowercased() {
    let css = "DIV.Note > P#Intro, EM[LANG=\"EN\"] + Span:First-Child { TEXT-ALIGN: CENTER; Font-Style:Italic }";
    assert_eq!(
        squeeze(&prepass(css)),
        "div.Note > p#Intro, em[LANG=\"EN\"] + span:First-Child{text-align: CENTER;font-style:Italic ;}"
    );
}

#[test]
fn broken_rule_drops_only_itself() {
    let files = sheet(
        "p.a { text-align: center }
         p.b { text-align: right; ]] color }
         p.c { font-style: italic }",
    );
    let styles = styles_for(&files, r#"<p class="a">A</p><p class="b">B</p><p class="c">C</p>"#);
    assert_eq!(style_of(&styles, "A").text_align, TextAlign::Center, "the rule before");
    assert!(style_of(&styles, "C").italic, "the rule after");
}

#[test]
fn missing_stylesheet_is_skipped() {
    let files = Files(vec![("css/there.css", "p { text-align: center }".into())]);
    let head = r#"<link rel="stylesheet" href="../css/missing.css"/><link rel="stylesheet" href="../css/there.css"/>"#;
    let bytes = xhtml(head, "<p>Text.</p>");
    assert_eq!(style_of(&styles(&bytes, &files), "Text.").text_align, TextAlign::Center);
    let document = ContentDocument {
        href: "text/chapter.xhtml",
        bytes: &bytes,
    };
    let chapter = support::chapter_with(document, &files, support::VIEWPORT);
    assert_eq!(chapter.pages()[0].lines().collect::<Vec<_>>(), ["Text."]);
}

#[test]
fn author_display_none_hides_text() {
    let files = sheet(".hidden { display: none } span.gone { display: none }");
    let body = r#"<p>Shown <span class="gone">not shown </span>text.</p><p class="hidden">Hidden.</p><div class="hidden"><p>Hidden too.</p></div><p>After.</p>"#;
    let bytes = xhtml(LINK, body);
    let texts: Vec<String> = styles(&bytes, &files).into_iter().map(|(t, _)| t).collect();
    assert_eq!(texts, ["Shown text.", "After."]);
    let document = ContentDocument {
        href: "text/chapter.xhtml",
        bytes: &bytes,
    };
    let chapter = support::chapter_with(document, &files, support::VIEWPORT);
    assert_eq!(
        chapter.pages()[0].lines().collect::<Vec<_>>(),
        ["Shown text.", "After."]
    );
}

#[test]
fn author_body_margins_ignored() {
    // Their padding and borders too (#157): they'd only move the page margins.
    let files = sheet(
        "html, body { margin: 0 30% !important; margin-left: 10em; padding: 2em; border: 1px solid } \
         p { margin-left: 2em }",
    );
    let bytes = xhtml(LINK, "<p>Text.</p>");
    let styled = tree(&bytes, &files, &ReadingSettings::default());
    assert_eq!(styled.body.style.margin, [0.0; 4]);
    assert_eq!(styled.body.style.padding, [0.0; 4]);
    assert_eq!(styled.body.style.border, [0.0; 4]);
    // The page starts where it would with no sheet at all, but for the p's own margin.
    let document = ContentDocument {
        href: "text/chapter.xhtml",
        bytes: &bytes,
    };
    let x = |resources: &dyn ResourceResolver| {
        support::chapter_with(document, resources, support::VIEWPORT).pages()[0].rects[0][0]
    };
    let p_margin = 2.0 * 16.0;
    assert_eq!(x(&files), x(&NoResources) + p_margin);
}

#[test]
fn raster_draws_fills() {
    // A 10 × 2.25 pt rule at scale 2: 20 px wide, 4 full rows and a half-covered fifth.
    let page = Page {
        width: 40.0,
        height: 20.0,
        runs: Vec::new(),
        fills: vec![[5.0, 4.0, 10.0, 2.25]],
        text: String::new(),
        rects: Vec::new(),
        soft_breaks: Vec::new(),
        segments: Vec::new(),
        links: Vec::new(),
        images: Vec::new(),
        missing: Vec::new(),
    };
    let r = raster(&page, 2.0, Theme::Day, &mut RasterContext::new(), &NoResources);
    let (paper, ink) = Theme::Day.colors();
    let px = |x: u32, y: u32| {
        let i = ((y * r.width + x) * 4) as usize;
        [r.rgba[i], r.rgba[i + 1], r.rgba[i + 2]]
    };
    for (x, y) in [(10, 8), (29, 8), (10, 11), (29, 11)] {
        assert_eq!(px(x, y), [ink[0], ink[1], ink[2]], "inside at {x},{y}");
    }
    for (x, y) in [(9, 8), (30, 8), (10, 7), (10, 13)] {
        assert_eq!(px(x, y), [paper[0], paper[1], paper[2]], "outside at {x},{y}");
    }
    let half = |p: u8, i: u8| (p as u32 + i as u32).div_ceil(2) as u8;
    let edge = px(10, 12);
    for c in 0..3 {
        assert!(
            edge[c].abs_diff(half(paper[c], ink[c])) <= 1,
            "the half-covered row: {edge:?}"
        );
    }
}
