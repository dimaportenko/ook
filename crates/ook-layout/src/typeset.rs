//! Typesetting and pagination (#13): each text block becomes one parley layout, and its lines
//! fill pages greedily. Only text blocks split, between lines. A vertical margin that would sit
//! at the top of a page is dropped. A box with borders or vertical padding closes at the foot of
//! a page and reopens at the top of the next, with room for its closing edges kept on the page
//! (#157); list markers hang beside their item's first line. Orphans, widows and break
//! properties are #158.

use std::borrow::Cow;
use std::collections::HashMap;

use ook_core::ReadingSettings;
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontFamilyName, FontStyle, FontWeight, IndentOptions, Layout,
    LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
};

use crate::blocks::{Block, BlockTree, InlineStyle, Marker, TextBlock};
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
        at_top: true,
        boxes: Vec::new(),
        open: Vec::new(),
        pending: Vec::new(),
        markers: Vec::new(),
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

/// A block with vertical edges or borders (#157): its border box's left edge and width, and its
/// border and padding widths (top, right, bottom, left).
struct EdgeBox {
    x: f32,
    width: f32,
    border: [f32; 4],
    padding: [f32; 4],
    /// Where its border box starts on the current page: `None` until its top edge is placed.
    top: Option<f32>,
}

impl EdgeBox {
    fn top_edge(&self) -> f32 {
        self.border[0] + self.padding[0]
    }

    fn bottom_edge(&self) -> f32 {
        self.border[2] + self.padding[2]
    }
}

/// What goes above the next line, placed with it (or dropped where a page breaks), in order.
#[derive(Clone, Copy, Debug)]
enum Pending {
    /// A vertical margin; adjacent ones collapse.
    Margin(f32),
    /// An edge box's top edge.
    Open(usize),
    /// An edge box's bottom edge.
    Close(usize),
}

/// A list item's marker waiting for the item's first line (#157).
struct PendingMarker {
    marker: Marker,
    /// Where the marker's right edge goes: the item's content edge, less the gap.
    right: f32,
}

/// The gap between a list marker and its item's text, in the item's ems (fog).
const MARKER_GAP: f32 = 0.5;

struct Paginator<'a> {
    fonts: &'a mut FontLibrary,
    lcx: &'a mut LayoutContext<()>,
    geometry: Geometry,
    pages: Vec<Page>,
    page: Page,
    /// How far down the content area the next line goes.
    y: f32,
    /// Nothing but reopened edges is on the page yet: a margin here is dropped (#13).
    at_top: bool,
    /// Every edge box so far, by index.
    boxes: Vec<EdgeBox>,
    /// The edge boxes open around what's being laid out, outermost first.
    open: Vec<usize>,
    pending: Vec<Pending>,
    markers: Vec<PendingMarker>,
    /// The next text block's index.
    block: usize,
}

