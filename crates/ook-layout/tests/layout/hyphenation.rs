//! Hyphenation (#160): where the book asks (`hyphens` and its aliases), in its language (the
//! nearest `xml:lang`/`lang`), at the book's own soft hyphens under `manual`, and never in the
//! page text: the hyphen at a line end is drawn only, so copy and anchors never see it. One
//! example per rule, on a paragraph of *The Time Machine* (H. G. Wells, public domain) in a
//! narrow column; The Time Machine's own pages snapshot and golden show it in a real book.

use crate::support;

use ook_layout::{BookEngine, Chapter, GlyphRun, Page, SOFT_HYPHEN, Viewport};
use support::drawn_hyphen;
use swash::FontRef;

/// A column 192 pt wide: a paragraph of long words breaks often.
const NARROW: Viewport = Viewport {
    width: 240.0,
    height: 860.0,
};

/// The text column's right edge at [`NARROW`] (the page gutter is 24 pt).
const COLUMN_RIGHT: f32 = 216.0;

const TEXT: &str = "The Time Traveller (for so it will be convenient to speak of him) was expounding a \
    recondite matter to us. His grey eyes shone and twinkled, and his usually pale face was flushed \
    and animated.";

/// A document whose `html` element has `attrs`, with `style` and `body`.
fn xhtml(attrs: &str, style: &str, body: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" {attrs}><head><title>t</title><style>p {{ text-indent: 0 }} {style}</style></head><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// `TEXT` in English, with `style`, at [`NARROW`].
fn english(style: &str, text: &str) -> Chapter {
    support::chapter(&xhtml(r#"xml:lang="en""#, style, &format!("<p>{text}</p>")), NARROW)
}

/// The first text block's text, soft hyphens shown as `-`.
fn block_text(doc: &[u8], block: usize) -> String {
    support::blocks(doc).text_blocks()[block].text.replace(SOFT_HYPHEN, "-")
}

/// The hyphens drawn on `page`: the line each ends, and its run.
fn hyphens(page: &Page) -> Vec<(usize, &GlyphRun)> {
    page.segments
        .iter()
        .enumerate()
        .filter_map(|(line, s)| drawn_hyphen(page, s).map(|run| (line, run)))
        .collect()
}

/// What copying the whole page gives: its text with the soft wraps dropped, as Rune's selection
/// copies it (`uncopied`).
fn copied(page: &Page) -> String {
    page.text
        .char_indices()
        .filter(|(i, _)| !page.soft_breaks.contains(i))
        .map(|(_, c)| c)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// The rect of each char of line `line`.
fn line_rects(page: &Page, line: usize) -> &[[f32; 4]] {
    let s = &page.segments[line];
    let first = page.text[..s.text.start].chars().count();
    &page.rects[first..first + page.text[s.text.clone()].chars().count()]
}

/// The glyph a font maps `c` to.
fn glyph(run: &GlyphRun, c: char) -> u32 {
    let font = FontRef::from_index(run.font.data.data(), run.font.index as usize).expect("a face");
    font.charmap().map(c).into()
}

#[test]
fn hyphenation_only_when_enabled() {
    for (style, on) in [
        // The RS default is `manual`: no dictionary.
        ("", false),
        ("p { hyphens: manual }", false),
        ("p { hyphens: auto }", true),
        // The aliases, and inheritance.
        ("body { -epub-hyphens: auto }", true),
        ("body { -webkit-hyphens: auto }", true),
        ("body { hyphens: auto } p { hyphens: none }", false),
        ("p { hyphens: auto; adobe-hyphenate: none }", false),
        // Only `adobe-hyphenate: none` is read.
        ("p { hyphens: auto; adobe-hyphenate: auto }", true),
    ] {
        let doc = xhtml(r#"xml:lang="en""#, style, &format!("<p>{TEXT}</p>"));
        assert_eq!(block_text(&doc, 0).contains('-'), on, "{style:?}");
        let chapter = english(style, TEXT);
        let page = &chapter.pages()[0];
        assert_eq!(
            !hyphens(page).is_empty(),
            on,
            "{style:?}: a line ends in a drawn hyphen"
        );
        assert_eq!(copied(page), TEXT, "{style:?}: copy has the words whole");
    }
}

#[test]
fn hyphen_drawn_but_not_page_text() {
    let chapter = english("p { hyphens: auto }", TEXT);
    let page = &chapter.pages()[0];
    let drawn = hyphens(page);
    assert!(drawn.len() >= 2, "{}", page.text);
    assert!(!page.text.contains([SOFT_HYPHEN, '\u{2010}', '-']), "{}", page.text);
    assert_eq!(page.rects.len(), page.text.chars().count(), "no rect for a hyphen");
    for (line, run) in drawn {
        let [hyphen] = run.glyphs[..] else { panic!("one glyph") };
        assert_eq!(hyphen.id, glyph(run, '\u{2010}'), "U+2010 from the run's font");
        // Right after the line's last char, on its baseline.
        let last = line_rects(page, line).last().unwrap();
        assert!(
            (hyphen.x - (last[0] + last[2])).abs() < 0.01,
            "{hyphen:?} after {last:?}"
        );
        // A justified line fills the column, so its hyphen hangs into the margin (#155's
        // decision 2).
        assert!(
            (hyphen.x - COLUMN_RIGHT).abs() < 0.5,
            "line {line}'s hyphen at {}",
            hyphen.x
        );
        // The break is a soft wrap, which copy drops: the word comes out whole.
        let end = page.segments[line].text.end;
        assert!(page.soft_breaks.contains(&end), "line {line} ends in a soft wrap");
        let (before, after) = (&page.text[..end], &page.text[end + 1..]);
        assert!(before.ends_with(char::is_alphabetic) && after.starts_with(char::is_alphabetic));
    }
}

/// The book's own soft hyphens, under the RS default (`manual`, no language): the line breaks at
/// one, with a hyphen drawn, and each is a char of the source.
#[test]
fn soft_hyphen_breaks_under_manual() {
    let shy = TEXT
        .replace("convenient", "con\u{AD}ve\u{AD}nient")
        .replace("expounding", "ex\u{AD}pound\u{AD}ing")
        .replace("recondite", "re\u{AD}con\u{AD}dite");
    let doc = support::chapter(&xhtml("", "", &format!("<p>{shy}</p>")), NARROW);
    let page = &doc.pages()[0];
    let blocks = support::blocks(&xhtml("", "", &format!("<p>{shy}</p>")));
    let block = blocks.text_blocks()[0];
    assert_eq!(block.text, shy, "only the book's soft hyphens");
    // Each is a source char: the offsets count it.
    assert!(block.source.windows(2).all(|w| w[1] == w[0] + 1));
    let drawn = hyphens(page);
    assert_eq!(drawn.len(), 1, "{}", page.text);
    assert_eq!(page.lines().nth(drawn[0].0), Some("to speak of him) was ex"));
    assert!(!page.text.contains(SOFT_HYPHEN));
    assert_eq!(copied(page), TEXT);

    // A soft hyphen at the block's end breaks nothing, so no hyphen is drawn there.
    let end = support::chapter(&xhtml("", "", "<p>convenient\u{AD}</p>"), NARROW);
    assert!(hyphens(&end.pages()[0]).is_empty());
    assert!(end.pages()[0].runs.iter().all(|r| !r.source.is_empty()));
}

#[test]
fn hyphens_none_strips_soft_hyphens() {
    let shy = TEXT
        .replace("convenient", "con\u{AD}ve\u{AD}nient")
        .replace("expounding", "ex\u{AD}pound\u{AD}ing");
    let doc = xhtml("", "p { hyphens: none }", &format!("<p>{shy}</p>"));
    let blocks = support::blocks(&doc);
    let block = blocks.text_blocks()[0];
    assert_eq!(block.text, TEXT, "the soft hyphens are taken out");
    // Their source chars are skipped, as collapsed whitespace is.
    let jumps = block.source.windows(2).filter(|w| w[1] == w[0] + 2).count();
    assert_eq!(jumps, 4);
    let chapter = support::chapter(&doc, NARROW);
    let page = &chapter.pages()[0];
    assert!(hyphens(page).is_empty());
    // No line breaks inside a word: each but the last ends at a space.
    let lines: Vec<&str> = page.lines().collect();
    assert!(lines[..lines.len() - 1].iter().all(|l| l.ends_with(' ')), "{lines:?}");
}

#[test]
fn hyphenation_follows_lang() {
    let doc = |attrs: &str, body: &str| xhtml(attrs, "body { hyphens: auto }", body);
    let first = |attrs: &str, body: &str| block_text(&doc(attrs, body), 0);
    // The root's language, with a region; case and `_` don't matter.
    assert_eq!(first(r#"xml:lang="en-GB""#, "<p>information</p>"), "in-for-ma-tion");
    assert_eq!(first("", r#"<p lang="EN_us">information</p>"#), "in-for-ma-tion");
    // The nearest wins; `xml:lang` beats `lang` on one element.
    assert_eq!(
        first(r#"xml:lang="en""#, r#"<p lang="de">Information</p>"#),
        "In-for-ma-ti-on"
    );
    assert_eq!(
        first(r#"lang="en""#, r#"<p lang="de" xml:lang="ru">информация</p>"#),
        "ин-фор-ма-ция"
    );
    assert_eq!(first(r#"lang="de""#, r#"<p lang="uk">інформація</p>"#), "ін-фор-ма-ція");
    // An inline element's language holds for its text only.
    assert_eq!(
        first(
            r#"xml:lang="en""#,
            r#"<p>information <span lang="de">Information</span></p>"#
        ),
        "in-for-ma-tion In-for-ma-ti-on"
    );
    // No language, an empty one, or one with no dictionary: no hyphenation.
    assert_eq!(first("", "<p>information</p>"), "information");
    assert_eq!(
        first(r#"xml:lang="en""#, r#"<p lang="">information</p>"#),
        "information"
    );
    assert_eq!(
        first(r#"xml:lang="en""#, r#"<p lang="ja">information</p>"#),
        "information"
    );
    // Short words aren't hyphenated, and fragments keep at least two chars (English three at
    // a word's end).
    assert_eq!(first(r#"xml:lang="en""#, "<p>paper above</p>"), "pa-per above");
    // A word in two languages isn't hyphenated; one the book gave soft hyphens keeps only
    // those (CSS Text 3); a trailing `<br/>` is no word.
    assert_eq!(
        first(r#"xml:lang="en""#, r#"<p>infor<span lang="de">mation</span></p>"#),
        "information"
    );
    assert_eq!(first(r#"xml:lang="en""#, "<p>in\u{AD}formation</p>"), "in-formation");
    assert_eq!(first(r#"xml:lang="en""#, "<p>information<br/></p>"), "in-for-ma-tion");
    // A combining mark is part of its word (a stress mark), and a break is never before one:
    // hypher sees the word without them.
    for (lang, word, hyphenated) in [
        ("ru", "информа\u{301}ция", "ин-фор-ма\u{301}-ция"),
        ("ru", "при\u{301}нципиально", "при\u{301}н-ци-пи-аль-но"),
        ("uk", "інформа\u{301}ція", "ін-фор-ма\u{301}-ція"),
        ("uk", "прекра\u{301}сний", "пре-кра\u{301}-сний"),
    ] {
        let attrs = format!(r#"xml:lang="{lang}""#);
        assert_eq!(first(&attrs, &format!("<p>{word}</p>")), hyphenated);
    }
    // Five letters at least: marks don't count.
    assert_eq!(first(r#"xml:lang="ru""#, "<p>мама ма\u{301}ма</p>"), "мама ма\u{301}ма");
}

/// An inserted soft hyphen adds no source text: it maps to the next char's source offset, and
/// it's in that char's span (so a style change at a break point starts with its soft hyphen).
#[test]
fn soft_hyphens_take_the_next_chars_source_and_span() {
    let doc = xhtml(
        r#"xml:lang="en""#,
        "p { hyphens: auto }",
        "<p>infor<i>mation</i> inform<i>ation</i></p>",
    );
    let blocks = support::blocks(&doc);
    let block = blocks.text_blocks()[0];
    assert_eq!(block.text.replace(SOFT_HYPHEN, "-"), "in-for-ma-tion in-for-ma-tion");
    let chars: Vec<char> = block.text.chars().collect();
    let mut real = Vec::new();
    for (k, c) in chars.iter().enumerate() {
        if *c == SOFT_HYPHEN {
            assert_eq!(block.source[k], block.source[k + 1], "char {k}");
        } else {
            real.push(block.source[k]);
        }
    }
    assert_eq!(
        real,
        (0..real.len()).collect::<Vec<_>>(),
        "the other chars keep their offsets"
    );
    let italic: Vec<String> = block
        .spans
        .iter()
        .filter(|s| s.style.italic)
        .map(|s| block.text[s.range.clone()].replace(SOFT_HYPHEN, "-"))
        .collect();
    assert_eq!(italic, ["-ma-tion", "a-tion"]);
}

/// Every hyphenated line end in The Time Machine's first chapter: an anchor on the last char
/// before the break, and on the first after it, lands on the page holding it.
#[test]
fn anchors_inside_hyphenated_words_round_trip() {
    let d = support::time_machine_chapter_1();
    let chapter = support::chapter_with(d.document(), &d.book, support::VIEWPORT);
    let mut checked = 0;
    for (p, page) in chapter.pages().iter().enumerate() {
        for (line, _) in hyphens(page) {
            let s = &page.segments[line];
            let next = page.segments.get(line + 1).map_or(p + 1, |_| p);
            for (offset, on) in [(s.source.end - 1, p), (s.source.end, next)] {
                let anchor = ook_core::TextAnchor {
                    path: s.path.to_vec(),
                    offset,
                };
                assert_eq!(chapter.page_of(&anchor), on, "{anchor}");
            }
            checked += 1;
        }
    }
    assert!(checked >= 10, "{checked} hyphenated line ends");
}

/// The drawn hyphen is underlined (or struck) with its word: the decoration runs under it.
#[test]
fn hyphen_carries_its_words_decoration() {
    let chapter = english("p { hyphens: auto; text-decoration: underline }", TEXT);
    let page = &chapter.pages()[0];
    let drawn = hyphens(page);
    assert!(!drawn.is_empty());
    for (line, run) in drawn {
        let [top, height] = [line_rects(page, line)[0][1], line_rects(page, line)[0][3]];
        let right = page
            .fills
            .iter()
            .filter(|f| f[1] > top && f[1] < top + height)
            .map(|f| f[0] + f[2])
            .fold(f32::MIN, f32::max);
        let advance = right - run.glyphs[0].x;
        assert!(
            advance > 2.0 && advance < 8.0,
            "line {line}: underline ends {advance} pt past the hyphen's start"
        );
    }
}

/// Synthesized small caps (Plex Mono has none) shape a copy of the text at its byte offsets: the
/// soft hyphens keep their place in it, the page text keeps the source's case, and the hyphen
/// is the face's, at the text's full size.
#[test]
fn hyphenation_in_synthesized_small_caps() {
    let chapter = english(
        "p { hyphens: auto; font-family: monospace; font-variant: small-caps }",
        TEXT,
    );
    let page = &chapter.pages()[0];
    let drawn = hyphens(page);
    assert!(!drawn.is_empty(), "{}", page.text);
    assert_eq!(copied(page), TEXT);
    for (_, run) in drawn {
        assert_eq!(run.size, 16.0);
        assert_eq!(run.glyphs[0].id, glyph(run, '\u{2010}').max(glyph(run, '-')));
    }
    assert!(
        page.runs.iter().any(|r| (r.size - 16.0 * 0.7).abs() < 0.01),
        "small caps"
    );
}

/// In a right-to-left block, a hyphen still follows its word's last letter in the word's
/// direction: Latin text runs left to right, so its hyphen is right of the letter; Arabic (the
/// book's own soft hyphens: hypher has no Arabic) runs right to left, so its hyphen is left of
/// it. The bundled faces have no Arabic glyphs (#155's decision 1), but the missing-glyph boxes
/// have widths, so the order shows. (Not Hebrew: Unicode's line breaking never breaks after a
/// Hebrew letter and a soft hyphen, UAX #14's LB21a.)
#[test]
fn hyphenation_in_rtl_block() {
    let chapter = english("p { hyphens: auto; direction: rtl }", TEXT);
    let page = &chapter.pages()[0];
    let drawn = hyphens(page);
    assert!(!drawn.is_empty(), "{}", page.text);
    assert_eq!(copied(page), TEXT);
    for (line, run) in drawn {
        let r = last_rect(page, line);
        assert!((run.glyphs[0].x - (r[0] + r[2])).abs() < 0.01, "line {line}");
    }

    // The Time Machine's first words in Arabic, with a soft hyphen in the middle of each longer
    // word.
    let arabic: String = "كان مسافر الزمن يشرح لنا مسألة غامضة وكانت عيناه الرماديتان تلمعان"
        .split(' ')
        .map(|w| {
            let chars: Vec<char> = w.chars().collect();
            match chars.len() {
                n if n >= 4 => format!(
                    "{}\u{AD}{}",
                    chars[..n / 2].iter().collect::<String>(),
                    chars[n / 2..].iter().collect::<String>()
                ),
                _ => w.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let doc = xhtml(r#"xml:lang="ar" dir="rtl""#, "", &format!("<p>{arabic}</p>"));
    let chapter = support::chapter(
        &doc,
        Viewport {
            width: 66.0,
            height: 860.0,
        },
    );
    let page = &chapter.pages()[0];
    let drawn = hyphens(page);
    assert!(!drawn.is_empty(), "{}", page.text);
    for (line, run) in drawn {
        let r = last_rect(page, line);
        let advance = r[0] - run.glyphs[0].x;
        assert!(
            advance > 2.0 && advance < 8.0,
            "line {line}: the hyphen is {advance} pt left of its letter"
        );
    }
}

/// The rect of line `line`'s last char.
fn last_rect(page: &Page, line: usize) -> [f32; 4] {
    *line_rects(page, line).last().expect("a char")
}

/// A word that changes style at its break (`infor<u>mation</u>`): the soft hyphen is in the
/// second style's glyph run, but one hyphen is drawn, by the glyph run of the char before it.
/// An underline alone keeps the word in one parley run of two glyph runs; italic is another face,
/// so another run. In a right-to-left word whose last letter before the break has a glyph run
/// of its own (`مسا<u>ف</u>`, the book's soft hyphen after it), the runs after it on the line
/// are left of it. Swept across column widths until a line breaks there.
#[test]
fn one_hyphen_where_a_word_changes_style_at_its_break() {
    let latin = |tag: &str| {
        let word = format!("infor<{tag}>mation</{tag}>");
        (
            r#"xml:lang="en""#,
            format!("<p>Some {word} and more {word} and {word}</p>"),
            "infor",
        )
    };
    let arabic = "مسا<u>ف</u>\u{AD}ر";
    let cases = [
        latin("u"),
        latin("i"),
        (
            r#"dir="rtl""#,
            format!("<p>{arabic} {arabic} كان {arabic} {arabic}</p>"),
            "مساف",
        ),
    ];
    for (attrs, body, before) in cases {
        let doc = xhtml(attrs, "p { hyphens: auto }", &body);
        let mut breaks_there = 0;
        for width in (60..300).step_by(3) {
            let chapter = support::chapter(
                &doc,
                Viewport {
                    width: width as f32,
                    height: 860.0,
                },
            );
            let page = &chapter.pages()[0];
            let drawn = hyphens(page);
            let hyphen_glyphs = page
                .runs
                .iter()
                .flat_map(|r| r.glyphs.iter().map(move |g| (r, g.id)))
                .filter(|(r, id)| *id == glyph(r, '\u{2010}'))
                .count();
            assert_eq!(
                hyphen_glyphs,
                drawn.len(),
                "{body} at width {width}: one hyphen per hyphenated line"
            );
            breaks_there += drawn
                .iter()
                .filter(|(l, _)| page.lines().nth(*l).unwrap().ends_with(before))
                .count();
        }
        assert!(breaks_there > 0, "{body}: no width breaks at the style change");
    }
}

/// Every break inside a stress-marked word draws a hyphen, and no line starts with a lone
/// combining mark (a break before a mark would put it on the next line's soft hyphen, with no
/// hyphen drawn). Swept across column widths.
#[test]
fn every_break_in_a_marked_word_draws_a_hyphen() {
    for (lang, text) in [
        (
            "ru",
            "при\u{301}нципиально информа\u{301}ция при\u{301}нципиально информа\u{301}ция",
        ),
        (
            "uk",
            "прекра\u{301}сний інформа\u{301}ція прекра\u{301}сний інформа\u{301}ція",
        ),
    ] {
        let doc = xhtml(
            &format!(r#"xml:lang="{lang}""#),
            "p { hyphens: auto }",
            &format!("<p>{text}</p>"),
        );
        let mut breaks = 0;
        for width in (70..260).step_by(2) {
            let chapter = support::chapter(
                &doc,
                Viewport {
                    width: width as f32,
                    height: 860.0,
                },
            );
            let page = &chapter.pages()[0];
            let drawn: Vec<usize> = hyphens(page).into_iter().map(|(l, _)| l).collect();
            let lines: Vec<&str> = page.lines().collect();
            let in_word = |c: char| c.is_alphabetic() || c == '\u{301}';
            for (l, pair) in lines.windows(2).enumerate() {
                assert!(
                    !pair[1].starts_with('\u{301}'),
                    "{lang} at {width}: line {} starts with a mark",
                    l + 1
                );
                if pair[0].ends_with(in_word) && pair[1].starts_with(in_word) {
                    assert!(
                        drawn.contains(&l),
                        "{lang} at {width}: {:?} breaks in a word with no hyphen",
                        pair[0]
                    );
                    breaks += 1;
                }
            }
        }
        assert!(breaks > 10, "{lang}: {breaks} breaks in words");
    }
}

/// At the largest font size and the smallest margins (250 %, 50 %: a 12 pt gutter), a hyphen
/// hanging into the margin still ends a point inside the page: the gutter grows to a body
/// hyphen and a point (#155's decision 2), in every font choice's face (#205: Fira Sans's hyphen
/// is wider than Literata's).
#[test]
fn hanging_hyphen_stays_on_the_page() {
    let d = support::time_machine_chapter_1();
    for font_family in ook_core::FontFamily::ALL {
        let settings = ook_core::Typography {
            font_family,
            font_size: 250,
            page_margins: 50,
            ..ook_core::Typography::default()
        };
        let chapter = ook_layout::ReaderEngine::new()
            .paginate(d.document(), &d.book, &settings, support::VIEWPORT)
            .expect("the chapter lays out");
        let mut checked = 0;
        for page in chapter.pages() {
            for (line, run) in hyphens(page) {
                let font = FontRef::from_index(run.font.data.data(), run.font.index as usize).expect("a face");
                let g = run.glyphs[0];
                let advance = font.glyph_metrics(&[]).scale(run.size).advance_width(g.id as u16);
                assert!(
                    g.x + advance <= page.width - 1.0 + 0.01,
                    "{font_family:?} line {line}: the hyphen ends at {} on a {} pt page",
                    g.x + advance,
                    page.width
                );
                checked += 1;
            }
        }
        assert!(checked >= 10, "{font_family:?}: {checked} hyphens");
    }
}
