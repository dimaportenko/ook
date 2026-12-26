//! Books nested too deeply (#427): whatever a book holds, laying it out never overflows a stack,
//! which would close the app. Each test that would overflow without its guard runs in a process of
//! its own ([`survives`]), on half the 2 MiB stack the app's worker threads have.

use ook_core::{TextAnchor, Typography};
use ook_layout::parse::MAX_DEPTH;
use ook_layout::{Chapter, ContentDocument, ImageBox, LayoutError, NoResources, ReaderEngine, decode_image};
use ook_testkit::{nested, survives};
use resvg::{tiny_skia, usvg};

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

/// `n` patterns, each filled with the next, and the last with black.
fn patterns(n: usize) -> String {
    let link = |i| {
        format!(
            r##"<pattern id="r{i}" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="url(#r{})"/></pattern>"##,
            i + 1
        )
    };
    let last = format!("url(#r{n})");
    chain(n, link, r##"<rect width="9" height="9" fill="url(#r0)"/>"##).replace(&last, "black")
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

/// An inline SVG nested as deeply isn't drawn, and the text after it is there.
#[test]
fn a_deep_inline_svg_leaves_the_rest_of_its_chapter() {
    survives(
        "nesting::a_deep_inline_svg_leaves_the_rest_of_its_chapter",
        HALF_A_WORKERS_STACK,
        || {
            for (name, around) in [("g", 0), ("unknown", 0), ("g", MAX_DEPTH / 2)] {
                let label = "<text>label</text>";
                let deep = svg(&nested(&format!("<{name}>"), &format!("</{name}>"), 50_000, label));
                let inside = nested("<div>", "</div>", around, &deep) + "<p>after</p>";
                let chapter = lay_out(&document("", &inside)).expect("it lays out");
                assert_eq!(text(&chapter), "after");
            }
        },
    );
}

/// At the limit a chapter is read as written. Past it, only wrappers go: what they hold is laid out
/// as it was, with its links, ids and line breaks, and an anchor taken in it is found again at the
/// next open.
#[test]
fn only_wrappers_are_flattened() {
    // `<html>`, `<body>`, the `<p>` and what's in it are the other four.
    let at = |divs: usize| {
        let inside = [
            "<style>.none { display: none }</style><script>var no;</script>",
            r##"<p id="deep">one <b id="b">two</b> <a href="#x">three</a> &amp; <i>4 &lt; 5</i></p>"##,
            "<pre>five\nsix</pre><p class=\"none\">no</p><p>seven</p>",
        ]
        .concat();
        document("", &nested("<div>", "</div>", divs, &inside))
    };
    let path = |depth: usize| vec![0u32; depth];
    let lines = |c: &Chapter| {
        let segments =
            |p: &ook_layout::Page| -> Vec<_> { p.segments.iter().map(|s| p.text[s.text.clone()].to_owned()).collect() };
        c.pages().iter().map(segments).collect::<Vec<_>>()
    };

    let kept = lay_out(&at(MAX_DEPTH - 4)).unwrap();
    assert_eq!(kept.fragment_anchor("deep").unwrap().path.len(), MAX_DEPTH - 3);
    assert!(text(&kept).contains("4 < 5"));

    let flat = lay_out(&at(3 * MAX_DEPTH)).unwrap();
    assert_eq!(lines(&flat), lines(&kept));
    assert_eq!(flat.pages()[0].links.len(), 1);
    let deep = flat.fragment_anchor("deep").unwrap().path;
    assert_eq!(
        deep[..MAX_DEPTH / 2 - 2],
        path(MAX_DEPTH / 2 - 2)[..],
        "half the limit is as written"
    );
    assert!(deep.len() <= MAX_DEPTH - 3);

    let here = flat.fragment_anchor("b").unwrap();
    assert_ne!(here, TextAnchor::default());
    assert_eq!(lay_out(&at(3 * MAX_DEPTH)).unwrap().line_of(&here), flat.line_of(&here));
}

/// A flattened wrapper still breaks the text around it if it's a block, and only then.
#[test]
fn a_flattened_block_still_breaks_the_text_around_it() {
    let around = |tag: &str| {
        let deep = nested("<span>", "</span>", MAX_DEPTH, "three");
        let inside = format!("one<{tag}>two{deep}four</{tag}>five");
        text(&lay_out(&document("", &nested("<div>", "</div>", MAX_DEPTH, &inside))).unwrap())
    };
    assert_eq!(around("div"), "one twothreefour five");
    assert_eq!(around("span"), "onetwothreefourfive");
}

/// Elements a DTD's entities expand to are flattened as well.
#[test]
fn nesting_inside_entities_is_flattened() {
    survives(
        "nesting::nesting_inside_entities_is_flattened",
        HALF_A_WORKERS_STACK,
        || {
            let dtd = format!(
                r#"<!DOCTYPE html [<!ENTITY e "{}">]>"#,
                nested("<i>", "</i>", 5_000, "x")
            );
            let chapter = lay_out(&(dtd + &document("", "<p>&e; y</p>"))).expect("it lays out");
            assert_eq!(text(&chapter), "x y");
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

/// An SVG that nests, or refers from one thing to the next, past any thread's stack is drawn.
#[test]
fn a_deep_svg_is_drawn() {
    survives("nesting::a_deep_svg_is_drawn", HALF_A_WORKERS_STACK, || {
        const N: usize = 1_500;
        let next = |i: usize| i + 1;
        let deep = [
            ("elements", svg(&nested("<g>", "</g>", 1_000, RECT))),
            ("text", svg(&format!("<text>{}</text>", nested("<tspan>", "</tspan>", 20_000, "x")))),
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
                    400,
                    |i| {
                        format!(
                            r##"<filter id="f{i}"><feImage xlink:href="#r{}"/></filter><g id="r{i}">{}</g>"##,
                            next(i),
                            nested("<g>", "</g>", 40, &format!(r##"<g filter="url(#f{i})">{RECT}</g>"##))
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
            // One element is on the stack once for each pattern: a product, not a sum.
            (
                "patterns that use the same deep element",
                chain(
                    300,
                    |i| {
                        format!(
                            r##"<pattern id="r{i}" width="4" height="4" patternUnits="userSpaceOnUse" fill="url(#r{})"><use xlink:href="#deep"/></pattern>"##,
                            next(i)
                        )
                    },
                    r##"<rect width="9" height="9" fill="url(#r0)"/>"##,
                )
                .replace(
                    "</defs>",
                    &format!(r#"<g id="deep">{}</g></defs>"#, nested(r#"<g opacity=".9">"#, "</g>", 40, RECT)),
                ),
            ),
            (
                "uses",
                chain(
                    300,
                    |i| format!(r##"<g id="r{i}"><use xlink:href="#r{}"/></g>"##, next(i)),
                    r##"<use xlink:href="#r0"/>"##,
                )
                .replace("</defs>", &format!(r#"<g id="r300">{RECT}</g></defs>"#)),
            ),
            (
                "a selector",
                svg(&format!("<style>{}rect {{ fill: red }}</style>{}", "rect+".repeat(5 * N), RECT.repeat(5 * N + 1))),
            ),
        ];
        for (what, svg) in deep {
            assert!(draws(&svg), "{what}");
        }
    });
}

/// `context-fill` leads from the last mask of a chain into the next pattern, which no reference
/// says, so every mask is on the stack once for each pattern. It's drawn however the word is
/// written: here a comment cuts it in two, which usvg reads as one.
#[test]
fn masks_between_patterns_that_only_context_fill_leads_to_are_drawn() {
    survives(
        "nesting::masks_between_patterns_that_only_context_fill_leads_to_are_drawn",
        HALF_A_WORKERS_STACK,
        || {
            const N: usize = 30;
            let masks: String = (0..N)
                .map(|i| {
                    let inside = match i + 1 {
                        N => r#"<rect class="c" width="9" height="9"/>"#.to_owned(),
                        j => format!(r##"<rect width="9" height="9" fill="white" mask="url(#m{j})"/>"##),
                    };
                    format!(r#"<mask id="m{i}">{}</mask>"#, nested("<g>", "</g>", 40, &inside))
                })
                .collect();
            let link = |i| {
                format!(
                    r##"<pattern id="r{i}" width="9" height="9" patternUnits="userSpaceOnUse"><use xlink:href="#e" fill="url(#r{})"/></pattern>"##,
                    i + 1
                )
            };
            let svg = chain(N, link, r##"<rect width="9" height="9" fill="url(#r0)"/>"##)
                .replace(&format!("url(#r{N})"), "white")
                .replace(
                    "<defs>",
                    &format!(
                        r##"<style>.c{{fill:context<!-- -->-fill}}</style><defs>{masks}<rect id="e" width="9" height="9" style="fill: red" mask="url(#m0)"/>"##
                    ),
                );
            let raster = decode_image(svg.as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40));
            assert!(
                raster.expect("it's read").rgba[3] > 0,
                "the last pattern shows through them all"
            );
        },
    );
}

/// Patterns that take what's in them from one other (`xlink:href`), each painted from inside with the
/// one before: what's in that other one is on the stack once for each.
#[test]
fn patterns_that_share_their_content_are_drawn() {
    survives(
        "nesting::patterns_that_share_their_content_are_drawn",
        HALF_A_WORKERS_STACK,
        || {
            const N: usize = 150;
            let units = r#"width="9" height="9" patternUnits="userSpaceOnUse""#;
            let inside = r#"<rect width="9" height="9" fill="context-fill"/><rect width="1" height="1" fill="red"/>"#;
            let content = nested("<g>", "</g>", 100, inside);
            // Each `<use>` is inside the one before, so its pattern is read with that one's as context.
            let link = |i| {
                format!(
                    r##"<pattern id="r{i}" {units} xlink:href="#content"/><g id="u{i}"><use xlink:href="#u{}" fill="url(#r{i})"/></g>"##,
                    i + 1
                )
            };
            let svg = chain(N, link, r##"<use xlink:href="#u0"/>"##).replace(
                "</defs>",
                &format!(
                    r##"<pattern id="content" {units}>{content}</pattern><rect id="u{N}" width="9" height="9" fill="context-fill"/></defs>"##
                ),
            );
            let raster = decode_image(svg.as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40));
            assert!(raster.expect("it's read").rgba[3] > 0, "it's drawn");
        },
    );
}

/// SVGs in an SVG, as `data:` images: one in another, and many side by side, are drawn. One that
/// could need more stack than there's room for is left out alone.
#[test]
fn svgs_in_an_svg_are_drawn() {
    survives("nesting::svgs_in_an_svg_are_drawn", HALF_A_WORKERS_STACK, || {
        let image = |svg: &str| {
            let data = (svg.replace('%', "%25").replace('#', "%23"))
                .replace('"', "%22")
                .replace('<', "%3C");
            format!(r#"<image width="40" height="40" xlink:href="data:image/svg+xml,{data}"/>"#)
        };
        let drawn = |svg: String| {
            let raster = decode_image(svg.as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40));
            raster.expect("it's read").rgba[3] > 0
        };
        let inside = (0..200).fold(svg(RECT), |inner, _| svg(&image(&inner)));
        assert!(drawn(inside));
        let beside = image(&svg("")).repeat(1_500) + &image(&svg(RECT));
        assert!(drawn(svg(&beside)));
        assert!(drawn(svg(&image(&patterns(1_000)))));
        assert!(!drawn(svg(&image(&patterns(10_000)))));
    });
}

/// What usvg and resvg draw by themselves, given all the stack they ask for.
fn drawn_directly(svg: &str) -> Vec<u8> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("usvg reads it");
    let mut pixmap = tiny_skia::Pixmap::new(40, 40).unwrap();
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    let straight = |p: &tiny_skia::PremultipliedColorU8| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    };
    pixmap.pixels().iter().flat_map(straight).collect()
}

/// References that run in a circle, or only look as if they did, are usvg's to cut: the rest of the
/// SVG is drawn, as usvg draws it.
#[test]
fn an_svg_that_refers_to_itself_is_drawn() {
    let units = r#"width="4" height="4" patternUnits="userSpaceOnUse""#;
    let red = r#"<rect width="20" height="20" fill="red"/>"#;
    for (what, inside) in [
        (
            "a marker styled by a rule for the path in it",
            r##"<style>path { marker-end: url(#m); stroke: red }</style><marker id="m" overflow="visible"><path d="M0 0L5 5"/></marker><path d="M0 0L20 20"/>"##.to_owned(),
        ),
        (
            "a pattern inside the group it fills",
            format!(r##"<g fill="url(#p)"><pattern id="p" {units}><rect width="2" height="2"/></pattern>{red}<rect width="9" height="9"/></g>"##),
        ),
        (
            "an animation of its parent",
            format!(r##"<g id="a">{red}<animate xlink:href="#a" attributeName="x"/></g>"##),
        ),
        ("a use of its ancestor", format!(r##"<g id="a">{red}<use xlink:href="#a" x="3"/></g>{red}"##)),
    ] {
        let svg = svg(&inside);
        let raster = decode_image(svg.as_bytes(), Some("image/svg+xml"), ImageBox::new(40, 40));
        let raster = raster.unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(raster.rgba.contains(&255), "{what}: something is drawn");
        assert_eq!(raster.rgba, drawn_directly(&svg), "{what}");
    }
}

/// Chains of references that a reader of the file other than usvg's own may not see as chains
/// (#429): each once overflowed the stack past a check that read the file for itself.
#[test]
fn a_chain_is_followed_however_it_is_written() {
    const N: usize = 600;
    /// Patterns, each filled with the next by its class `c{i}`.
    fn by_class() -> String {
        patterns(N)
            .replace("fill=\"url(#r", "class=\"c")
            .replace(")\"/></pattern>", "\"/></pattern>")
    }
    fn rules() -> String {
        (0..=N).map(|i| format!(".c{i}{{fill:url(#r{i})}}")).collect()
    }
    /// `link` once for each of the chain, with `{i}` and the next as `{j}`.
    fn each(link: &str, first: &str) -> String {
        chain(
            N,
            |i| link.replace("{i}", &i.to_string()).replace("{j}", &(i + 1).to_string()),
            first,
        )
    }
    survives(
        "nesting::a_chain_is_followed_however_it_is_written",
        HALF_A_WORKERS_STACK,
        || {
            let (by_class, rules) = (by_class(), rules());
            let styled = |style: &str| by_class.replacen("<defs>", &format!("{style}<defs>"), 1);
            let ns = |svg: String| svg.replacen("<svg ", "<svg xmlns:f=\"urn:f\" ", 1);
            let rect = |by: &str| format!(r##"<rect width="9" height="9" {by}="url(#r0)"/>"##);
            for (what, svg) in [
                (
                    "a comment opened in a comment",
                    styled(&format!("<style><!-- /* -->{rules}</style>")),
                ),
                (
                    "a comment left open in another <style>",
                    styled(&format!("<style>/* </style><style>{rules}</style>")),
                ),
                (
                    "another namespace's id first",
                    ns(patterns(N).replace(" id=", " f:id=\"x\" id=")),
                ),
                (
                    "ids of unknown elements",
                    each(
                        r##"<x id="r{i}"/><pattern id="r{i}" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="url(#r{j})"/></pattern><x id="r{i}"/>"##,
                        &rect("fill"),
                    ),
                ),
                (
                    "a bracket in a quoted url",
                    each(
                        r##"<pattern id="r{i})1" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="url('#r{j})1')"/></pattern>"##,
                        r##"<rect width="9" height="9" fill="url('#r0)1')"/>"##,
                    ),
                ),
                (
                    "an inherited clip path",
                    each(
                        &format!(
                            r##"<g clip-path="url(#r{{j}})"><clipPath id="r{{i}}" clip-path="inherit">{RECT}</clipPath></g>"##
                        ),
                        &rect("clip-path"),
                    ),
                ),
                (
                    "an inherited mask",
                    each(
                        &format!(r##"<g mask="url(#r{{j}})"><mask id="r{{i}}" mask="inherit">{RECT}</mask></g>"##),
                        &rect("mask"),
                    ),
                ),
                (
                    "an inherited filter",
                    each(
                        r##"<filter id="f{i}"><feImage xlink:href="#r{j}"/></filter><g filter="url(#f{i})"><rect id="r{i}" width="9" height="9" filter="inherit"/></g>"##,
                        r##"<use xlink:href="#r0"/>"##,
                    ),
                ),
            ] {
                assert!(draws(&svg), "{what}");
            }
        },
    );
}

/// The limit is far past what a drawing program writes, and what's over it is refused, as a corrupt
/// SVG is: a cover then shows its placeholder.
#[test]
fn only_an_svg_that_could_need_too_much_stack_is_refused() {
    let clips = |n: usize| {
        let clip = |i| format!(r##"<clipPath id="c{i}">{RECT}</clipPath><g clip-path="url(#c{i})">{RECT}</g>"##);
        svg(&(0..n).map(clip).collect::<String>())
    };
    assert!(draws(&clips(5_000)));
    assert!(!draws(&clips(50_000)));
}

/// Everything at its deepest at once: a chapter nested to its limit, around an inline SVG that's as
/// deep as one may be there and still be read on the chapter's own thread. It fits in half a
/// worker's stack, in this debug build too.
#[test]
fn a_deep_svg_in_a_deep_chapter_fits_in_half_a_workers_stack() {
    survives(
        "nesting::a_deep_svg_in_a_deep_chapter_fits_in_half_a_workers_stack",
        HALF_A_WORKERS_STACK,
        || {
            for links in (1..60).step_by(4) {
                let inside = patterns(links) + "<p>after</p>";
                let chapter = lay_out(&document("", &nested("<div>", "</div>", MAX_DEPTH - 8, &inside)));
                let chapter = chapter.expect("it lays out");
                assert_eq!(text(&chapter), "after");
                assert_eq!(chapter.pages().iter().flat_map(|p| &p.images).count(), 1);
            }
        },
    );
}
