//! PROTOTYPE (ook #7, "Spike a paginated, selectable chapter in Rune"). Throwaway.
//!
//! Rune-free stand-in for `ook-layout`: XHTML chapter -> blocks -> parley lines -> pages, then
//! per page a CPU raster of its glyphs and one `[x, y, w, h]` box per char for the selection
//! layer. Nothing here knows about Rune; `book-view` only consumes `Page`.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use parley::fontique::{Blob, FontInfoOverride};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontData, FontFamily, FontFamilyName, FontStyle,
    FontWeight, IndentOptions, Layout, LayoutContext, LineHeight, PositionedLayoutItem,
    StyleProperty,
};
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};

// ── Block model (tiny subset of the real one) ───────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Heading,
    Para { first: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Inline {
    Italic,
    Bold,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
    pub spans: Vec<(Range<usize>, Inline)>,
}

/// Parse an XHTML content document into blocks: `h1..h6` and `p`, with `i/em/cite` and
/// `b/strong` inline styles, CSS-ish whitespace collapsing and `<br/>` as a hard break.
pub fn parse_chapter(xhtml: &str) -> Result<Vec<Block>, String> {
    let doc = roxmltree::Document::parse(xhtml).map_err(|e| e.to_string())?;
    let body = doc
        .descendants()
        .find(|n| n.has_tag_name("body"))
        .ok_or("no <body>")?;
    let mut blocks = Vec::new();
    let mut seen_para = false;
    walk_blocks(body, &mut blocks, &mut seen_para);
    Ok(blocks)
}

fn walk_blocks(node: roxmltree::Node, out: &mut Vec<Block>, seen_para: &mut bool) {
    for child in node.children().filter(|n| n.is_element()) {
        let tag = child.tag_name().name();
        let kind = match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(Kind::Heading),
            "p" => {
                let first = !*seen_para;
                Some(Kind::Para { first })
            }
            _ => None,
        };
        match kind {
            Some(kind) => {
                let mut b = InlineBuilder::default();
                b.walk(child, None);
                let (text, spans) = b.finish();
                if text.is_empty() {
                    continue;
                }
                if matches!(kind, Kind::Heading) {
                    *seen_para = false;
                } else {
                    *seen_para = true;
                }
                out.push(Block { kind, text, spans });
            }
            None => walk_blocks(child, out, seen_para),
        }
    }
}

#[derive(Default)]
struct InlineBuilder {
    text: String,
    spans: Vec<(Range<usize>, Inline)>,
    pending_space: bool,
}

impl InlineBuilder {
    fn walk(&mut self, node: roxmltree::Node, style: Option<Inline>) {
        for child in node.children() {
            if child.is_text() {
                self.push_text(child.text().unwrap_or(""));
            } else if child.is_element() {
                let tag = child.tag_name().name();
                if tag == "br" {
                    self.text.push('\n');
                    self.pending_space = false;
                    continue;
                }
                let s = match tag {
                    "i" | "em" | "cite" => Some(Inline::Italic),
                    "b" | "strong" => Some(Inline::Bold),
                    _ => None,
                };
                // Flush a pending space before the span starts so it stays outside the span.
                if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
                    self.text.push(' ');
                }
                self.pending_space = false;
                let start = self.text.len();
                self.walk(child, s.or(style));
                if let Some(s) = s {
                    let end = self.text.len();
                    if end > start {
                        self.spans.push((start..end, s));
                    }
                }
            }
        }
    }

    fn push_text(&mut self, t: &str) {
        for c in t.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                self.pending_space = true;
            } else {
                if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
                    self.text.push(' ');
                }
                self.pending_space = false;
                self.text.push(c);
            }
        }
    }

    fn finish(self) -> (String, Vec<(Range<usize>, Inline)>) {
        (self.text, self.spans)
    }
}

// ── Pages ───────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct PageStyle {
    pub width: f32,
    pub height: f32,
    pub margin_x: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub indent_em: f32,
}

impl Default for PageStyle {
    fn default() -> Self {
        Self {
            width: 600.0,
            height: 860.0,
            margin_x: 48.0,
            margin_top: 56.0,
            margin_bottom: 56.0,
            font_size: 19.0,
            line_height: 1.45,
            indent_em: 1.5,
        }
    }
}

/// One positioned glyph run, owned (no parley lifetimes), so a page can raster on any thread.
#[derive(Clone)]
pub struct PageRun {
    pub font: FontData,
    pub size: f32,
    pub coords: Vec<i16>,
    /// `(glyph id, x, baseline y)` in page points.
    pub glyphs: Vec<(u32, f32, f32)>,
}

