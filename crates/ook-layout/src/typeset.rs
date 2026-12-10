//! Typesetting and pagination (#13): each text block becomes one parley layout, and its lines
//! fill pages greedily. Only text blocks split, between lines. A vertical margin that would sit
//! at the top of a page is dropped. Orphans, widows and break properties wait for slice 6.

use std::borrow::Cow;
use std::collections::HashMap;

use ook_core::ReadingSettings;
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontFamilyName, FontStyle, FontWeight, IndentOptions, Layout,
    LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
};

use crate::blocks::{Block, BlockTree, TextBlock};
use crate::fonts::FontLibrary;
use crate::page::{Glyph, GlyphRun, Page, Segment};
use crate::style::{BASE_FONT_SIZE, TextAlign};

/// The size of the area a chapter is laid out for, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

/// The page gutter: the space above and below the text, and the horizontal gutter at a margin
/// setting of 100% (ook-reader's `--RS__pageGutter`).
pub const PAGE_GUTTER: f32 = 24.0;

/// Where text goes on a page.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    viewport: Viewport,
    /// The text column's left edge and width.
    x: f32,
    column: f32,
    top: f32,
    height: f32,
}

impl Geometry {
    /// ook-reader's column: as wide as the page less two gutters scaled by the margin setting,
    /// but no wider than the line-length setting, centred.
    fn new(viewport: Viewport, settings: &ReadingSettings, fonts: &FontLibrary) -> Geometry {
        let gutter = PAGE_GUTTER * settings.page_margins as f32 / 100.0;
        let body = BASE_FONT_SIZE * settings.font_size as f32 / 100.0;
        let max = settings.max_line_length as f32 * fonts.ch(body);
        let column = (viewport.width - 2.0 * gutter).min(max).max(1.0);
        Geometry {
            viewport,
            x: ((viewport.width - column) / 2.0).max(0.0),
            column,
            top: PAGE_GUTTER,
            height: (viewport.height - 2.0 * PAGE_GUTTER).max(1.0),
        }
    }
}

pub(crate) fn paginate(
    tree: &BlockTree,
    fonts: &mut FontLibrary,
    lcx: &mut LayoutContext<()>,
    settings: &ReadingSettings,
    viewport: Viewport,
) -> Vec<Page> {
    let geometry = Geometry::new(viewport, settings, fonts);
    let mut p = Paginator {
        fonts,
        lcx,
        geometry,
        pages: Vec::new(),
        page: new_page(viewport),
        y: 0.0,
        margin: 0.0,
        block: 0,
    };
    for child in &tree.body.children {
        p.block(child, geometry.x, geometry.column);
    }
    p.finish()
}

fn new_page(viewport: Viewport) -> Page {
    Page {
        width: viewport.width,
        height: viewport.height,
        runs: Vec::new(),
        fills: Vec::new(),
        text: String::new(),
        rects: Vec::new(),
        soft_breaks: Vec::new(),
        segments: Vec::new(),
    }
}

struct Paginator<'a> {
    fonts: &'a mut FontLibrary,
    lcx: &'a mut LayoutContext<()>,
    geometry: Geometry,
    pages: Vec<Page>,
    page: Page,
    /// How far down the content area the next line goes.
    y: f32,
    /// The collapsed vertical margin waiting above the next line.
    margin: f32,
    /// The next text block's index.
    block: usize,
}