impl Paginator<'_> {
    fn clamp_margin(&self, m: f32) -> f32 {
        m.clamp(0.0, self.geometry.height)
    }

    fn block(&mut self, block: &Block, x: f32, width: f32) {
        let (style, marker) = match block {
            Block::Container(c) => (&c.style, &c.marker),
            Block::Text(t) => (&t.style, &t.marker),
        };
        let [top, right, bottom, left] = style.margin;
        // Each side's margin, border and padding, with every enclosing block's on that side,
        // come to at most a third of the column (ADR-0002), so text always keeps a third of it
        // between them and stays on the page; the margin is cut first, then the border.
        let g = self.geometry;
        let third = g.column / 3.0;
        let used_left = (x - g.x).max(0.0);
        let used_right = (g.x + g.column - (x + width)).max(0.0);
        let [left, bl, pl] = fit(third - used_left, [left, style.border[3], style.padding[3]]);
        let [right, br, pr] = fit(third - used_right, [right, style.border[1], style.padding[1]]);
        // Vertically, the top edges (border and padding) of every open box, this one's
        // included, come to at most a third of the page, and so do their bottom edges: unlike a
        // margin, an edge isn't dropped at a page top, and every open box reopens there, so a
        // line always has a third of the page.
        let page = g.height / 3.0;
        let used_top: f32 = self.open.iter().map(|&i| self.boxes[i].top_edge()).sum();
        let used_bottom: f32 = self.open.iter().map(|&i| self.boxes[i].bottom_edge()).sum();
        let [bt, pt] = fit(page - used_top, [style.border[0], style.padding[0]]);
        let [bb, pb] = fit(page - used_bottom, [style.border[2], style.padding[2]]);
        let (border, padding) = ([bt, br, bb, bl], [pt, pr, pb, pl]);
        let (x, width) = (x + left, (width - left - right).max(1.0));
        self.margin(self.clamp_margin(top));
        let edges = border.iter().any(|b| *b > 0.0) || padding[0] > 0.0 || padding[2] > 0.0;
        let edge_box = edges.then(|| {
            self.boxes.push(EdgeBox {
                x,
                width,
                border,
                padding,
                top: None,
            });
            let i = self.boxes.len() - 1;
            self.open.push(i);
            self.pending.push(Pending::Open(i));
            i
        });
        let inset = border[3] + padding[3];
        let (x, width) = (x + inset, (width - inset - border[1] - padding[1]).max(1.0));
        let owner = self.markers.len();
        if let Some(marker) = marker {
            self.markers.push(PendingMarker {
                marker: marker.clone(),
                right: x - MARKER_GAP * style.font_size,
            });
        }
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
        // A marker no line took (an item with no text) isn't drawn.
        self.markers.truncate(owner);
        if let Some(i) = edge_box {
            self.close(i);
        }
        self.margin(self.clamp_margin(bottom));
    }

    fn margin(&mut self, m: f32) {
        match self.pending.last_mut() {
            Some(Pending::Margin(pending)) => *pending = pending.max(m),
            _ => self.pending.push(Pending::Margin(m)),
        }
    }

    /// Ends edge box `i`. One with lines on this page gets its bottom edge now, with whatever
    /// is pending inside it. One with none (an `hr`) is placed now if it fits, and else waits,
    /// whole, for the next line, so it's never on a page of its own.
    fn close(&mut self, i: usize) {
        self.open.pop();
        self.pending.push(Pending::Close(i));
        if self.boxes[i].top.is_none() {
            // Not inside a box that's still waiting for its top edge: that one places it.
            let waiting = self.open.iter().any(|&j| self.boxes[j].top.is_none());
            if !waiting && self.pending_end(false) <= self.geometry.height + 0.01 {
                self.flush(false);
            }
            return;
        }
        // Its bottom edge was reserved with its lines, so it fits; what's pending before it
        // (margins, empty boxes) may not, and then it's dropped, as a margin at a break is.
        if self.pending_end(false) > self.geometry.height + 0.01 {
            log::debug!("dropped what didn't fit before a box's bottom edge at a page's end");
            self.pending
                .retain(|p| matches!(p, Pending::Close(j) if self.boxes[*j].top.is_some()));
        }
        self.flush(false);
    }

    /// Where `y` ends after placing what's pending (and the margin before a line, `line`), plus
    /// the bottom edges of the boxes open then: what has to fit on the page before a line.
    fn pending_end(&self, line: bool) -> f32 {
        let mut y = self.y;
        let mut margin = 0.0;
        let mut leading = self.at_top;
        for p in &self.pending {
            match *p {
                Pending::Margin(m) => margin = f32::max(margin, m),
                Pending::Open(i) | Pending::Close(i) => {
                    let b = &self.boxes[i];
                    let edge = if matches!(p, Pending::Open(_)) {
                        b.top_edge()
                    } else {
                        b.bottom_edge()
                    };
                    if edge > 0.0 {
                        if !leading {
                            y += margin;
                        }
                        (margin, leading) = (0.0, false);
                        y += edge;
                    }
                }
            }
        }
        if line && !leading {
            y += margin;
        }
        y + self.reserved()
    }

    /// The bottom edges of every open box: room a line has to leave for them (#13).
    fn reserved(&self) -> f32 {
        self.open.iter().map(|&i| self.boxes[i].bottom_edge()).sum()
    }

    /// Places what's pending: before a line (`line`), every margin; else the margins after the
    /// last edge stay pending for the next line. A margin at the top of a page is dropped (#13),
    /// and margins collapse through an edge of no height, as CSS's do through a box with no
    /// border or padding there.
    fn flush(&mut self, line: bool) {
        let pending = std::mem::take(&mut self.pending);
        let mut margin = 0.0;
        let mut leading = self.at_top;
        // Boxes whose top is where the next content starts, after the margins.
        let mut waiting: Vec<usize> = Vec::new();
        for p in pending {
            match p {
                Pending::Margin(m) => margin = f32::max(margin, m),
                Pending::Open(i) => {
                    if self.boxes[i].top_edge() > 0.0 {
                        self.settle(&mut margin, &mut leading, &mut waiting);
                        self.boxes[i].top = Some(self.y);
                        self.y += self.boxes[i].top_edge();
                    } else {
                        waiting.push(i);
                    }
                }
                Pending::Close(i) => {
                    if self.boxes[i].bottom_edge() > 0.0 {
                        self.settle(&mut margin, &mut leading, &mut waiting);
                        self.y += self.boxes[i].bottom_edge();
                    } else {
                        // Margins collapse through its bottom; the boxes waiting start where it
                        // ends, at its (empty) content.
                        let y = self.y;
                        for w in waiting.drain(..) {
                            self.boxes[w].top = Some(y);
                        }
                    }
                    self.draw_box(i);
                }
            }
        }
        if line {
            self.settle(&mut margin, &mut leading, &mut waiting);
        }
        self.at_top = leading;
        if !line {
            if margin > 0.0 {
                self.pending.push(Pending::Margin(margin));
            }
            // A box with no top edge, nothing placed in it yet: still waiting.
            self.pending.extend(waiting.into_iter().map(Pending::Open));
        }
    }

    /// Adds the collapsed margin (unless it's at the top of a page) and starts the boxes waiting
    /// on it.
    fn settle(&mut self, margin: &mut f32, leading: &mut bool, waiting: &mut Vec<usize>) {
        if !*leading {
            self.y += *margin;
        }
        (*margin, *leading) = (0.0, false);
        for i in waiting.drain(..) {
            self.boxes[i].top = Some(self.y);
        }
    }

    /// Draws edge box `i`'s borders on this page, from its top to `y`, the end of its bottom
    /// edge, as fills in ink.
    fn draw_box(&mut self, i: usize) {
        let b = &self.boxes[i];
        let top = self.geometry.top + b.top.unwrap_or(self.y);
        let height = self.geometry.top + self.y - top;
        let [bt, br, bb, bl] = b.border;
        let fills = [
            [b.x, top, b.width, bt],
            [b.x, top + height - bb, b.width, bb],
            [b.x, top, bl, height],
            [b.x + b.width - br, top, br, height],
        ];
        self.page
            .fills
            .extend(fills.into_iter().filter(|f| f[2] > 0.0 && f[3] > 0.0));
    }

    /// Makes room for a line `height` tall: a new page when it and the open boxes' bottom edges
    /// don't fit (a page always takes its first line), then whatever is pending above it.
    fn make_room(&mut self, height: f32) {
        let fits = |p: &Self| p.pending_end(true) + height <= p.geometry.height + 0.01;
        if !fits(self) && !self.page.text.is_empty() {
            self.break_page();
        }
        // A page's first line that still doesn't fit sheds the margins and empty boxes pending
        // above it: what's left, the open boxes' edges, comes to at most two thirds of the page.
        if !fits(self) {
            let open = self.open.clone();
            self.pending
                .retain(|p| matches!(p, Pending::Open(i) if open.contains(i)));
        }
        self.flush(true);
    }

    /// Ends the page under its last line. Each open box placed on it closes there with its
    /// bottom edge, innermost first, and reopens at the top of the next page with its top edge
    /// (CSS's `box-decoration-break: clone`, #13).
    fn break_page(&mut self) {
        let placed: Vec<usize> = self
            .open
            .iter()
            .copied()
            .filter(|&i| self.boxes[i].top.is_some())
            .collect();
        for &i in placed.iter().rev() {
            self.y += self.boxes[i].bottom_edge();
            self.draw_box(i);
        }
        let full = std::mem::replace(&mut self.page, new_page(self.geometry.viewport));
        self.pages.push(full);
        self.y = 0.0;
        self.at_top = true;
        for &i in &placed {
            self.boxes[i].top = Some(self.y);
            self.y += self.boxes[i].top_edge();
        }
    }

    fn text(&mut self, block: &TextBlock, x: f32, width: f32) {
        let layout = self.layout(block, width);
        let chars = CharIndex::new(&block.text);
        for line in layout.lines() {
            let height = line_height(&line);
            self.make_room(height);
            let top = self.geometry.top + self.y;
            self.place_line(&line, block, &chars, x, top);
            for m in std::mem::take(&mut self.markers) {
                self.draw_marker(&m, &line, block, top);
            }
            self.y += height;
        }
    }

    /// Draws a list item's marker beside its first line, `line` at `top` (#157), hanging left of
    /// the item's text, its right edge at `m.right`, in the font of the item's first run.
    ///
    /// #155's decision 3: a marker is drawn only, as glyph runs or fills, with no page text, no
    /// char rect and no segment, so it's never copied, never in an anchor and never read by
    /// VoiceOver. This is the one place that decides it.
    fn draw_marker(&mut self, m: &PendingMarker, line: &parley::Line<'_, ()>, block: &TextBlock, top: f32) {
        let metrics = line.metrics();
        let baseline = top - metrics.block_min_coord + metrics.baseline;
        let style = block.spans.first().map_or(InlineStyle::of(&block.style), |s| s.style);
        let size = style.font_size;
        // A bullet sits on the x-height's middle.
        let (cx, cy) = (m.right - BULLET * size / 2.0, baseline - 0.25 * size);
        let r = BULLET * size / 2.0;
        match &m.marker {
            Marker::Disc => self.page.fills.extend(disc(cx, cy, r, 0.0)),
            Marker::Circle => self.page.fills.extend(disc(cx, cy, r, r - 0.08 * size)),
            Marker::Square => {
                let side = 0.85 * BULLET * size;
                self.page.fills.push([m.right - side, cy - side / 2.0, side, side]);
            }
            Marker::Text(text) => {
                let family = self.fonts.family().to_owned();
                let mut b = self.lcx.ranged_builder(&mut self.fonts.cx, text, 1.0, false);
                b.push_default(StyleProperty::FontFamily(FontFamily::Single(FontFamilyName::Named(
                    Cow::Owned(family),
                ))));
                b.push_default(StyleProperty::FontSize(size));
                b.push_default(StyleProperty::FontWeight(FontWeight::new(style.font_weight as f32)));
                if style.italic {
                    b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
                }
                let mut layout = b.build(text);
                layout.break_all_lines(None);
                let Some(marker) = layout.lines().next() else {
                    return;
                };
                let (dx, dy) = (m.right - marker.metrics().advance, baseline - marker.metrics().baseline);
                let at = block.source[0];
                for item in marker.items() {
                    let PositionedLayoutItem::GlyphRun(gr) = item else {
                        continue;
                    };
                    let run = gr.run();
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
                        // No source text: the marker isn't the book's.
                        source: at..at,
                    });
                }
            }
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
        // Empty boxes after the last line (a closing `hr`): placed if they fit, never on a page
        // of their own.
        if self.pending_end(false) > self.geometry.height + 0.01 && !self.page.text.is_empty() {
            self.pending.clear();
        }
        self.flush(false);
        if !self.page.text.is_empty() || self.pages.is_empty() {
            self.pages.push(self.page);
        }
        self.pages
    }
}

