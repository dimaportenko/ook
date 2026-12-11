//! Inline type (slice 6, #159): small caps (the font's own, or synthesized in a face without
//! them), figure and ligature features, letter and word spacing, sub- and superscripts,
//! underline and line-through, `text-transform`, right-to-left blocks, and `pre`/`code` in IBM
//! Plex Mono. One example per rule; the `inline.xhtml` fixture's snapshots and golden show them
//! together.

use crate::support;

use ook_layout::blocks::CELL_GAP;
use ook_layout::{GlyphRun, Page};
use support::VIEWPORT;
use swash::{FontRef, StringId};

fn xhtml(style: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><style>p {{ text-indent: 0; text-align: start }} {style}</style></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// The first page of a document with `style` and `body`.
fn page(style: &str, body: &str) -> Page {
    support::chapter(&xhtml(style, body), VIEWPORT).pages()[0].clone()
}

/// The family name of a run's face.
fn family(run: &GlyphRun) -> String {
    let font = FontRef::from_index(run.font.data.data(), run.font.index as usize).expect("a face");
    font.localized_strings()
        .find_by_id(StringId::Family, None)
        .expect("a family name")
        .to_string()
}

/// The runs drawing the source chars `from..to` of body child `child` (an element index).
fn runs(page: &Page, child: u32, from: usize, to: usize) -> Vec<&GlyphRun> {
    page.runs
        .iter()
        .filter(|r| *r.path == [child] && r.source.start < to && from < r.source.end)
        .collect()
}

fn ids(runs: &[&GlyphRun]) -> Vec<u32> {
    runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.id)).collect()
}

/// The left and right edges of the page's chars on line `line` (0-based), visible ones only.
fn line_extent(page: &Page, line: usize) -> (f32, f32) {
    let start: usize = page.lines().take(line).map(|l| l.len() + 1).sum();
    let len = page.lines().nth(line).expect("the line").len();
    let rects = page.text[start..start + len]
        .char_indices()
        .filter(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| page.rects[page.text[..start + i].chars().count()]);
    rects.fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b[0]), r.max(b[0] + b[2])))
}

/// The rect of the `n`th char of the page's text.
fn rect(page: &Page, n: usize) -> [f32; 4] {
    page.rects[n]
}