/// Where a page byte came from: page bytes `page` hold block `block` bytes `src`.
#[derive(Clone, Debug)]
pub struct Seg {
    pub page: Range<usize>,
    pub block: usize,
    pub src: Range<usize>,
}

#[derive(Clone)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub runs: Vec<PageRun>,
    /// Page text: each visual line followed by `'\n'` (PositionedText splits lines on it).
    pub text: String,
    /// One box per `char` of `text`, `[0; 4]` for the line-break chars.
    pub rects: Vec<[f32; 4]>,
    /// Byte offsets of `'\n'`s that are soft wraps inside a paragraph (dropped on read-back).
    pub soft_breaks: Vec<usize>,
    pub segs: Vec<Seg>,
}

impl Page {
    /// The selected string as a reader means it: soft wraps removed, paragraph ends kept.
    pub fn readable(&self, range: Range<usize>) -> String {
        let mut s = String::new();
        for (i, c) in self.text[range.clone()].char_indices() {
            let at = range.start + i;
            if c == '\n' && self.soft_breaks.binary_search(&at).is_ok() {
                continue;
            }
            s.push(c);
        }
        s
    }

    /// Layout-independent anchor for a page byte: `(block index, byte offset in block)`.
    pub fn anchor(&self, at: usize) -> Option<(usize, usize)> {
        self.segs
            .iter()
            .find(|s| s.page.start <= at && at < s.page.end)
            .map(|s| (s.block, s.src.start + (at - s.page.start)))
    }
}

pub struct Typesetter {
    fcx: FontContext,
    lcx: LayoutContext<()>,
    family: String,
}

impl Typesetter {
    /// `fonts`: bundled faces (regular, italic, bold); the first one's family is the book face.
    pub fn new(fonts: &[&'static [u8]]) -> Self {
        let mut fcx = FontContext::new();
        let mut family = None;
        for bytes in fonts {
            let blob = Blob::new(Arc::new(*bytes));
            let reg = fcx.collection.register_fonts(blob, None::<FontInfoOverride>);
            if family.is_none()
                && let Some((id, _)) = reg.first()
            {
                family = fcx.collection.family_name(*id).map(str::to_owned);
            }
        }
        Self { fcx, lcx: LayoutContext::new(), family: family.unwrap_or_else(|| "serif".into()) }
    }

    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn paginate(&mut self, blocks: &[Block], st: &PageStyle) -> Vec<Page> {
        let content_w = st.width - 2.0 * st.margin_x;
        let content_h = st.height - st.margin_top - st.margin_bottom;
        let mut pages = Vec::new();
        let mut page = new_page(st);
        let mut y = 0.0f32;

        for (bi, block) in blocks.iter().enumerate() {
            let heading = matches!(block.kind, Kind::Heading);
            let fs = if heading { st.font_size * 1.35 } else { st.font_size };
            let layout = self.layout_block(block, fs, st, content_w);

            if heading && y > 0.0 {
                y += st.font_size * st.line_height * 2.0;
            }
            let lines: Vec<_> = layout.lines().collect();
            for line in &lines {
                let m = *line.metrics();
                let lh = m.block_max_coord - m.block_min_coord;
                if y + lh > content_h + 0.01 && !page.runs.is_empty() {
                    pages.push(std::mem::replace(&mut page, new_page(st)));
                    y = 0.0;
                }
                let dy = st.margin_top + y - m.block_min_coord;
                let dx = st.margin_x;
                place_line(&mut page, line, bi, &block.text, dx, dy, m.block_min_coord + dy, lh);
                y += lh;
            }
            if heading {
                y += st.font_size * st.line_height;
            }
        }
        if !page.runs.is_empty() {
            pages.push(page);
        }
        pages
    }

    fn layout_block(&mut self, block: &Block, fs: f32, st: &PageStyle, width: f32) -> Layout<()> {
        let heading = matches!(block.kind, Kind::Heading);
        let mut b = self.lcx.ranged_builder(&mut self.fcx, &block.text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::Single(FontFamilyName::Named(
            Cow::Owned(self.family.clone()),
        ))));
        b.push_default(StyleProperty::FontSize(fs));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(st.line_height)));
        if heading {
            b.push_default(StyleProperty::FontWeight(FontWeight::new(600.0)));
        }
        for (r, s) in &block.spans {
            match s {
                Inline::Italic => b.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone()),
                Inline::Bold => b.push(StyleProperty::FontWeight(FontWeight::new(600.0)), r.clone()),
            }
        }
        let mut layout = b.build(&block.text);
        if matches!(block.kind, Kind::Para { first: false }) {
            layout.set_text_indent(st.indent_em * fs, IndentOptions { each_line: false, hanging: false });
        }
        layout.break_all_lines(Some(width));
        let align = if heading { Alignment::Center } else { Alignment::Justify };
        layout.align(align, AlignmentOptions::default());
        layout
    }
}