/// A disc or circle bullet's diameter, in the item's ems (fog).
const BULLET: f32 = 0.36;

/// A disc of radius `r` centred on `cx, cy` as thin horizontal fills; with a hole of radius
/// `hole` it's a ring (a circle bullet). Fills are rects, and a fifth of a point is finer than a
/// device pixel at 3×.
fn disc(cx: f32, cy: f32, r: f32, hole: f32) -> Vec<[f32; 4]> {
    let rows = (2.0 * r / 0.2).ceil().max(1.0) as usize;
    let h = 2.0 * r / rows as f32;
    let mut fills = Vec::new();
    for row in 0..rows {
        let y = cy - r + row as f32 * h;
        let dy = (y + h / 2.0 - cy).abs();
        let outer = (r * r - dy * dy).max(0.0).sqrt();
        if dy < hole {
            let inner = (hole * hole - dy * dy).sqrt();
            fills.push([cx - outer, y, outer - inner, h]);
            fills.push([cx + inner, y, outer - inner, h]);
        } else {
            fills.push([cx - outer, y, 2.0 * outer, h]);
        }
    }
    fills
}

/// `parts` cut, in order, to fit `budget` together: each takes what's left after the ones
/// before it.
fn fit<const N: usize>(budget: f32, parts: [f32; N]) -> [f32; N] {
    let mut left = budget.max(0.0);
    parts.map(|part| {
        let part = part.clamp(0.0, left);
        left -= part;
        part
    })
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