#[test]
fn small_caps_use_smcp() {
    let plain = page("", "<p>Holmes</p>");
    let small = page("", r#"<p style="font-variant: small-caps">Holmes</p>"#);
    let all = page("", r#"<p style="font-variant: all-small-caps">Holmes</p>"#);
    for p in [&small, &all] {
        assert_eq!(p.text, "Holmes\n", "the page text keeps the source's case");
        let runs = runs(p, 0, 0, 6);
        assert!(
            runs.iter().all(|r| family(r) == "Literata" && r.size == 16.0),
            "Literata's own, full size"
        );
    }
    let (plain, small, all) = (
        ids(&runs(&plain, 0, 0, 6)),
        ids(&runs(&small, 0, 0, 6)),
        ids(&runs(&all, 0, 0, 6)),
    );
    assert_eq!(small[0], plain[0], "small-caps keeps the capital");
    assert!(
        small[1..].iter().zip(&plain[1..]).all(|(s, p)| s != p),
        "the lowercase are smcp's: {small:?} vs {plain:?}"
    );
    assert_ne!(all[0], plain[0], "all-small-caps turns the capital too (c2sc)");
    assert_eq!(all[1..], small[1..]);
}

#[test]
fn small_caps_synthesized_without_smcp() {
    let small = page("", r#"<p><code style="font-variant: small-caps">Holmes</code></p>"#);
    let capitals = page("", "<p><code>HOLMES</code></p>");
    assert_eq!(small.text, "Holmes\n", "the page text keeps the source's case");
    let drawn = runs(&small, 0, 0, 6);
    assert!(drawn.iter().all(|r| family(r) == "IBM Plex Mono"));
    // The capital at full size; the lowercase as Plex Mono's capitals at 0.7 of it.
    let sizes: Vec<(f32, usize)> = drawn.iter().map(|r| (r.size, r.glyphs.len())).collect();
    assert_eq!(sizes, [(16.0, 1), (16.0 * 0.7, 5)]);
    assert_eq!(ids(&drawn), ids(&runs(&capitals, 0, 0, 6)), "shaped as capitals");

    // A decomposed é: the mark is shaped with its letter, at the letter's size, and its box is
    // the letter's (not an empty run at the line's end).
    let accented = page("", "<p><code style=\"font-variant: small-caps\">e\u{301}te</code></p>");
    let sizes: Vec<f32> = runs(&accented, 0, 0, 4).iter().map(|r| r.size).collect();
    assert_eq!(sizes, [16.0 * 0.7], "one run, the mark in it");
    let (e, mark) = (rect(&accented, 0), rect(&accented, 1));
    assert!(
        e[2] > 1.0 && mark == e,
        "the mark's box is its letter's: {mark:?} vs {e:?}"
    );

    let all = page("", r#"<p><code style="font-variant: all-small-caps">Holmes</code></p>"#);
    let sizes: Vec<f32> = runs(&all, 0, 0, 6).iter().map(|r| r.size).collect();
    assert_eq!(sizes, [16.0 * 0.7], "all-small-caps shrinks the capital too");
}

#[test]
fn font_variant_numeric_maps_to_features() {
    let digits = |style: &str| ids(&runs(&page("", &format!(r#"<p style="{style}">1888</p>"#)), 0, 0, 4));
    let (plain, oldstyle) = (digits(""), digits("font-variant-numeric: oldstyle-nums"));
    assert!(
        oldstyle.iter().zip(&plain).all(|(o, p)| o != p),
        "onum: {oldstyle:?} vs {plain:?}"
    );
    assert_eq!(digits("font-variant: oldstyle-nums"), oldstyle, "the shorthand");
    assert_eq!(
        digits("font-feature-settings: 'onum'"),
        oldstyle,
        "font-feature-settings"
    );
    let inherited = page("", r#"<div style="font-feature-settings: 'onum'"><p>1888</p></div>"#);
    assert_eq!(
        ids(&inherited.runs.iter().collect::<Vec<_>>()),
        oldstyle,
        "font-feature-settings is inherited"
    );
    assert_eq!(
        digits("font-variant-numeric: oldstyle-nums; font-feature-settings: 'onum' off"),
        plain,
        "the settings win"
    );
    assert_eq!(
        digits("font-variant-numeric: oldstyle-nums lining-nums"),
        plain,
        "the last figure style"
    );
    // Tabular figures: a 1 as wide as a 0.
    let widths = |style: &str| {
        let p = page("", &format!(r#"<p style="{style}">10</p>"#));
        (rect(&p, 0)[2], rect(&p, 1)[2])
    };
    let (one, zero) = widths("font-variant-numeric: proportional-nums");
    assert!(one < zero - 0.5, "proportional: 1 is narrower, {one} vs {zero}");
    let (one, zero) = widths("font-variant-numeric: tabular-nums");
    assert!((one - zero).abs() < 0.01, "tabular: {one} vs {zero}");
    // Ligatures: "fi" is one glyph unless they're off.
    let glyphs = |style: &str| ids(&runs(&page("", &format!(r#"<p style="{style}">fine</p>"#)), 0, 0, 4)).len();
    assert_eq!(glyphs(""), 3, "the fi ligature");
    assert_eq!(glyphs("font-variant-ligatures: none"), 4);
    assert_eq!(glyphs("font-feature-settings: 'liga' 0"), 4);
}

#[test]
fn letter_and_word_spacing_widen_lines() {
    let text = "I had seen little of Holmes lately.";
    let width = |style: &str| {
        let (l, r) = line_extent(&page("", &format!(r#"<p style="{style}">{text}</p>"#)), 0);
        r - l
    };
    let plain = width("");
    // Letter spacing follows each of its 35 chars (the last one's box included); word spacing
    // each of its 6 spaces.
    for (style, extra) in [
        ("letter-spacing: 2px", 2.0 * 35.0),
        ("letter-spacing: 0.125em", 2.0 * 35.0),
        ("letter-spacing: 1.5pt", 2.0 * 35.0),
        ("word-spacing: 1em", 16.0 * 6.0),
        ("word-spacing: 10px; letter-spacing: normal", 10.0 * 6.0),
        ("letter-spacing: 10%", 0.0),
    ] {
        let grew = width(style) - plain;
        assert!((grew - extra).abs() < 1.0, "{style}: grew {grew}, not {extra}");
    }
}

#[test]
fn sub_and_super_shift_baseline() {
    let p = page(
        "",
        "<p>x<sub>2</sub> x<sup>2</sup> x<sup><i>3</i></sup> x<span style=\"vertical-align: 4px\">5</span></p>",
    );
    let baseline = |from: usize| runs(&p, 0, from, from + 1)[0].glyphs[0].y;
    let base = baseline(0);
    // Parley's (and browsers') CSS 2 amounts, of the parent's 16pt; at the RS defaults' 0.83em.
    assert!(
        (baseline(1) - (base + 16.0 / 5.0)).abs() < 0.01,
        "sub drops a fifth of an em"
    );
    assert!((baseline(4) - (base - 16.0 / 3.0)).abs() < 0.01, "super rises a third");
    assert!(
        (baseline(7) - (base - 16.0 / 3.0)).abs() < 0.01,
        "an inline inside a sup rises with it"
    );
    assert_eq!(baseline(10), base, "a length is dropped");
    assert!((runs(&p, 0, 1, 2)[0].size - 16.0 * 0.83).abs() < 0.01);
    // `smaller` (a book's `sup { font-size: smaller }`) is relative, so it's kept: 1/1.2.
    let p = page("", r#"<p>x<sup style="font-size: smaller">2</sup></p>"#);
    assert!((runs(&p, 0, 1, 2)[0].size - 16.0 / 1.2).abs() < 0.01);
    let p = page("", r#"<p>x<small style="font-size: larger">2</small></p>"#);
    assert!((runs(&p, 0, 1, 2)[0].size - 16.0 * 1.2).abs() < 0.01, "larger: 1.2");
}

#[test]
fn decorations_are_fills_under_the_run() {
    let p = page(
        "",
        r#"<p>a <u>German</u> b <s>ungracious</s> c <span style="text-decoration: underline"><i>made</i> in</span></p>"#,
    );
    assert_eq!(p.text, "a German b ungracious c made in\n", "no text for a decoration");
    let base = p.runs[0].glyphs[0].y;
    let fill_under = |from: usize, to: usize| {
        let (l, r) = (rect(&p, from)[0], rect(&p, to - 1)[0] + rect(&p, to - 1)[2]);
        p.fills
            .iter()
            .find(|f| (f[0] - l).abs() < 0.5 && (f[0] + f[2] - r).abs() < 0.5)
            .unwrap_or_else(|| panic!("a fill across {from}..{to}: {:?}", p.fills))
            .to_owned()
    };
    let under = fill_under(2, 8);
    assert!(
        under[1] > base && under[1] < base + 4.0,
        "an underline just below the baseline: {under:?}"
    );
    assert!(under[3] > 0.5 && under[3] < 2.0, "a thin line");
    let through = fill_under(11, 21);
    assert!(
        through[1] < base - 2.0 && through[1] > base - 8.0,
        "a line-through at the x-height: {through:?}"
    );
    // Drawn across the descendants of a decorated element, and the space between.
    let decorated = p.fills.iter().filter(|f| f[1] > base).count();
    assert_eq!(decorated, 3, "German, then made and in: {:?}", p.fills);

    // A line's trailing space hangs past its end, undecorated (as browsers draw it).
    let long = "I had seen little of Holmes lately. My marriage had drifted us away from each other. ".repeat(3);
    let p = page("", &format!("<p><u>{long}</u></p>"));
    assert!(p.lines().count() > 2, "it wraps");
    for line in 0..p.lines().count() {
        let (_, right) = line_extent(&p, line);
        let top = p.rects[p.text.lines().take(line).map(|l| l.chars().count() + 1).sum::<usize>()][1];
        let ends: Vec<f32> = p
            .fills
            .iter()
            .filter(|f| f[1] > top && f[1] < top + 22.4)
            .map(|f| f[0] + f[2])
            .collect();
        assert_eq!(ends.len(), 1, "line {line}: one underline");
        assert!(
            (ends[0] - right).abs() < 0.5,
            "line {line}: the underline ends at {}, the text at {right}",
            ends[0]
        );
    }
}

#[test]
fn text_transform_keeps_source_offsets() {
    let tree = support::blocks(&xhtml(
        "",
        r#"<p style="text-transform: uppercase">Straße</p>
           <p><span style="text-transform: capitalize">a scandal in bohemia, don’t</span></p>
           <p style="text-transform: lowercase">IRENE <i style="text-transform: none">ADLER</i></p>
           <table><tr><td>a</td> <td style="text-transform: uppercase">b</td></tr></table>"#,
    ));
    let blocks = tree.text_blocks();
    assert_eq!(blocks[0].text, "STRASSE");
    assert_eq!(blocks[0].source, [0, 1, 2, 3, 4, 4, 5, 6], "both S's map to the ß");
    assert_eq!(blocks[1].text, "A Scandal In Bohemia, Don’t");
    assert_eq!(blocks[2].text, "irene ADLER");
    // A cell gap comes before the next cell's (transformed) first char, mapped to it.
    assert_eq!(blocks[3].text, format!("a{CELL_GAP}B"));
    assert_eq!(blocks[3].source, [0, 2, 2, 3]);
    let tree = support::blocks(&xhtml(
        "",
        "<table><tr><td>a</td> <td style=\"text-transform: capitalize\">b</td></tr></table>
         <p style=\"text-transform: capitalize\">e\u{301}te \u{FB01}ne \u{01C6}ungla l\u{00B7}lamp</p>",
    ));
    let blocks = tree.text_blocks();
    assert_eq!(blocks[0].text, format!("a{CELL_GAP}B"), "a cell starts a word");
    // A combining mark and a middle dot are part of the word; a ligature or a digraph is
    // titlecased, not uppercased.
    assert_eq!(blocks[1].text, "E\u{301}te Fine \u{01C5}ungla L\u{00B7}lamp");
    assert_eq!(
        blocks[1].source[..7],
        [0, 1, 2, 3, 4, 5, 5],
        "both letters of Fi map to the ligature"
    );
    // The page shows (and copies) what's shown; its segments still map to the source.
    let chapter = support::chapter(
        &xhtml("", r#"<p style="text-transform: uppercase">Straße</p>"#),
        VIEWPORT,
    );
    let page = &chapter.pages()[0];
    assert_eq!(page.text, "STRASSE\n");
    assert_eq!(page.segments[0].source, 0..6);
}

#[test]
fn rtl_block_starts_at_right() {
    let p = page(
        "",
        r#"<p>said the Mouse!</p>
           <p style="text-align: right">said the Mouse!</p>
           <p dir="rtl">said the Mouse!</p>
           <p style="direction: rtl">said the Mouse!</p>
           <p style="direction: rtl; text-align: end">said the Mouse!</p>
           <p style="direction: rtl; text-align: left">said the Mouse!</p>
           <p style="direction: rtl; text-align: right">said the Mouse!</p>
           <p dir="RTL">said the Mouse!</p>
           <p>שלום עולם</p>
           <p dir="rtl" style="text-indent: 2em">“Mine is a long and a sad tale!” said the Mouse, turning to Alice, and sighing. “It is a long tail, certainly,” said Alice.</p>"#,
    );
    let (left, right) = (line_extent(&p, 0).0, line_extent(&p, 1).1);
    for line in [2, 3] {
        let (l, r) = line_extent(&p, line);
        assert!(
            (r - right).abs() < 0.5,
            "line {line}: starts at the right ({l}..{r}, column ends at {right})"
        );
    }
    for line in [4, 5] {
        assert!(
            (line_extent(&p, line).0 - left).abs() < 0.5,
            "line {line}: end and left are the left"
        );
    }
    // The bidi algorithm orders the line: the `!` (neutral, at the end of a right-to-left
    // paragraph) is drawn left of the Latin run, while the page text stays in reading order.
    let start: usize = p.lines().take(2).map(|l| l.chars().count() + 1).sum();
    assert_eq!(p.lines().nth(2), Some("said the Mouse!"));
    let (s, bang) = (rect(&p, start), rect(&p, start + 14));
    assert!(bang[0] < s[0], "the ! at the left: {bang:?} vs {s:?}");
    // A long block: each line starts at the right, indented there, and wraps in reading order.
    let (l, r) = line_extent(&p, 6);
    assert!(
        (r - right).abs() < 0.5 && l > left + 1.0,
        "right is the right: {l}..{r}"
    );
    // `dir` is case-insensitive; a Hebrew paragraph with no `dir` is left-to-right (CSS's
    // initial `direction`), not guessed from its first strong char.
    let (l, r) = line_extent(&p, 7);
    assert!((r - right).abs() < 0.5, "dir=RTL starts at the right: {l}..{r}");
    assert!(
        (line_extent(&p, 8).0 - left).abs() < 0.5,
        "Hebrew without dir starts at the left"
    );
    assert!(p.lines().nth(9).unwrap().starts_with("“Mine"));
    let (_, r) = line_extent(&p, 9);
    assert!(
        (r - (right - 32.0)).abs() < 1.0,
        "the indent is at the start, the right: {r}"
    );
    assert!(p.lines().count() > 10, "it wraps");
    for line in 10..p.lines().count() {
        let (_, r) = line_extent(&p, line);
        assert!((r - right).abs() < 0.5, "line {line} starts at the right too");
    }
    assert_eq!(
        p.soft_breaks.len(),
        p.lines().count() - 10,
        "one soft break per wrapped line"
    );
}

#[test]
fn pre_and_code_set_in_plex_mono() {
    let p = page(
        "",
        "<pre>a   b</pre><p>x <code>c</code> <kbd>k</kbd> <samp>s</samp> <tt>t</tt> y</p>",
    );
    assert_eq!(p.lines().next(), Some("a   b"), "pre keeps its spaces");
    assert!(runs(&p, 0, 0, 5).iter().all(|r| family(r) == "IBM Plex Mono"));
    let families: Vec<String> = runs(&p, 1, 0, 11).iter().map(|r| family(r)).collect();
    assert_eq!(
        families,
        [
            "Literata",
            "IBM Plex Mono",
            "Literata",
            "IBM Plex Mono",
            "Literata",
            "IBM Plex Mono",
            "Literata",
            "IBM Plex Mono",
            "Literata"
        ]
    );
    // A list item's number is in the item's family, not its first run's (`::marker`).
    let p = page("", "<ol><li><code>holmes</code> watson</li></ol>");
    let marker = p.runs.iter().find(|r| r.source.is_empty()).expect("the marker's run");
    assert_eq!(family(marker), "Literata");
}

#[test]
fn author_monospace_family_kept() {
    let p = page(
        ".m { font-family: 'Courier New', Courier, MONOSPACE } pre.serif { font-family: Georgia, serif }",
        r#"<p class="m">kept</p><pre class="serif">replaced</pre><p style="font-family: 'monospace'">quoted</p><p style="font-family: Georgia">reader's</p><div class="m"><p>inherited</p></div>"#,
    );
    let family_of = |child: u32| family(runs(&p, child, 0, 1)[0]);
    assert_eq!(family_of(0), "IBM Plex Mono", "monospace anywhere in the list");
    assert_eq!(
        family_of(1),
        "Literata",
        "every other family is the reader's, on pre too"
    );
    assert_eq!(family_of(2), "Literata", "a quoted name isn't the generic");
    assert_eq!(family_of(3), "Literata");
    assert_eq!(family(&p.runs[p.runs.len() - 1]), "IBM Plex Mono", "inherited");
    // Inside a pre, a span the book gives a serif is the reading font.
    let p = page(
        ".serif { font-family: Georgia, serif }",
        r#"<pre>mono <span class="serif">serif</span></pre>"#,
    );
    let families: Vec<String> = runs(&p, 0, 0, 10).iter().map(|r| family(r)).collect();
    assert_eq!(families, ["IBM Plex Mono", "Literata"]);
    // CSS-wide keywords: `inherit` takes the parent's family, `initial` is the reader's.
    let p = page(
        "pre code { font-family: inherit } p code { font-family: initial }",
        "<pre>a <code>inherited</code></pre><p>b <code>initial</code></p>",
    );
    assert_eq!(family(runs(&p, 0, 2, 3)[0]), "IBM Plex Mono", "pre code stays mono");
    assert_eq!(family(runs(&p, 1, 2, 3)[0]), "Literata");
}

/// `text-align-last` (#160): a justified paragraph's last line, and the line before a `<br/>`,
/// is aligned as it says; `auto` (parley's default) sets it at the start. Inherited.
#[test]
fn text_align_last_aligns_the_last_line() {
    const ALICE: &str = "“Mine is a long and a sad tale!” said the Mouse, turning to Alice, and sighing. \
        “It is a long tail, certainly,” said Alice, looking down with wonder at the Mouse’s tail; \
        “but why do you call it sad?”";
    let body = format!("<p>{ALICE}</p><p>{ALICE}<br/>{ALICE}</p>");
    let justified = page("p { text-align: justify }", &body);
    let (left, right) = line_extent(&justified, 0);
    let ends = |p: &Page| {
        let lines: Vec<usize> = p
            .lines()
            .enumerate()
            .filter(|(_, l)| l.ends_with("sad?”"))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(lines.len(), 3, "each paragraph's end, and the line before the break");
        lines
    };
    for (style, want) in [
        ("", "left"),
        ("p { text-align-last: auto }", "left"),
        ("p { text-align-last: right }", "right"),
        ("p { text-align-last: end }", "right"),
        ("body { text-align-last: center }", "center"),
        ("p { text-align-last: justify }", "justify"),
        // Physical in a right-to-left paragraph, where `auto` would be the right.
        ("p { text-align-last: left; direction: rtl }", "left"),
    ] {
        let p = page(&format!("p {{ text-align: justify }} {style}"), &body);
        let (l, r) = line_extent(&p, 0);
        assert!(
            (l - left).abs() < 0.01 && (r - right).abs() < 0.01,
            "{style:?}: a full line is justified"
        );
        for line in ends(&p) {
            let (l, r) = line_extent(&p, line);
            let at = match want {
                "left" => (l - left).abs() < 0.5 && r < right - 20.0,
                "right" => (r - right).abs() < 0.5 && l > left + 20.0,
                "center" => ((l + r) / 2.0 - (left + right) / 2.0).abs() < 0.5 && l > left + 10.0,
                _ => (l - left).abs() < 0.5 && (r - right).abs() < 0.5,
            };
            assert!(
                at,
                "{style:?}: line {line} at {l}..{r} should be {want} in {left}..{right}"
            );
        }
    }
}
