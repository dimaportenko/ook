//! Books nested too deeply (#427): whatever a book holds, laying it out never overflows a stack,
//! which would close the app. Each test that would overflow without its guard runs in a process of
//! its own ([`survives`]), on half the 2 MiB stack the app's worker threads have.

use ook_core::xml::MAX_DEPTH;
use ook_core::{TextAnchor, Typography};
use ook_layout::{
    Chapter, ContentDocument, ImageBox, LayoutError, NoResources, ParseError, ReaderEngine, decode_image,
};
use ook_testkit::{nested, survives};

use crate::support::VIEWPORT;

const HALF_A_WORKERS_STACK: usize = 1 << 20;
const RECT: &str = r#"<rect width="9" height="9"/>"#;

fn document(head: &str, body: &str) -> String {
    format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><head>{head}</head><body>{body}</body></html>"#)
}

fn lay_out(xhtml: &str) -> Result<Chapter, LayoutError> {
    let mut engine = ReaderEngine::new();
    let document = ContentDocument {
        href: "c.xhtml",
        bytes: xhtml.as_bytes(),
    };
    let mut styled = engine.style(document, &NoResources)?;
    Ok(engine.restyle(&mut styled, &Typography::default(), VIEWPORT))
}

fn text(chapter: &Chapter) -> String {
    let segments = chapter
        .pages()
        .iter()
        .flat_map(|p| p.segments.iter().map(move |s| &p.text[s.text.clone()]));
    segments.collect::<Vec<_>>().join(" ")
}

fn svg(inside: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="40">{inside}</svg>"#
    )
}

fn draws(svg: &str) -> bool {
    decode_image(svg.as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40)).is_ok()
}

/// `n` elements, each made by `link(i)` with id `r{i}` and referring to `r{i + 1}`, drawn by `first`.
fn chain(n: usize, link: impl Fn(usize) -> String, first: &str) -> String {
    let links: String = (0..n).map(link).collect();
    svg(&format!("<defs>{links}</defs>{first}"))
}

