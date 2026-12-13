//! [`Page`]: the contract every book engine returns (ADR-0001). Rune-free and `Send`, so it's
//! built on a worker thread and handed to the UI.

use std::ops::Range;

use ook_core::TextAnchor;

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
    /// One **link region** per link on the page, in the order their first pieces come (#181).
    pub links: Vec<LinkRegion>,
    /// The images on the page, in reading order (#182): each **replaced block** and each image
    /// inline in a line. They have no page text.
    pub images: Vec<PageImage>,
    /// The page's **missing glyphs** (#185): each char of its text that no face in its font
    /// stack has, in drawing order, once per place it's drawn. Each draws a placeholder (`�`),
    /// not the face's blank box; an invisible formatting char beside one isn't listed. (A list
    /// marker is digits, Latin letters and `.`, which Literata, at the end of every stack, has.)
    pub missing: Vec<char>,
}

/// An image on a [`Page`] (#182): where it's drawn, the element it came from (a page that
/// starts with a replaced block anchors to it, ADR-0003), and what to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct PageImage {
    /// Its box, `[x, y, w, h]` in page points. The image is drawn inside it, its aspect kept.
    pub rect: [f32; 4],
    /// The `img` or `svg` element's path.
    pub path: ElementPath,
    pub source: ImageSource,
    /// A **replaced block**, as opposed to an image inline in a line of text.
    pub block: bool,
    /// For an inline image that opens its text block, with none of the block's text before it (a
    /// drop cap or an initial, #186): the block's index in the chapter, as [`Segment::block`]. A
    /// screen reader reads it before the block (decision 8 on #216, refined on #230), any other
    /// inline image after it. `None` for a replaced block. A text block also starts where a
    /// replaced block or a float split a paragraph, so an image right after such a split opens
    /// the block that goes on after it.
    pub opens_block: Option<usize>,
    /// Its description (`alt`), `None` for none or an empty one (#184): a screen reader reads
    /// it. An image in a link is also a piece of that link's region, with no text.
    pub alt: Option<String>,
    /// For an image in a link, its region's index in [`Page::links`].
    pub link: Option<usize>,
}

/// What an image draws (#182).
#[derive(Clone, PartialEq)]
pub enum ImageSource {
    /// The file at this zip path (an `img`'s `src`, or the one image an SVG wraps).
    Href(String),
    /// An inline `<svg>`, written out as a file.
    Svg(std::sync::Arc<[u8]>),
}

impl std::fmt::Debug for ImageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageSource::Href(href) => write!(f, "{href}"),
            ImageSource::Svg(bytes) => write!(f, "inline svg ({} bytes)", bytes.len()),
        }
    }
}

/// The part of a page one link covers (a **link region**): its target as the book wrote it,
/// and a piece per line it covers here. A link across a page break has a region on each page.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkRegion {
    /// The `href` as the book wrote it: resolving it is `ook-core`'s (#17).
    pub href: String,
    /// The `a` element's path: what tells this link from another with the same `href`.
    pub path: ElementPath,
    pub fragments: Vec<LinkFragment>,
}

/// One line's piece of a [`LinkRegion`].
#[derive(Clone, Debug, PartialEq)]
pub struct LinkFragment {
    /// Its `[x, y, w, h]` in page points: the union of its chars' boxes.
    pub rect: [f32; 4],
    /// Its byte range in [`Page::text`]; `None` for a piece with no text (an image in a link,
    /// #184).
    pub text: Option<Range<usize>>,
}

