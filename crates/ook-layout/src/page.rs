//! [`Page`]: the contract every book engine returns (ADR-0001). Rune-free and `Send`, so it's
//! built on a worker thread and handed to the UI.

use std::ops::Range;

use crate::blocks::ElementPath;

/// One laid-out screenful of a content document.
#[derive(Clone, Debug)]
pub struct Page {
    /// The page size in points (the viewport it was laid out for).
    pub width: f32,
    pub height: f32,
    pub runs: Vec<GlyphRun>,
    /// Filled `[x, y, w, h]` rects in page points, drawn in the theme's ink under the glyphs:
    /// borders, rules, text decorations and list markers that aren't glyphs (slice 6). They
    /// have no page text.
    pub fills: Vec<[f32; 4]>,
    /// The page's text: each visual line followed by `'\n'`.
    pub text: String,
    /// One `[x, y, w, h]` box in page points per char of `text`; `[0; 4]` for the line ends.
    pub rects: Vec<[f32; 4]>,
    /// Byte offsets in `text` of the `'\n'`s that are soft wraps inside a block (as opposed to
    /// block ends and `<br/>`s). Copying drops them.
    pub soft_breaks: Vec<usize>,
    /// Where each line's text came from, in page order.
    pub segments: Vec<Segment>,
}

impl Page {
    /// The page's lines, as the reader sees them.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split_terminator('\n')
    }
}

/// One positioned glyph run: a font at a size and its glyphs. Owned, so a page can be
/// rasterized on any thread.
#[derive(Clone)]
pub struct GlyphRun {
    pub font: parley::FontData,
    pub size: f32,
    /// Normalized variation coordinates (empty for static faces).
    pub coords: Vec<i16>,
    pub glyphs: Vec<Glyph>,
    /// The run's source element (ADR-0003).
    pub path: ElementPath,
    /// The run's range in that element's source text, in chars.
    pub source: Range<usize>,
}

impl std::fmt::Debug for GlyphRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphRun")
            .field("size", &self.size)
            .field("glyphs", &self.glyphs.len())
            .field("path", &self.path)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// A glyph id at its pen position: `x` and the baseline `y`, in page points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// One line's stretch of page text and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// Byte range in [`Page::text`], without the line's `'\n'`.
    pub text: Range<usize>,
    /// The text block's index in the chapter, in reading order.
    pub block: usize,
    /// The source element (ADR-0003).
    pub path: ElementPath,
    /// The line's range in the source element's text, in chars: from its first char up to the
    /// next line's first char, so it includes the whitespace collapsing removed.
    pub source: Range<usize>,
}
