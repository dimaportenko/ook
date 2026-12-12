//! The reading settings applied after a settings-free cascade (ADR-0002, #204): a typography
//! change restyles the kept blocks with no parse, and the pass that writes the settings in writes
//! every property that follows them.

use crate::support;

use ook_core::Typography;
use ook_layout::style::Size;
use ook_layout::{Block, BlockTree, ContentDocument, NoResources, ReaderEngine};

/// A typography change lays the kept, settings-free blocks out again without parsing (#204):
/// `ReaderEngine::parses` stays where `style` left it across restyles under three typographies,
/// and the pages do change.
#[test]
fn typography_change_reuses_cascade() {
    let d = support::time_machine_chapter_1();
    let mut engine = support::book_engine(&d.book);
    let mut styled = engine.style(d.document(), &d.book).expect("the chapter parses");
    let parsed = engine.parses();
    let mut counts = Vec::new();
    for font_size in [100, 150, 75] {
        let settings = Typography {
            font_size,
            ..Typography::default()
        };
        counts.push(engine.restyle(&mut styled, &settings, support::VIEWPORT).pages().len());
    }
    assert_eq!(engine.parses(), parsed, "a restyle parsed the chapter again");
    assert!(counts[1] > counts[0] && counts[2] < counts[0], "page counts {counts:?}");
}

/// Every length that follows the font size, in `em` and `%` (`.em`), against the same in pixels
/// (`.px`): the heading's size, the indent, the margins, the padding, the borders, the letter
/// and word spacing of a run, and an image's size inline and as a block.
const DOCUMENT: &str = r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><style>
.em { text-indent: 2em; margin: 1em 0 0 50%; padding: 0.5em; border: 0.25em solid; word-spacing: 0.2em; letter-spacing: 0.05em }
.px { text-indent: 10px; margin: 12px 0 0 6px; padding: 4px; border: 2px solid; word-spacing: 3px; letter-spacing: 2px }
.em span { letter-spacing: 0.1em }
.px span { letter-spacing: 1px }
.em svg { width: 2em }
.px svg { width: 20px }
div.em svg { width: 3em; max-height: 4em; margin-top: 1em }
</style></head><body>
<h2 style="font-size: 1.5em">Heading</h2>
<p class="em">Em <span>spaced</span> <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg> text.</p>
<p class="px">Px <span>spaced</span> <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg> text.</p>
<div class="em"><svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg></div>
</body></html>"#;

/// Each length of the document's blocks that follows the font size, or would if it were in `em`,
/// named, in points.
fn lengths(tree: &BlockTree) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    let size = |s: Option<Size>| match s {
        Some(Size::Pt(pt)) => pt,
        other => panic!("not a length: {other:?}"),
    };
    for block in tree.text_blocks() {
        let class = block.text.split_whitespace().next().unwrap_or_default().to_lowercase();
        let s = &block.style;
        out.push((format!("{class} font size"), s.font_size));
        if class == "heading" {
            continue;
        }
        for (side, m) in ["top", "right", "bottom", "left"].iter().zip(s.margin) {
            out.push((format!("{class} margin {side}"), m));
        }
        for (side, p) in ["top", "right", "bottom", "left"].iter().zip(s.padding) {
            out.push((format!("{class} padding {side}"), p));
        }
        for (side, b) in ["top", "right", "bottom", "left"].iter().zip(s.border) {
            out.push((format!("{class} border {side}"), b));
        }
        out.push((format!("{class} indent"), s.text_indent));
        out.push((format!("{class} letter spacing"), s.letter_spacing));
        out.push((format!("{class} word spacing"), s.word_spacing));
        let spaced = block
            .spans
            .iter()
            .find(|s| &block.text[s.range.clone()] == "spaced")
            .unwrap();
        out.push((format!("{class} run size"), spaced.style.font_size));
        out.push((format!("{class} run letter spacing"), spaced.style.letter_spacing));
        out.push((format!("{class} run word spacing"), spaced.style.word_spacing));
        out.push((
            format!("{class} inline image width"),
            size(block.images[0].image.size.width),
        ));
    }
    let figure = tree.body.children.iter().find_map(|b| match b {
        Block::Container(div) => div.children.iter().find_map(|b| match b {
            Block::Replaced(r) => Some(r),
            _ => None,
        }),
        _ => None,
    });
    let figure = figure.unwrap_or_else(|| panic!("no replaced block: {tree}"));
    out.push(("block image width".into(), size(figure.image.size.width)));
    out.push(("block image max height".into(), size(figure.image.size.max_height)));
    // The element's own style says it too, as `blocks` hands it out.
    out.push(("block image's style width".into(), size(figure.style.size.width)));
    out.push(("block image margin top".into(), figure.style.margin[0]));
    out
}

/// The settings pass writes every property that follows them (ADR-0002, #204), from what the
/// cascade kept: at 200 % each length in `em` doubles and each in pixels stays (the margin in
/// `%` is of the font size here, as layout has no widths), and every block takes the line height.
#[test]
fn apply_writes_every_reader_owned_property() {
    let blocks = |settings: &Typography| {
        let document = ContentDocument {
            href: "text/chapter.xhtml",
            bytes: DOCUMENT.as_bytes(),
        };
        ReaderEngine::new()
            .blocks(document, &NoResources, settings)
            .expect("the document parses")
    };
    let at = blocks(&Typography::default());
    let big = Typography {
        font_size: 200,
        line_height: 180,
        ..Typography::default()
    };
    let doubled = blocks(&big);
    let (at, doubled) = (lengths(&at), lengths(&doubled));
    assert_eq!(at.len(), doubled.len());
    for ((name, a), (_, b)) in at.iter().zip(&doubled) {
        let follows = !name.starts_with("px") || name.ends_with("font size") || name.ends_with("run size");
        let expected = if follows { a * 2.0 } else { *a };
        assert_eq!(*b, expected, "{name}: {a} at 100 %, {b} at 200 %");
    }
    // Every length that follows is set: a 0 would double to 0.
    let zero: Vec<&String> = (at.iter())
        .filter(|(name, a)| *a == 0.0 && !name.contains("right") && !name.contains("bottom"))
        .map(|(name, _)| name)
        .collect();
    assert!(zero.is_empty(), "lengths the document sets came out 0: {zero:?}");
    let tree = blocks(&big);
    assert!(
        tree.text_blocks().iter().all(|b| b.style.line_height == 1.8),
        "the line height is the setting's"
    );
}