fn new_page(st: &PageStyle) -> Page {
    Page {
        width: st.width,
        height: st.height,
        runs: Vec::new(),
        text: String::new(),
        rects: Vec::new(),
        soft_breaks: Vec::new(),
        segs: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn place_line(
    page: &mut Page,
    line: &parley::Line<'_, ()>,
    block: usize,
    src: &str,
    dx: f32,
    dy: f32,
    top: f32,
    lh: f32,
) {
    // Char boxes keyed by source byte, filled from clusters (justification is in their advance).
    let range = line.text_range();
    let mut boxes: Vec<Option<[f32; 4]>> = vec![None; range.len()];
    let mut consumed: std::collections::HashMap<usize, usize> = Default::default();

    for item in line.items() {
        let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
        let run = gr.run();
        page.runs.push(PageRun {
            font: run.font().clone(),
            size: run.font_size(),
            coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
            glyphs: gr.positioned_glyphs().map(|g| (g.id, g.x + dx, g.y + dy)).collect(),
        });
        let skip = consumed.entry(run.index()).or_default();
        let mut x = gr.offset();
        let end = gr.offset() + gr.advance() - 0.01;
        let mut n = 0;
        for c in run.visual_clusters().skip(*skip) {
            if x >= end {
                break;
            }
            let adv = c.advance();
            let r = c.text_range();
            for (i, slot) in boxes.iter_mut().enumerate() {
                let at = range.start + i;
                if r.contains(&at) {
                    *slot = Some([x + dx, top, adv, lh]);
                }
            }
            x += adv;
            n += 1;
        }
        *skip += n;
    }

    // Emit this line's chars (without a hard '\n' of its own), then our line break.
    let line_src = &src[range.clone()];
    let hard = line_src.ends_with('\n');
    let body = line_src.strip_suffix('\n').unwrap_or(line_src);
    let start = page.text.len();
    let end_x = boxes.iter().flatten().map(|b| b[0] + b[2]).fold(dx, f32::max);
    for (i, c) in body.char_indices() {
        page.text.push(c);
        page.rects.push(boxes[i].unwrap_or([end_x, top, 0.0, lh]));
    }
    page.segs.push(Seg { page: start..page.text.len(), block, src: range.start..range.start + body.len() });
    let last_line = range.end >= src.len();
    if !(hard || last_line) {
        page.soft_breaks.push(page.text.len());
    }
    page.text.push('\n');
    page.rects.push([0.0; 4]);
}

// ── Raster ──────────────────────────────────────────────────────────────────────────────────

/// Straight-alpha RGBA of `page` at `scale` device px per point, glyphs in `color` on clear.
pub fn raster(page: &Page, scale: f32, color: [u8; 3], scx: &mut ScaleContext) -> (u32, u32, Vec<u8>) {
    let w = (page.width * scale).round() as i32;
    let h = (page.height * scale).round() as i32;
    let mut cov = vec![0u8; (w * h) as usize];
    for run in &page.runs {
        let Some(font) = FontRef::from_index(run.font.data.data(), run.font.index as usize) else {
            continue;
        };
        let mut scaler = scx
            .builder(font)
            .size(run.size * scale)
            .hint(false)
            .normalized_coords(run.coords.iter())
            .build();
        for &(id, x, y) in &run.glyphs {
            let (px, py) = (x * scale, y * scale);
            let (ix, iy) = (px.floor(), py.floor());
            let Some(img) = Render::new(&[Source::Outline])
                .format(Format::Alpha)
                .offset(Vector::new(px - ix, py - iy))
                .render(&mut scaler, id as u16)
            else {
                continue;
            };
            let p = img.placement;
            let ox = ix as i32 + p.left;
            let oy = iy as i32 - p.top;
            for row in 0..p.height as i32 {
                let ty = oy + row;
                if ty < 0 || ty >= h {
                    continue;
                }
                for col in 0..p.width as i32 {
                    let tx = ox + col;
                    if tx < 0 || tx >= w {
                        continue;
                    }
                    let a = img.data[(row * p.width as i32 + col) as usize];
                    let d = &mut cov[(ty * w + tx) as usize];
                    *d = d.saturating_add(a);
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(cov.len() * 4);
    for a in cov {
        rgba.extend_from_slice(&[color[0], color[1], color[2], a]);
    }
    (w as u32, h as u32, rgba)
}

pub use swash::scale::ScaleContext as RasterContext;