impl Page {
    /// The page's lines, as the reader sees them.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split_terminator('\n')
    }

    /// The anchors of a selection from byte `start` of [`Page::text`] up to byte `end` (#219):
    /// the first and the one-past-the-last char it holds, end exclusive (ADR-0003's addendum).
    /// The bytes must be char boundaries of the text (a Rune selection's are; this panics on a
    /// byte inside a char). A line's `'\n'` (a soft wrap, a block's end, a `<br/>`) and a table
    /// row's cell gap ([`CELL_GAP`](crate::blocks::CELL_GAP)) aren't chars of the source and never count: a selection that
    /// starts on one starts at the next char, and one that ends just after one ends after the char
    /// before it. `None` if the bytes hold no char.
    pub fn selection_anchors(&self, start: usize, end: usize) -> Option<(TextAnchor, TextAnchor)> {
        let (first, first_at) = self.char_from(start)?;
        let (last, last_at) = self.char_before(end)?;
        (first_at <= last_at).then(|| {
            let past = TextAnchor {
                offset: last.offset + 1,
                ..last
            };
            (first, past)
        })
    }

    /// The first char of the source at or after byte `at` of the text, as its anchor and its byte.
    fn char_from(&self, at: usize) -> Option<(TextAnchor, usize)> {
        for s in self.segments.iter().filter(|s| s.text.end > at) {
            let from = at.max(s.text.start);
            let before = self.text[s.text.start..from].chars().count();
            for (n, (i, _)) in self.text[from..s.text.end].char_indices().enumerate() {
                if let Some(offset) = s.source_of(before + n) {
                    return Some((anchor(s, offset), from + i));
                }
            }
        }
        None
    }

    /// The last char of the source before byte `at` of the text, as its anchor and its byte.
    fn char_before(&self, at: usize) -> Option<(TextAnchor, usize)> {
        for s in self.segments.iter().rev().filter(|s| s.text.start < at) {
            let line = &self.text[s.text.start..at.min(s.text.end)];
            let count = line.chars().count();
            for (k, (i, _)) in line.char_indices().rev().enumerate() {
                if let Some(offset) = s.source_of(count - 1 - k) {
                    return Some((anchor(s, offset), s.text.start + i));
                }
            }
        }
        None
    }

    /// Adds a line's piece of the link `href` (the `a` at `path`) to its region, which it starts
    /// if it's the link's first piece on the page.
    /// Returns the region's index in [`Page::links`].
    pub(crate) fn add_link(&mut self, href: &str, path: &ElementPath, fragment: LinkFragment) -> usize {
        match self.links.iter().position(|r| r.path == *path) {
            Some(i) => {
                self.links[i].fragments.push(fragment);
                i
            }
            None => {
                self.links.push(LinkRegion {
                    href: href.to_owned(),
                    path: path.clone(),
                    fragments: vec![fragment],
                });
                self.links.len() - 1
            }
        }
    }

    /// How far the page's contents reach now: [`Page::truncate`] takes it back there.
    pub(crate) fn mark(&self) -> PageMark {
        PageMark(
            self.parts().map(|part| part.len()),
            self.links.iter().map(|r| r.fragments.len()).collect(),
        )
    }

    /// Drops everything added since `mark` (the paginator stepping back to an earlier break).
    pub(crate) fn truncate(&mut self, mark: PageMark) {
        let PageMark(parts, links) = mark;
        for (part, len) in self.parts_mut().into_iter().zip(parts) {
            part.truncate(len);
        }
        // A region's pieces only grow, and regions are only added: the ones the mark saw keep
        // their pieces then, and the rest go.
        self.links.truncate(links.len());
        for (region, len) in self.links.iter_mut().zip(links) {
            region.fragments.truncate(len);
        }
    }

    /// Every part of the page that grows as lines are added. The destructuring names each
    /// field, so a new one doesn't compile until it's sorted into a part or the size.
    fn parts(&self) -> [&dyn Part; 8] {
        let Page {
            width: _,
            height: _,
            runs,
            fills,
            text,
            rects,
            soft_breaks,
            segments,
            // Regions grow piece by piece: [`Page::mark`] counts them itself.
            links: _,
            images,
            missing,
        } = self;
        [runs, fills, text, rects, soft_breaks, segments, images, missing]
    }

    fn parts_mut(&mut self) -> [&mut dyn Part; 8] {
        let Page {
            width: _,
            height: _,
            runs,
            fills,
            text,
            rects,
            soft_breaks,
            segments,
            links: _,
            images,
            missing,
        } = self;
        [runs, fills, text, rects, soft_breaks, segments, images, missing]
    }

    /// Whether anything is on the page yet: a line or an image.
    pub(crate) fn has_content(&self) -> bool {
        !self.text.is_empty() || !self.images.is_empty()
    }
}

/// A [`Page`]'s contents' lengths, from [`Page::mark`]: its parts', and each link region's
/// pieces'.
#[derive(Clone, Debug)]
pub(crate) struct PageMark([usize; 8], Vec<usize>);

/// A page part that only grows: a list or the text.
trait Part {
    fn len(&self) -> usize;
    fn truncate(&mut self, len: usize);
}

impl<T> Part for Vec<T> {
    fn len(&self) -> usize {
        Vec::len(self)
    }

    fn truncate(&mut self, len: usize) {
        Vec::truncate(self, len);
    }
}

impl Part for String {
    fn len(&self) -> usize {
        String::len(self)
    }

    fn truncate(&mut self, len: usize) {
        String::truncate(self, len);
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
    /// Faux bold and the faux italic's slant in degrees, which parley asks for when the face
    /// it picked is lighter or more upright than the text asks for (#183: an embedded family
    /// with no bold or italic face). `raster` draws them.
    pub embolden: bool,
    pub skew: Option<f32>,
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

/// The anchor at `offset` of segment `s`'s element.
fn anchor(s: &Segment, offset: usize) -> TextAnchor {
    TextAnchor {
        path: s.path.to_vec(),
        offset,
    }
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
    /// For each char of the line's text, its offset in the source element's text, in chars
    /// (#219), as `u32` (the top bit, [`NOT_SOURCE`], marks a char that isn't the source's):
    /// what turns a place in the page text into a [`TextAnchor`]. A soft hyphen has no char here,
    /// and neither has the hyphen drawn at a soft-hyphen break, which isn't text.
    pub chars: Vec<u32>,
}

/// Set in a [`Segment::chars`] entry for a char the source doesn't have: a table row's
/// [`CELL_GAP`](crate::blocks::CELL_GAP), which points at the next cell's first char.
pub(crate) const NOT_SOURCE: u32 = 1 << 31;

impl Segment {
    /// The source offset of the line's `n`th char, or `None` for a char that isn't the source's.
    pub(crate) fn source_of(&self, n: usize) -> Option<usize> {
        let c = *self.chars.get(n)?;
        (c & NOT_SOURCE == 0).then_some(c as usize)
    }
}