impl Paginator<'_> {
    fn clamp_margin(&self, m: f32) -> f32 {
        m.clamp(0.0, self.geometry.height)
    }

    fn block(&mut self, block: &Block, x: f32, width: f32) {
        let style = match block {
            Block::Container(c) => &c.style,
            Block::Text(t) => &t.style,
        };
        let [top, right, bottom, left] = style.margin;
        // Horizontal margins are clamped to a third of the column (ADR-0002).
        let third = self.geometry.column / 3.0;
        let (left, right) = (left.clamp(0.0, third), right.clamp(0.0, third));
        let (x, width) = (x + left, (width - left - right).max(1.0));
        self.margin = self.margin.max(self.clamp_margin(top));
        match block {
            Block::Container(c) => {
                for child in &c.children {
                    self.block(child, x, width);
                }
            }
            Block::Text(t) => {
                self.text(t, x, width);
                self.block += 1;
            }
        }
        self.margin = self.margin.max(self.clamp_margin(bottom));
    }

    fn text(&mut self, block: &TextBlock, x: f32, width: f32) {
        let layout = self.layout(block, width);
        let chars = CharIndex::new(&block.text);
        for line in layout.lines() {
            let height = line_height(&line);
            let empty = self.page.text.is_empty();
            let margin = if empty { 0.0 } else { self.margin };
            if !empty && self.y + margin + height > self.geometry.height + 0.01 {
                let full = std::mem::replace(&mut self.page, new_page(self.geometry.viewport));
                self.pages.push(full);
                self.y = 0.0;
            }
            // A margin at the top of a page is dropped.
            let margin = if self.page.text.is_empty() { 0.0 } else { self.margin };
            self.y += margin;
            self.margin = 0.0;
            let top = self.geometry.top + self.y;
            self.place_line(&line, block, &chars, x, top);
            self.y += height;
        }
    }

    fn layout(&mut self, block: &TextBlock, width: f32) -> Layout<()> {
        let family = self.fonts.family().to_owned();
        let style = &block.style;
        let mut b = self.lcx.ranged_builder(&mut self.fonts.cx, &block.text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::Single(FontFamilyName::Named(
            Cow::Owned(family),
        ))));
        b.push_default(StyleProperty::FontSize(style.font_size));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height,
        )));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(style.font_weight as f32)));
        for span in &block.spans {
            let s = span.style;
            b.push(StyleProperty::FontSize(s.font_size), span.range.clone());
            b.push(
                StyleProperty::FontWeight(FontWeight::new(s.font_weight as f32)),
                span.range.clone(),
            );
            if s.italic {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), span.range.clone());
            }
        }
        let mut layout = b.build(&block.text);
        if style.text_indent != 0.0 {
            layout.set_text_indent(
                style.text_indent,
                IndentOptions {
                    each_line: false,
                    hanging: false,
                },
            );
        }
        layout.break_all_lines(Some(width));
        let align = match style.text_align {
            TextAlign::Start => Alignment::Start,
            TextAlign::End => Alignment::End,
            TextAlign::Center => Alignment::Center,
            TextAlign::Justify => Alignment::Justify,
        };
        layout.align(align, AlignmentOptions::default());
        layout
    }

    /// Adds one line to the page with its left edge at `dx` and its top at `top`: its glyph
    /// runs, its chars with a box each, then a `'\n'`.
    fn place_line(&mut self, line: &parley::Line<'_, ()>, block: &TextBlock, chars: &CharIndex, dx: f32, top: f32) {
        let height = line_height(line);
        let dy = top - line.metrics().block_min_coord;
        let range = line.text_range();
        // A box per byte of the line, filled from the clusters (justification is in their advance).
        let mut boxes: Vec<Option<[f32; 4]>> = vec![None; range.len()];
        let mut consumed: HashMap<usize, usize> = HashMap::new();

        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(gr) = item else {
                continue;
            };
            let run = gr.run();
            let text = run.text_range();
            let (start, end) = (text.start.max(range.start), text.end.min(range.end));
            self.page.runs.push(GlyphRun {
                font: run.font().clone(),
                size: run.font_size(),
                coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
                glyphs: gr
                    .positioned_glyphs()
                    .map(|g| Glyph {
                        id: g.id,
                        x: g.x + dx,
                        y: g.y + dy,
                    })
                    .collect(),
                path: block.path.clone(),
                source: block.source[chars.at(start)]..block.source[chars.at(end)],
            });
            // A run can span several glyph runs; carry on where the last one stopped.
            let skip = consumed.entry(run.index()).or_default();
            let mut x = gr.offset();
            let stop = gr.offset() + gr.advance() - 0.01;
            let mut n = 0;
            for cluster in run.visual_clusters().skip(*skip) {
                if x >= stop {
                    break;
                }
                let advance = cluster.advance();
                for at in cluster.text_range() {
                    if let Some(slot) = at.checked_sub(range.start).and_then(|i| boxes.get_mut(i)) {
                        *slot = Some([x + dx, top, advance, height]);
                    }
                }
                x += advance;
                n += 1;
            }
            *skip += n;
        }

        let line_text = &block.text[range.clone()];
        let hard = line_text.ends_with('\n');
        let body = line_text.strip_suffix('\n').unwrap_or(line_text);
        let start = self.page.text.len();
        let end_x = boxes.iter().flatten().map(|b| b[0] + b[2]).fold(dx, f32::max);
        for (i, c) in body.char_indices() {
            self.page.text.push(c);
            self.page.rects.push(boxes[i].unwrap_or([end_x, top, 0.0, height]));
        }
        self.page.segments.push(Segment {
            text: start..self.page.text.len(),
            block: self.block,
            path: block.path.clone(),
            source: block.source[chars.at(range.start)]..block.source[chars.at(range.end)],
        });
        let last = range.end >= block.text.len();
        if !(hard || last) {
            self.page.soft_breaks.push(self.page.text.len());
        }
        self.page.text.push('\n');
        self.page.rects.push([0.0; 4]);
    }

    fn finish(mut self) -> Vec<Page> {
        if !self.page.text.is_empty() || self.pages.is_empty() {
            self.pages.push(self.page);
        }
        self.pages
    }
}

fn line_height(line: &parley::Line<'_, ()>) -> f32 {
    let m = line.metrics();
    m.block_max_coord - m.block_min_coord
}

/// Char index of each byte offset of a text (and of its end).
struct CharIndex(Vec<usize>);

impl CharIndex {
    fn new(text: &str) -> CharIndex {
        let mut index = vec![0; text.len() + 1];
        let mut n = 0;
        for (i, c) in text.char_indices() {
            for slot in &mut index[i..i + c.len_utf8()] {
                *slot = n;
            }
            n += 1;
        }
        index[text.len()] = n;
        CharIndex(index)
    }

    fn at(&self, byte: usize) -> usize {
        self.0[byte]
    }
}