fn patterns(n: usize) -> String {
    let link = |i| {
        format!(
            r##"<pattern id="r{i}" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="url(#r{})"/></pattern>"##,
            i + 1
        )
    };
    chain(n, link, r##"<rect width="9" height="9" fill="url(#r0)"/>"##)
}

/// Every kind of nesting a chapter can have, 3,000 deep: it lays out, with the text inside it.
#[test]
fn a_chapter_nested_past_any_stack_still_shows_its_text() {
    survives(
        "nesting::a_chapter_nested_past_any_stack_still_shows_its_text",
        HALF_A_WORKERS_STACK,
        || {
            for (open, close) in [
                ("<div>", "</div>"),
                ("<span>", "</span>"),
                ("<ul><li>", "</li></ul>"),
                ("<table><tr><td>", "</td></tr></table>"),
                (r#"<blockquote style="border: 1px solid">"#, "</blockquote>"),
                (r#"<div style="float: left">"#, "</div>"),
                (r##"<a href="#x">"##, "</a>"),
            ] {
                let deep = document("", &nested(open, close, 3_000, "in the deep"));
                let chapter = lay_out(&deep).expect("it lays out");
                assert!(text(&chapter).contains("in the deep"), "{open}");
            }
        },
    );
}

/// An inline SVG nested as deeply is flattened with its chapter, and the text after it is there.
#[test]
fn a_deep_inline_svg_leaves_the_rest_of_its_chapter() {
    survives(
        "nesting::a_deep_inline_svg_leaves_the_rest_of_its_chapter",
        HALF_A_WORKERS_STACK,
        || {
            for name in ["g", "unknown"] {
                let deep = svg(&nested(&format!("<{name}>"), &format!("</{name}>"), 50_000, RECT));
                let chapter = lay_out(&document("", &format!("{deep}<p>after</p>"))).expect("it lays out");
                assert!(text(&chapter).contains("after"));
            }
        },
    );
}

/// At the limit a chapter is read as written. One element deeper, that element alone is flattened
/// into its parent: its text, its id and what follows it are there, and an anchor taken in it is
/// found again at the next open.
#[test]
fn only_what_is_past_the_limit_is_flattened() {
    // `<html>`, `<body>` and the `<p>` are the other three.
    let at = |divs: usize| {
        let inside = r#"<p id="deep">one <b id="b">two</b><br/>three &amp; four</p>five"#;
        document("", &nested("<div>", "</div>", divs, inside))
    };
    let path = |depth: usize| vec![0u32; depth];

    let kept = lay_out(&at(MAX_DEPTH - 4)).unwrap();
    assert_eq!(kept.fragment_anchor("deep").unwrap().path, path(MAX_DEPTH - 3));
    assert_eq!(kept.fragment_anchor("b").unwrap().path, path(MAX_DEPTH - 2));

    let flat = lay_out(&at(MAX_DEPTH - 2)).unwrap();
    let words = |c: &Chapter| text(c).split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(words(&flat), words(&kept).replace("four five", "fourfive"));
    let (p, b) = (
        flat.fragment_anchor("deep").unwrap(),
        flat.fragment_anchor("b").unwrap(),
    );
    assert_eq!(p.path, path(MAX_DEPTH - 1), "inside the last element kept");
    assert_eq!(b.path[..MAX_DEPTH - 2], p.path[..MAX_DEPTH - 2], "beside it");

    let here = flat.anchor_of(0);
    assert_ne!(here, TextAnchor::default());
    assert_eq!(lay_out(&at(MAX_DEPTH - 2)).unwrap().line_of(&here), flat.line_of(&here));
}

/// Elements a DTD's entities expand to can't be flattened as text: past the limit the chapter
/// fails with an error, which shows as the failed chapter's page.
#[test]
fn nesting_inside_entities_is_an_error() {
    survives(
        "nesting::nesting_inside_entities_is_an_error",
        HALF_A_WORKERS_STACK,
        || {
            let entity = |n: usize| {
                let dtd = format!(r#"<!DOCTYPE html [<!ENTITY e "{}">]>"#, nested("<i>", "</i>", n, "x"));
                lay_out(&(dtd + &document("", "<p>&e;</p>")))
            };
            assert!(entity(20).is_ok());
            assert!(matches!(entity(5_000), Err(LayoutError::Parse(ParseError::TooDeep))));
        },
    );
}

/// `@media` blocks and selectors: one past the limit is dropped, and the rules beside it apply.
#[test]
fn deep_css_is_dropped_alone() {
    survives("nesting::deep_css_is_dropped_alone", HALF_A_WORKERS_STACK, || {
        let media = nested("@media all {", "}", 4_000, "p { color: red }");
        let faces = nested(
            "@media all {",
            "}",
            4_000,
            "@font-face { font-family: F; src: url(f.ttf) }",
        );
        let adjacent = "p+".repeat(9_000) + "p { display: none }";
        for (css, paragraphs) in [(media, 1), (faces, 1), (adjacent, 9_001)] {
            let head = format!("<style>{css} h1 {{ display: none }}</style>");
            let chapter = lay_out(&document(
                &head,
                &("<h1>hidden</h1>".to_owned() + &"<p>x</p>".repeat(paragraphs)),
            ));
            let text = text(&chapter.expect("it lays out"));
            assert!(!text.contains("hidden") && text.ends_with('x'));
        }
        assert_eq!(
            ook_layout::prepass::prepass(&nested("@media all {", "}", MAX_DEPTH - 1, "p{}")).trim(),
            "p{}"
        );
        assert_eq!(
            ook_layout::prepass::prepass(&nested("@media all {", "}", MAX_DEPTH, "p{}")).trim(),
            ""
        );
    });
}

/// An SVG too deep in any way is refused, as a corrupt one is: a cover then shows its placeholder,
/// where it would have closed the app at every launch.
#[test]
fn a_deep_svg_is_refused() {
    survives("nesting::a_deep_svg_is_refused", HALF_A_WORKERS_STACK, || {
        const N: usize = 1_500;
        let next = |i: usize| i + 1;
        let deep = [
            ("elements", svg(&nested("<g>", "</g>", N, RECT))),
            ("text", svg(&format!("<text>{}</text>", nested("<tspan>", "</tspan>", 3 * N, "x")))),
            ("patterns", patterns(N)),
            (
                "clip paths",
                chain(
                    N,
                    |i| format!(r##"<clipPath id="r{i}" clip-path="url(#r{})">{RECT}</clipPath>"##, next(i)),
                    r##"<rect width="9" height="9" clip-path="url('#r0')"/>"##,
                ),
            ),
            (
                "masks, by style",
                chain(
                    N,
                    |i| format!(r##"<mask id="r{i}" style="mask: url(#r{})">{RECT}</mask>"##, next(i)),
                    r##"<rect width="9" height="9" mask="url(#r0)"/>"##,
                ),
            ),
            (
                "markers, by a rule",
                chain(
                    N,
                    |i| {
                        let j = next(i);
                        format!(
                            r##"<style>.m{i} {{ marker-start: url(#r{j}) }}</style><marker id="r{i}"><path class="m{i}" d="M0 0L5 5"/></marker>"##
                        )
                    },
                    r##"<path d="M0 0L5 5" marker-start="url(#r0)"/>"##,
                )
                // One rule an element is quadratic to match: enough to overflow, no more.
                .replace("r999)", "none)"),
            ),
            (
                "filters",
                chain(
                    N,
                    |i| {
                        format!(
                            r##"<filter id="f{i}"><feImage xlink:href="#r{}"/></filter><g id="r{i}" filter="url(#f{i})">{RECT}</g>"##,
                            next(i)
                        )
                    },
                    r##"<use xlink:href="#r0"/>"##,
                ),
            ),
            (
                "patterns filled from outside",
                chain(
                    N,
                    |i| {
                        let j = next(i);
                        // By attribute and by style, in turn.
                        let fill = match i % 2 {
                            0 => format!(r##"fill="url(#r{j})""##),
                            _ => format!(r##"style="fill: url(#r{j})""##),
                        };
                        format!(
                            r##"<g {fill}><pattern id="r{i}" width="4" height="4" patternUnits="userSpaceOnUse">{RECT}</pattern></g>"##

                        )
                    },
                    r##"<rect width="9" height="9" fill="url(#r0)"/>"##,
                ),
            ),
            (
                "a selector",
                svg(&format!("<style>{}rect {{ fill: red }}</style>{}", "rect+".repeat(5 * N), RECT.repeat(5 * N + 1))),
            ),
        ];
        for (what, svg) in deep {
            assert!(!draws(&svg), "{what}");
        }
        let mut inner = svg(RECT);
        for _ in 0..500 {
            let data = inner
                .replace('%', "%25")
                .replace('#', "%23")
                .replace('"', "%22")
                .replace('<', "%3C");
            inner = svg(&format!(
                r#"<image width="9" height="9" xlink:href="data:image/svg+xml,{data}"/>"#
            ));
        }
        assert!(draws(&inner), "SVGs in an SVG: those past the first aren't read");
    });
}

/// What ordinary drawing programs write is under the limit, and still drawn.
#[test]
fn an_ordinary_svg_is_not_refused() {
    let shapes = r##"
        <style>.c { clip-path: url(#clip) }</style>
        <g fill="url(#grad)" class="c"><defs>
            <linearGradient id="base"><stop offset="0" stop-color="red"/></linearGradient>
            <linearGradient id="grad" xlink:href="#base"/>
            <rect id="shape" width="40" height="40"/>
            <clipPath id="clip"><use xlink:href="#shape"/></clipPath>
        </defs><a xlink:href="#self" id="self"><use xlink:href="#shape"/></a></g>"##;
    let raster = decode_image(svg(shapes).as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40)).unwrap();
    assert_eq!(raster.rgba[..4], [255, 0, 0, 255]);
    assert!(draws(&svg(&nested("<g>", "</g>", 60, RECT))));
    assert!(draws(&patterns(15)));
}

/// Everything at its limit at once, one inside the other: a chapter nested to the limit around an
/// SVG that goes as deep as one may, holding another that does. It fits in half a worker's stack,
/// in this unoptimised build too.
#[test]
fn every_limit_at_once_fits_in_half_a_workers_stack() {
    survives(
        "nesting::every_limit_at_once_fits_in_half_a_workers_stack",
        HALF_A_WORKERS_STACK,
        || {
            // The most patterns an SVG may have, one filled with the next.
            let most = (1..).take_while(|&n| draws(&patterns(n))).last().unwrap();
            assert!(most > 10);
            let data = patterns(most)
                .replace('#', "%23")
                .replace('"', "%22")
                .replace('<', "%3C");
            let image = format!(r#"<image width="9" height="9" xlink:href="data:image/svg+xml,{data}"/>"#);
            // The image in the last pattern, as far down as the SVG may have it.
            let most = (1..)
                .map(|n| patterns(n).replace(&format!(r##"fill="url(#r{n})"/>"##), &format!("/>{image}")))
                .take_while(|svg| draws(svg))
                .last()
                .unwrap();
            let chapter = document("", &nested("<div>", "</div>", MAX_DEPTH - 8, &(most + "<p>after</p>")));
            let chapter = lay_out(&chapter).expect("it lays out");
            assert_eq!(text(&chapter), "after");
            assert_eq!(chapter.pages().iter().flat_map(|p| &p.images).count(), 1);
        },
    );
}
