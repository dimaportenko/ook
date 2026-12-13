//! Typesetting and pagination (#13): each text block becomes one parley layout, and its lines
//! fill pages. Only text blocks split, between lines. A vertical margin that would sit at the
//! top of a page is dropped. A box with borders or vertical padding closes at the foot of a page
//! and reopens at the top of the next, with room for its closing edges kept on the page (#157);
//! list markers hang beside their item's first line.
//!
//! Where a page breaks (#158): the block tree is first planned into a flat list of [`Event`]s
//! (margins, box edges, block starts and ends, lines), then the [`Paginator`] walks it, filling
//! the page. Before each line but a page's first it notes a [`Checkpoint`]: the paginator's state
//! there and which break rules a break there would go against (`orphans`, `widows`,
//! `break-*: avoid`). When a line doesn't fit, the page breaks at the least costly checkpoint,
//! the latest of equals, and the walk goes on from there. Costs compare in order (CSS
//! Fragmentation 3 §4.4): first whether a break crosses an `avoid`, then whether it leaves a block
//! fewer than its `orphans` or `widows` lines; so a break that keeps every rule wins, and when
//! none does, `orphans` and `widows` yield before an `avoid`. Every page keeps at least its first line, so a rule never blocks progress. A forced
//! break (`break-before`/`-after: page`) ends the page where it stands, unless the page has no
//! text yet: then there's nothing to end, so no page is left empty.
//!
//! Images (#182): a **replaced block** is placed like a line that can't split: one that doesn't
//! fit in what's left of the page moves whole to the next (the break before it is a checkpoint
//! like a line's), and its size is clamped first, aspect kept, to the column and the page's
//! content height, so it always fits a page of its own. An image inline in a line is a parley
//! inline box, which grows its line as needed.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;
use std::time::Instant;

use ook_core::{FontFamily as FontChoice, Typography};
use parley::{
    Alignment, AlignmentOptions, BaseDirection, FontFamily, FontFamilyName, FontFeature, FontFeatures, FontStyle,
    FontWeight, IndentOptions, InlineBox, InlineBoxKind, Layout, LayoutContext, LineHeight, PositionedLayoutItem,
    StyleProperty,
};

use crate::Spans;
use crate::blocks::{Block, BlockTree, CELL_GAP, Image, InlineStyle, Marker, ReplacedBlock, Span, TextBlock};
use crate::fonts::{Family, FontLibrary, is_default_ignorable};
use crate::hyphenate::SOFT_HYPHEN;
use crate::page::{Glyph, GlyphRun, LinkFragment, NOT_SOURCE, Page, PageImage, PageMark, Segment};
use crate::style::{Break, Caps, TextAlign, VerticalAlign, body_size};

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
    /// but no wider than the line-length setting, in `ch` of the body's face (#205), centred.
    fn new(
        viewport: Viewport,
        settings: &Typography,
        fonts: &FontLibrary,
        tree: &BlockTree,
        document: &str,
    ) -> Geometry {
        let body = body_size(settings);
        let (families, choice) = (&tree.body.style.font_family, settings.font_family);
        // The room each side of the column keeps, at least, for a hyphen hanging into the
        // margin (#155's decision 2, with [`Paginator::draw_hyphen`]): a body-size hyphen of the
        // body's face (#205) and a point, so it never runs off the page at the largest font size
        // and the smallest margins. (A hyphen in larger text, a heading's, can hang further.)
        let room = fonts.hyphen(body, families, document, choice) + 1.0;
        let gutter = (PAGE_GUTTER * settings.page_margins as f32 / 100.0).max(room);
        let ch = fonts.ch(body, families, document, choice);
        let max = settings.max_line_length as f32 * ch;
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
    settings: &Typography,
    viewport: Viewport,
    document: &str,
    spans: &mut Spans,
) -> Vec<Page> {
    let start = Instant::now();
    let geometry = Geometry::new(viewport, settings, fonts, tree, document);
    let choice = settings.font_family;
    let plan = Planner::plan(tree, fonts, lcx, geometry, document, choice);
    let planned = Instant::now();
    spans.typeset = planned - start;
    let mut p = Paginator {
        fonts,
        lcx,
        document,
        choice,
        geometry,
        plan: &plan,
        pages: Vec::new(),
        page: new_page(viewport),
        y: 0.0,
        at_top: true,
        tops: vec![None; plan.boxes.len()],
        open: Vec::new(),
        pending: Vec::new(),
        markers: Vec::new(),
        blocks: Vec::new(),
        avoid: false,
        first: None,
        first_at: None,
        last: None,
        checkpoints: Vec::new(),
    };
    let mut at = 0;
    while at < plan.events.len() {
        at = p.event(at);
    }
    let pages = p.finish();
    spans.paginate = planned.elapsed();
    pages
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
        links: Vec::new(),
        images: Vec::new(),
        missing: Vec::new(),
    }
}

/// A block with vertical edges or borders (#157): its border box's left edge and width, and its
/// border and padding widths (top, right, bottom, left).
struct EdgeBox {
    x: f32,
    width: f32,
    border: [f32; 4],
    padding: [f32; 4],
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
#[derive(Clone)]
struct PendingMarker {
    marker: Marker,
    /// Where the marker's right edge goes: the item's content edge, less the gap.
    right: f32,
}

/// The gap between a list marker and its item's text, in the item's ems (fog).
const MARKER_GAP: f32 = 0.5;

/// One step of a planned chapter, in reading order.
enum Event {
    /// A block starts: its `break-before`, and whether it's kept on one page.
    Enter {
        before: Break,
        keep: bool,
    },
    /// A block ends: its `break-after`.
    Leave(Break),
    /// A vertical margin.
    Margin(f32),
    /// Edge box `i` opens or closes.
    Open(usize),
    Close(usize),
    /// A list item's marker, for the next line.
    Marker(PendingMarker),
    /// A block's markers no line took (an item with no text): dropped, down to this many.
    DropMarkers(usize),
    /// Line `line` of text block `text`.
    Line {
        text: usize,
        line: usize,
    },
    /// Replaced block `i` (#182).
    Replaced(usize),
}

/// A replaced block, sized and placed in its column (#182).
struct Placed {
    /// Its left edge, width and height.
    x: f32,
    width: f32,
    height: f32,
    path: crate::ElementPath,
    image: Image,
}

/// A text block, laid out.
struct Text<'t> {
    block: &'t TextBlock,
    layout: Layout<()>,
    chars: CharIndex,
    /// Its left edge.
    x: f32,
    /// Its column's width: its lines break at it.
    width: f32,
}

/// A chapter as the paginator walks it: its events, its edge boxes and its text blocks (by
/// index in reading order, the index a [`Segment`] names).
struct Plan<'t> {
    events: Vec<Event>,
    boxes: Vec<EdgeBox>,
    texts: Vec<Text<'t>>,
    replaced: Vec<Placed>,
}

impl Plan<'_> {
    fn line_height(&self, text: usize, line: usize) -> f32 {
        line_height(&self.texts[text].layout.get(line).expect("a planned line"))
    }

    /// How tall `events` stand on a page of their own: their lines and edges, with the margins
    /// between them collapsed and the leading ones dropped, as the paginator places them.
    fn height(&self, events: &[Event]) -> f32 {
        let mut stack = Stack::new(0.0, true);
        for event in events {
            match *event {
                Event::Margin(m) => stack.margin(m),
                Event::Open(i) => stack.edge(self.boxes[i].top_edge()),
                Event::Close(i) => stack.edge(self.boxes[i].bottom_edge()),
                Event::Line { text, line } => stack.edge(self.line_height(text, line).max(f32::MIN_POSITIVE)),
                Event::Replaced(i) => stack.edge(self.replaced[i].height.max(f32::MIN_POSITIVE)),
                _ => {}
            }
        }
        stack.y
    }
}

/// Things placed one under another, as the paginator places them: margins between them
/// collapse, a margin collapses through an edge of no height, and leading margins (at the top of
/// a page) are dropped.
struct Stack {
    y: f32,
    margin: f32,
    leading: bool,
}

impl Stack {
    fn new(y: f32, leading: bool) -> Stack {
        Stack {
            y,
            margin: 0.0,
            leading,
        }
    }

    fn margin(&mut self, m: f32) {
        self.margin = self.margin.max(m);
    }

    /// Something `height` tall (an edge, a line) under what's there, after the margin.
    fn edge(&mut self, height: f32) {
        if height > 0.0 {
            if !self.leading {
                self.y += self.margin;
            }
            (self.margin, self.leading) = (0.0, false);
            self.y += height;
        }
    }
}

/// Turns the block tree into a [`Plan`]: the edges' clamps (#157) and each text block's lines.
struct Planner<'t, 'f> {
    fonts: &'f mut FontLibrary,
    lcx: &'f mut LayoutContext<()>,
    /// The content document's href: whose own `<style>` fonts its stacks see (#183).
    document: &'f str,
    /// The font setting: what the stacks lead with (#205).
    choice: FontChoice,
    geometry: Geometry,
    plan: Plan<'t>,
    /// The edge boxes open around what's being planned, outermost first.
    open: Vec<usize>,
    /// Markers no line has taken yet.
    markers: usize,
}

impl<'t> Planner<'t, '_> {
    fn plan(
        tree: &'t BlockTree,
        fonts: &mut FontLibrary,
        lcx: &mut LayoutContext<()>,
        geometry: Geometry,
        document: &str,
        choice: FontChoice,
    ) -> Plan<'t> {
        let mut planner = Planner {
            fonts,
            lcx,
            document,
            choice,
            geometry,
            plan: Plan {
                events: Vec::new(),
                boxes: Vec::new(),
                texts: Vec::new(),
                replaced: Vec::new(),
            },
            open: Vec::new(),
            markers: 0,
        };
        for child in &tree.body.children {
            planner.block(child, geometry.x, geometry.column);
        }
        planner.plan
    }

    fn clamp_margin(&self, m: f32) -> f32 {
        m.clamp(0.0, self.geometry.height)
    }

    fn block(&mut self, block: &'t Block, x: f32, width: f32) {
        let (style, marker) = match block {
            Block::Container(c) => (&c.style, &c.marker),
            Block::Text(t) => (&t.style, &t.marker),
            Block::Replaced(r) => (&r.style, &None),
        };
        let enter = self.plan.events.len();
        self.plan.events.push(Event::Enter {
            before: style.break_before,
            keep: false,
        });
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
        let boxes = &self.plan.boxes;
        let used_top: f32 = self.open.iter().map(|&i| boxes[i].top_edge()).sum();
        let used_bottom: f32 = self.open.iter().map(|&i| boxes[i].bottom_edge()).sum();
        let [bt, pt] = fit(page - used_top, [style.border[0], style.padding[0]]);
        let [bb, pb] = fit(page - used_bottom, [style.border[2], style.padding[2]]);
        let (border, padding) = ([bt, br, bb, bl], [pt, pr, pb, pl]);
        let (x, width) = (x + left, (width - left - right).max(1.0));
        self.plan.events.push(Event::Margin(self.clamp_margin(top)));
        let edges = border.iter().any(|b| *b > 0.0) || padding[0] > 0.0 || padding[2] > 0.0;
        let edge_box = edges.then(|| {
            self.plan.boxes.push(EdgeBox {
                x,
                width,
                border,
                padding,
            });
            let i = self.plan.boxes.len() - 1;
            self.open.push(i);
            self.plan.events.push(Event::Open(i));
            i
        });
        let inset = border[3] + padding[3];
        let (x, width) = (x + inset, (width - inset - border[1] - padding[1]).max(1.0));
        let owner = self.markers;
        if let Some(marker) = marker {
            self.markers += 1;
            self.plan.events.push(Event::Marker(PendingMarker {
                marker: marker.clone(),
                right: x - MARKER_GAP * style.font_size,
            }));
        }
        match block {
            Block::Container(c) => {
                for child in &c.children {
                    self.block(child, x, width);
                }
            }
            Block::Text(t) => self.text(t, x, width),
            Block::Replaced(r) => self.replaced(r, x, width),
        }
        // A marker no line took (an item with no text) isn't drawn.
        if self.markers > owner {
            self.markers = owner;
            self.plan.events.push(Event::DropMarkers(owner));
        }
        if let Some(i) = edge_box {
            self.open.pop();
            self.plan.events.push(Event::Close(i));
        }
        // `break-inside: avoid` keeps the block on one page when it fits on an empty one, with
        // the open boxes' edges around it; else it splits as any block does (#13).
        if style.break_inside_avoid {
            let boxes = &self.plan.boxes;
            let edges: f32 = self
                .open
                .iter()
                .map(|&i| boxes[i].top_edge() + boxes[i].bottom_edge())
                .sum();
            let fits = self.plan.height(&self.plan.events[enter + 1..]) + edges <= g.height + 0.01;
            if let Event::Enter { keep, .. } = &mut self.plan.events[enter] {
                *keep = fits;
            }
        }
        self.plan.events.push(Event::Leave(style.break_after));
        self.plan.events.push(Event::Margin(self.clamp_margin(bottom)));
    }

    fn text(&mut self, block: &'t TextBlock, x: f32, width: f32) {
        let layout = self.layout(block, width);
        let text = self.plan.texts.len();
        for line in 0..layout.len() {
            self.plan.events.push(Event::Line { text, line });
        }
        if !layout.is_empty() {
            self.markers = 0;
        }
        self.plan.texts.push(Text {
            block,
            layout,
            chars: CharIndex::new(&block.text),
            x,
            width,
        });
    }

    /// The height an image may take (#182): the page's content height, less the edges of the
    /// boxes open around it, which reopen on every page.
    fn image_room(&self) -> f32 {
        let boxes = &self.plan.boxes;
        let edges: f32 = (self.open.iter())
            .map(|&i| boxes[i].top_edge() + boxes[i].bottom_edge())
            .sum();
        (self.geometry.height - edges).max(1.0)
    }

    /// Replaced block `r`, sized for a column `width` wide at `x` and the page height the open
    /// boxes' edges leave, placed by its alignment.
    fn replaced(&mut self, r: &ReplacedBlock, x: f32, width: f32) {
        let [w, h] = image_size(&r.image, width, self.image_room());
        let rtl = r.style.rtl;
        let left = match r.align {
            TextAlign::Left => x,
            TextAlign::Right => x + width - w,
            TextAlign::Center => x + (width - w) / 2.0,
            TextAlign::Start | TextAlign::Justify if !rtl => x,
            TextAlign::End if rtl => x,
            TextAlign::Start | TextAlign::Justify | TextAlign::End => x + width - w,
        };
        self.plan.replaced.push(Placed {
            x: left,
            width: w,
            height: h,
            path: r.path.clone(),
            image: r.image.clone(),
        });
        self.plan.events.push(Event::Replaced(self.plan.replaced.len() - 1));
    }

    fn layout(&mut self, block: &TextBlock, width: f32) -> Layout<()> {
        let style = &block.style;
        // The font stacks of the block and of each span whose family differs (#183), their names
        // shared (no copy per span), borrowed by the builder below.
        let block_stack = self.fonts.stack(&style.font_family, self.document, self.choice);
        let span_stacks: Vec<Option<Vec<Family>>> = (block.spans.iter())
            .map(|s| &s.style)
            .map(|s| {
                (s.font_family != style.font_family)
                    .then(|| self.fonts.stack(&s.font_family, self.document, self.choice))
            })
            .collect();
        // The small-caps switch (#159): small caps are real in a face with `smcp` and
        // synthesized in one without (IBM Plex Mono, most embedded faces), so parley shapes the
        // text with those spans' lowercase as capitals. Read per face: the span's stack's first
        // family (#183), in the span's weight and slant (#205).
        let synthesized: Vec<&Span> = (block.spans.iter().zip(&span_stacks))
            .filter(|(s, stack)| {
                let first = stack.as_deref().unwrap_or(&block_stack).first();
                // Bold is weight 600 and up: CSS's matching for a family with 400 and 700 faces,
                // as every bundled one has; an embedded family with other weights can differ.
                let bold = s.style.font_weight >= 600;
                s.style.features.caps != Caps::Normal && !first.is_some_and(|f| f.smcp(bold, s.style.italic))
            })
            .map(|(s, _)| s)
            .collect();
        let (shaped, shrunk) = synthesize_small_caps(&block.text, &synthesized);
        // The height an image in the text may take, as a replaced block's.
        let room = self.image_room();
        let mut b = self.lcx.ranged_builder(&mut self.fonts.cx, &shaped, 1.0, false);
        b.set_base_direction(if style.rtl {
            BaseDirection::Rtl
        } else {
            BaseDirection::Ltr
        });
        b.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(names(
            &block_stack,
        )))));
        b.push_default(StyleProperty::FontSize(style.font_size));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height,
        )));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(style.font_weight as f32)));
        for (span, stack) in block.spans.iter().zip(&span_stacks) {
            let (s, range) = (&span.style, span.range.clone());
            b.push(StyleProperty::FontSize(s.font_size), range.clone());
            b.push(
                StyleProperty::FontWeight(FontWeight::new(s.font_weight as f32)),
                range.clone(),
            );
            if s.italic {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            }
            if let Some(stack) = stack {
                b.push(
                    StyleProperty::FontFamily(FontFamily::List(Cow::Owned(names(stack)))),
                    range.clone(),
                );
            }
            let features = features(s);
            if !features.is_empty() {
                b.push(
                    StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(features))),
                    range.clone(),
                );
            }
            if s.letter_spacing != 0.0 {
                b.push(StyleProperty::LetterSpacing(s.letter_spacing), range.clone());
            }
            if s.word_spacing != 0.0 {
                b.push(StyleProperty::WordSpacing(s.word_spacing), range.clone());
            }
            match s.vertical_align {
                VerticalAlign::Baseline => {}
                VerticalAlign::Sub => b.push(StyleProperty::VerticalAlign(parley::VerticalAlign::SUB), range.clone()),
                VerticalAlign::Super => b.push(
                    StyleProperty::VerticalAlign(parley::VerticalAlign::SUPER),
                    range.clone(),
                ),
            }
            if s.underline {
                b.push(StyleProperty::Underline(true), range.clone());
            }
            if s.line_through {
                b.push(StyleProperty::Strikethrough(true), range.clone());
            }
        }
        for (range, size) in shrunk {
            b.push(StyleProperty::FontSize(size), range);
        }
        // Each image in the text, an inline box at its size (#182), on the baseline of the text
        // around it, raised or lowered by its own `vertical-align`.
        for (k, image) in block.images.iter().enumerate() {
            let [w, h] = image_size(&image.image, width, room);
            b.push_inline_box(InlineBox {
                id: k as u64,
                kind: InlineBoxKind::InFlow,
                index: image.index,
                width: w,
                height: h,
                baseline: None,
                vertical_align: match image.vertical_align {
                    VerticalAlign::Baseline => parley::VerticalAlign::BASELINE,
                    VerticalAlign::Sub => parley::VerticalAlign::SUB,
                    VerticalAlign::Super => parley::VerticalAlign::SUPER,
                },
            });
        }
        let mut layout = b.build(&shaped);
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
        // `text-align-last` (#160): the last line, and each before a hard break; parley's `None`
        // is CSS's `auto`.
        let options = AlignmentOptions {
            last_line_alignment: style.text_align_last.map(alignment),
            ..AlignmentOptions::default()
        };
        layout.align(alignment(style.text_align), options);
        layout
    }
}

/// The size image `image` is drawn at (#182), in a column `column` wide on a page whose content is
/// `page` tall: the book's `width` and `height` (a percentage is of the column, or of the page
/// height), one given and the other following the image's aspect, else its own size at 1 px =
/// 1 pt; then shrunk, aspect kept, to its `max-width` and `max-height`, and to the column and the
/// page.
fn image_size(image: &Image, column: f32, page: f32) -> [f32; 2] {
    let [iw, ih] = image.intrinsic;
    let aspect = if ih > 0.0 { iw / ih } else { 1.0 };
    let s = &image.size;
    let (mut w, mut h) = match (s.width.map(|w| w.resolve(column)), s.height.map(|h| h.resolve(page))) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w / aspect),
        (None, Some(h)) => (h * aspect, h),
        (None, None) => (iw, ih),
    };
    let limits = [
        (
            s.max_width.map(|m| m.resolve(column)),
            s.max_height.map(|m| m.resolve(page)),
        ),
        (Some(column), Some(page)),
    ];
    for (max_w, max_h) in limits {
        let k = [max_w.map(|m| m / w), max_h.map(|m| m / h)]
            .into_iter()
            .flatten()
            .filter(|k| k.is_finite())
            .fold(1.0f32, f32::min);
        if k < 1.0 {
            (w, h) = (w * k, h * k);
        }
    }
    [w.max(0.0), h.max(0.0)]
}

fn alignment(align: TextAlign) -> Alignment {
    match align {
        TextAlign::Start => Alignment::Start,
        TextAlign::End => Alignment::End,
        TextAlign::Left => Alignment::Left,
        TextAlign::Right => Alignment::Right,
        TextAlign::Center => Alignment::Center,
        TextAlign::Justify => Alignment::Justify,
    }
}

/// A font stack as parley takes it, its names borrowed.
fn names(stack: &[Family]) -> Vec<FontFamilyName<'_>> {
    (stack.iter())
        .map(|f| FontFamilyName::Named(Cow::Borrowed(&*f.name)))
        .collect()
}

/// A synthesized small capital's size, as a share of its text's (#155's fog: about a capital's
/// height at the x-height).
pub(crate) const SMALL_CAPS_SCALE: f32 = 0.7;

/// `text` as parley shapes it when `spans` synthesize small caps: each lowercase letter in them
/// is a capital (and, under `all-small-caps`, the capitals stay), set at
/// [`SMALL_CAPS_SCALE`] of the span's size, with the combining marks after it (a decomposed `é`
/// is shaped as one cluster). Returns the text to shape and the shrunk byte ranges with their
/// sizes. A letter is swapped only for a capital of the same UTF-8 length, which keeps every
/// byte offset, and so the page text keeps the source's case: `ß` (→ `SS`), dotless `ı` and long
/// `ſ` (→ the one-byte `I`, `S`) stay as they are, at full size.
fn synthesize_small_caps<'a>(text: &'a str, spans: &[&Span]) -> (Cow<'a, str>, Vec<(Range<usize>, f32)>) {
    if spans.is_empty() {
        return (Cow::Borrowed(text), Vec::new());
    }
    let mut shaped = String::with_capacity(text.len());
    let mut shrunk: Vec<(Range<usize>, f32)> = Vec::new();
    let mut spans = spans.iter().peekable();
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        shaped.push(c);
        while spans.peek().is_some_and(|s| s.range.end <= i) {
            spans.next();
        }
        let Some(span) = spans.peek().filter(|s| s.range.contains(&i)) else {
            continue;
        };
        // A mark goes with its letter: shrunk if the letter was.
        if crate::text::extends(c) {
            if let Some((r, _)) = shrunk.last_mut().filter(|(r, _)| r.end == i) {
                r.end = end;
            }
            continue;
        }
        let mut upper = c.to_uppercase();
        let capital = match (upper.next(), upper.next()) {
            (Some(u), None) if u.len_utf8() == c.len_utf8() => Some(u),
            _ => None,
        };
        let small = match capital {
            Some(u) if c.is_lowercase() => Some(u),
            _ if span.style.features.caps == Caps::AllSmall && c.is_uppercase() => Some(c),
            _ => None,
        };
        let Some(u) = small else { continue };
        shaped.pop();
        shaped.push(u);
        let size = span.style.font_size * SMALL_CAPS_SCALE;
        match shrunk.last_mut() {
            Some((r, s)) if r.end == i && *s == size => r.end = end,
            _ => shrunk.push((i..end, size)),
        }
    }
    (Cow::Owned(shaped), shrunk)
}

/// The OpenType features a run of style `s` is shaped with. Small caps ask for `smcp` (and
/// `c2sc`) whatever the face: in one without them the request does nothing, and
/// [`synthesize_small_caps`] has already shaped the span's letters as capitals.
fn features(s: &InlineStyle) -> Vec<FontFeature> {
    let tag = |t: [u8; 4]| parley::setting::Tag::from_bytes(t);
    let mut out = Vec::new();
    match s.features.caps {
        Caps::Normal => {}
        Caps::Small => out.push(FontFeature::new(tag(*b"smcp"), 1)),
        Caps::AllSmall => out.extend([*b"smcp", *b"c2sc"].map(|t| FontFeature::new(tag(t), 1))),
    }
    out.extend(
        s.features
            .settings()
            .into_iter()
            .map(|f| FontFeature::new(tag(f.tag), f.value)),
    );
    out
}

/// A block open around what's being laid out, for `break-inside` (#13).
#[derive(Clone, Copy)]
struct OpenBlock {
    /// `break-inside: avoid`, and it fits on a page.
    keep: bool,
    /// It has a line on a page: a break now would be inside it.
    started: bool,
}

/// Which kinds of break rule a break goes against, compared in order (CSS Fragmentation 3
/// §4.4 relaxes `orphans` and `widows` before `avoid`): a break that leaves a block fewer than
/// its `orphans` or `widows` lines is taken before one that crosses an `avoid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cost {
    /// A `break-before`/`-after: avoid` between the lines, or a kept block around them.
    avoid: bool,
    /// Fewer than `orphans` lines of a block left above it, or `widows` below.
    lines: bool,
}

/// Where a page could break: before the line at event `cursor`, and the paginator's state there.
struct Checkpoint {
    cursor: usize,
    cost: Cost,
    y: f32,
    at_top: bool,
    /// How far the page's contents reached.
    page: PageMark,
    open: Vec<usize>,
    /// The tops of the boxes open or pending.
    tops: Vec<(usize, Option<f32>)>,
    pending: Vec<Pending>,
    markers: Vec<PendingMarker>,
    blocks: Vec<OpenBlock>,
    avoid: bool,
    last: Option<(usize, usize)>,
}

struct Paginator<'a, 't> {
    fonts: &'a mut FontLibrary,
    lcx: &'a mut LayoutContext<()>,
    /// The content document's href (#183).
    document: &'a str,
    /// The font setting (#205).
    choice: FontChoice,
    geometry: Geometry,
    plan: &'a Plan<'t>,
    pages: Vec<Page>,
    page: Page,
    /// How far down the content area the next line goes.
    y: f32,
    /// Nothing but reopened edges is on the page yet: a margin here is dropped (#13).
    at_top: bool,
    /// Where each edge box starts on the current page: `None` until its top edge is placed.
    tops: Vec<Option<f32>>,
    /// The edge boxes open around what's being laid out, outermost first.
    open: Vec<usize>,
    pending: Vec<Pending>,
    markers: Vec<PendingMarker>,
    /// The blocks open around what's being laid out, outermost first.
    blocks: Vec<OpenBlock>,
    /// A break before the next line would cross a `break-before`/`-after: avoid`.
    avoid: bool,
    /// The page's first line and its last so far: a text block's index and the line's.
    first: Option<(usize, usize)>,
    /// The page's first line's event.
    first_at: Option<usize>,
    last: Option<(usize, usize)>,
    /// Where this page could break, in order.
    checkpoints: Vec<Checkpoint>,
}

impl Paginator<'_, '_> {
    /// Handles event `at`; returns the next event's index.
    fn event(&mut self, at: usize) -> usize {
        let plan = self.plan;
        match &plan.events[at] {
            Event::Enter { before, keep } => {
                self.breaks(*before);
                self.blocks.push(OpenBlock {
                    keep: *keep,
                    started: false,
                });
            }
            Event::Leave(after) => {
                self.blocks.pop();
                self.breaks(*after);
            }
            Event::Margin(m) => self.margin(*m),
            Event::Open(i) => {
                self.tops[*i] = None;
                self.open.push(*i);
                self.pending.push(Pending::Open(*i));
            }
            Event::Close(i) => self.close(*i),
            Event::Marker(m) => self.markers.push(m.clone()),
            Event::DropMarkers(n) => self.markers.truncate(*n),
            Event::Line { text, line } => return self.line(at, *text, *line),
            Event::Replaced(i) => return self.replaced(at, *i),
        }
        at + 1
    }

    /// A `break-before` or `break-after` here.
    fn breaks(&mut self, rule: Break) {
        match rule {
            Break::Auto => {}
            Break::Avoid => self.avoid = true,
            // A forced break on a page with no text yet would leave it empty: it's skipped (#13).
            Break::Page => {
                if self.page.has_content() {
                    self.break_page();
                }
            }
        }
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
        if self.tops[i].is_none() {
            // Not inside a box that's still waiting for its top edge: that one places it.
            let waiting = self.open.iter().any(|&j| self.tops[j].is_none());
            if !waiting && self.pending_end(false) <= self.geometry.height + 0.01 {
                self.flush(false);
            }
            return;
        }
        // Its bottom edge was reserved with its lines, so it fits; what's pending before it
        // (margins, empty boxes) may not, and then it's dropped, as a margin at a break is.
        if self.pending_end(false) > self.geometry.height + 0.01 {
            log::debug!("dropped what didn't fit before a box's bottom edge at a page's end");
            let tops = &self.tops;
            self.pending
                .retain(|p| matches!(p, Pending::Close(j) if tops[*j].is_some()));
        }
        self.flush(false);
    }

    /// Where `y` ends after placing what's pending (and the margin before a line, `line`), plus
    /// the bottom edges of the boxes open then: what has to fit on the page before a line.
    fn pending_end(&self, line: bool) -> f32 {
        let mut stack = Stack::new(self.y, self.at_top);
        for p in &self.pending {
            match *p {
                Pending::Margin(m) => stack.margin(m),
                Pending::Open(i) => stack.edge(self.plan.boxes[i].top_edge()),
                Pending::Close(i) => stack.edge(self.plan.boxes[i].bottom_edge()),
            }
        }
        if line && !stack.leading {
            stack.y += stack.margin;
        }
        stack.y + self.reserved()
    }

    /// The bottom edges of every open box: room a line has to leave for them (#13).
    fn reserved(&self) -> f32 {
        self.open.iter().map(|&i| self.plan.boxes[i].bottom_edge()).sum()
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
                    if self.plan.boxes[i].top_edge() > 0.0 {
                        self.settle(&mut margin, &mut leading, &mut waiting);
                        self.tops[i] = Some(self.y);
                        self.y += self.plan.boxes[i].top_edge();
                    } else {
                        waiting.push(i);
                    }
                }
                Pending::Close(i) => {
                    if self.plan.boxes[i].bottom_edge() > 0.0 {
                        self.settle(&mut margin, &mut leading, &mut waiting);
                        self.y += self.plan.boxes[i].bottom_edge();
                    } else {
                        // Margins collapse through its bottom; the boxes waiting start where it
                        // ends, at its (empty) content.
                        let y = self.y;
                        for w in waiting.drain(..) {
                            self.tops[w] = Some(y);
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
            self.tops[i] = Some(self.y);
        }
    }

    /// Draws edge box `i`'s borders on this page, from its top to `y`, the end of its bottom
    /// edge, as fills in ink.
    fn draw_box(&mut self, i: usize) {
        let b = &self.plan.boxes[i];
        let top = self.geometry.top + self.tops[i].unwrap_or(self.y);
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

    /// Whether a line `height` tall fits on the page after what's pending, leaving room for the
    /// open boxes' bottom edges.
    fn fits(&self, height: f32) -> bool {
        self.pending_end(true) + height <= self.geometry.height + 0.01
    }

    /// Places what's pending above a line `height` tall: all of it when it fits; on a page's
    /// first line that still doesn't fit, the margins and empty boxes pending above it are shed,
    /// and what's left, the open boxes' edges, comes to at most two thirds of the page.
    fn make_room(&mut self, height: f32) {
        if !self.fits(height) {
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
        let placed: Vec<usize> = self.open.iter().copied().filter(|&i| self.tops[i].is_some()).collect();
        for &i in placed.iter().rev() {
            self.y += self.plan.boxes[i].bottom_edge();
            self.draw_box(i);
        }
        let full = std::mem::replace(&mut self.page, new_page(self.geometry.viewport));
        self.pages.push(full);
        self.y = 0.0;
        self.at_top = true;
        for &i in &placed {
            self.tops[i] = Some(self.y);
            self.y += self.plan.boxes[i].top_edge();
        }
        // The checkpoints were this page's; the next page's first line starts its count.
        (self.first, self.first_at) = (None, None);
        self.checkpoints.clear();
    }

    /// Line `line` of text block `text`, at event `at`. On a page with lines, the break before it
    /// is a checkpoint; if it doesn't fit, the page breaks at the best checkpoint and the walk
    /// goes on from there.
    fn line(&mut self, at: usize, text: usize, line: usize) -> usize {
        let plan = self.plan;
        let t = &plan.texts[text];
        let l = t.layout.get(line).expect("a planned line");
        let height = line_height(&l);
        if self.page.has_content() {
            let cost = self.cost(text, line);
            self.checkpoints.push(self.checkpoint(at, cost));
            if !self.fits(height) {
                return self.break_at_best();
            }
        }
        self.make_room(height);
        let top = self.geometry.top + self.y;
        self.place_line(&l, t, text, top);
        for m in std::mem::take(&mut self.markers) {
            self.draw_marker(&m, &l, t.block, top);
        }
        self.y += height;
        for b in &mut self.blocks {
            b.started = true;
        }
        self.first.get_or_insert((text, line));
        self.first_at.get_or_insert(at);
        self.last = Some((text, line));
        self.avoid = false;
        at + 1
    }

    /// Breaks the page at the best checkpoint (the latest of the least costly: a break that keeps
    /// every rule if there is one on the page) and returns the event to go on from. The page
    /// keeps its first line or image whichever checkpoint it is.
    fn break_at_best(&mut self) -> usize {
        let (best, _) = self
            .checkpoints
            .iter()
            .enumerate()
            .min_by_key(|(i, c)| (c.cost, Reverse(*i)))
            .expect("this line's checkpoint");
        let checkpoint = self.checkpoints.swap_remove(best);
        let cursor = checkpoint.cursor;
        // Progress: the page keeps its first line, so the walk never comes back to it.
        debug_assert!(
            self.first_at.is_some_and(|first| cursor > first),
            "a break at event {cursor} would leave the page from event {:?} empty",
            self.first_at
        );
        self.restore(checkpoint);
        self.break_page();
        cursor
    }

    /// Replaced block `i`, at event `at` (#182): never split. If it doesn't fit in what's left of
    /// a page with something on it, the page breaks at the best checkpoint (the one before it,
    /// unless a rule says otherwise) and it starts the next. Its size already fits a page.
    fn replaced(&mut self, at: usize, i: usize) -> usize {
        let r = &self.plan.replaced[i];
        if self.page.has_content() {
            // Only `avoid`s count against a break before an image: `orphans` and `widows` count
            // lines (#13).
            let kept = self.blocks.iter().any(|b| b.keep && b.started);
            let cost = Cost {
                avoid: self.avoid || kept,
                lines: false,
            };
            self.checkpoints.push(self.checkpoint(at, cost));
            if !self.fits(r.height) {
                return self.break_at_best();
            }
        }
        self.make_room(r.height);
        let top = self.geometry.top + self.y;
        let rect = [r.x, top, r.width, r.height];
        self.page.images.push(PageImage {
            rect,
            path: r.path.clone(),
            source: r.image.source.clone(),
            block: true,
            opens_block: None,
            alt: r.image.alt.clone(),
            link: None,
        });
        let image = self.page.images.len() - 1;
        place_image_link(&mut self.page, image, &r.image, rect);
        self.y += r.height;
        for b in &mut self.blocks {
            b.started = true;
        }
        self.first_at.get_or_insert(at);
        // The next line isn't the next of a block's lines: no `orphans` or `widows` across it.
        self.last = None;
        self.avoid = false;
        at + 1
    }

    /// Adds this line's piece of each link of `block` on it (#181): the link's chars on the line,
    /// less the whitespace at either end, as a byte range in the page text and the union of
    /// their boxes. `placed` is each char the line put in the page text: its byte in the
    /// block's text and in the page's.
    fn place_links(&mut self, block: &TextBlock, placed: &[(usize, usize, char)]) {
        let (Some(first), Some(last)) = (placed.first(), placed.last()) else {
            return;
        };
        let line = first.0..last.0 + last.2.len_utf8();
        for link in block
            .links
            .iter()
            .filter(|l| l.range.start < line.end && line.start < l.range.end)
        {
            // A link's own leading space (`said<a> the</a>`), and the space a wrapped line hangs at
            // its end, aren't the link's to show.
            let chars: Vec<&(usize, usize, char)> = placed
                .iter()
                .filter(|(at, _, _)| link.range.contains(at))
                .skip_while(|(_, _, c)| c.is_whitespace())
                .collect();
            let Some(end) = chars.iter().rposition(|(_, _, c)| !c.is_whitespace()) else {
                continue;
            };
            let chars = &chars[..=end];
            let page_chars = self.page.text[..chars[0].1].chars().count();
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for (k, _) in chars.iter().enumerate() {
                let [x, y, w, h] = self.page.rects[page_chars + k];
                if w > 0.0 || h > 0.0 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h));
                }
            }
            if x0 > x1 {
                continue;
            }
            let (_, from, _) = *chars[0];
            let (_, to, c) = *chars[chars.len() - 1];
            let fragment = LinkFragment {
                rect: [x0, y0, x1 - x0, y1 - y0],
                text: Some(from..to + c.len_utf8()),
            };
            self.page.add_link(&link.link.href, &link.link.path, fragment);
        }
    }

    /// The rules a break before line `line` of text block `text` would go against.
    fn cost(&self, text: usize, line: usize) -> Cost {
        // A break inside a kept block. (One that fits on a page is split only when no break
        // keeps every rule, and then what's left of it fits on the next.)
        let kept = self.blocks.iter().any(|b| b.keep && b.started);
        let lines = self.last.is_some_and(|(t, _)| t == text) && {
            let style = &self.plan.texts[text].block.style;
            let above = match self.first {
                Some((t, first)) if t == text => line - first,
                _ => line,
            };
            let below = self.plan.texts[text].layout.len() - line;
            above < style.orphans as usize || below < style.widows as usize
        };
        Cost {
            avoid: self.avoid || kept,
            lines,
        }
    }

    fn checkpoint(&self, cursor: usize, cost: Cost) -> Checkpoint {
        let pending = self.pending.iter().filter_map(|p| match *p {
            Pending::Open(i) | Pending::Close(i) => Some(i),
            Pending::Margin(_) => None,
        });
        Checkpoint {
            cursor,
            cost,
            y: self.y,
            at_top: self.at_top,
            page: self.page.mark(),
            open: self.open.clone(),
            tops: self
                .open
                .iter()
                .copied()
                .chain(pending)
                .map(|i| (i, self.tops[i]))
                .collect(),
            pending: self.pending.clone(),
            markers: self.markers.clone(),
            blocks: self.blocks.clone(),
            avoid: self.avoid,
            last: self.last,
        }
    }

    /// Back to `c`: the page as it was there, and everything after it undone.
    fn restore(&mut self, c: Checkpoint) {
        self.page.truncate(c.page);
        for (i, top) in c.tops {
            self.tops[i] = top;
        }
        (self.y, self.at_top, self.avoid, self.last) = (c.y, c.at_top, c.avoid, c.last);
        (self.open, self.pending, self.markers, self.blocks) = (c.open, c.pending, c.markers, c.blocks);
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
        let style = block
            .spans
            .first()
            .map_or_else(|| InlineStyle::of(&block.style), |s| s.style.clone());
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
                // In the item's own family (a `::marker` inherits from its `li`), not its first
                // run's: an item that opens with `<code>` keeps a reading-font number (#159).
                let stack = self.fonts.stack(&block.style.font_family, self.document, self.choice);
                let names = names(&stack);
                let mut b = self.lcx.ranged_builder(&mut self.fonts.cx, text, 1.0, false);
                b.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(names))));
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
                        embolden: run.synthesis().embolden(),
                        skew: run.synthesis().skew(),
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

    /// Draws the hyphen of a line that breaks at a soft hyphen (#160), after its last char, in
    /// glyph run `gr`'s font and baseline at that char's size (its span's: a synthesized small
    /// capital is shrunk, a hyphen isn't): U+2010 HYPHEN, or U+002D where the font has none.
    /// Returns its left edge on the page and its width.
    ///
    /// #155's decision 2, decided here and in [`Geometry::new`]'s hanging room: the hyphen goes right after
    /// the line's last char (before it, in a right-to-left run) and **hangs into the margin**,
    /// because parley 0.12 breaks at a soft hyphen but neither draws a hyphen there nor counts
    /// one's width when it fits the line: linebender/parley#704 ("Handle soft hyphens"; our case
    /// in its comment https://github.com/linebender/parley/issues/704#issuecomment-7599793063).
    /// Remove this drawing and [`Geometry::new`]'s hanging room when a Rune bump brings a parley that counts and
    /// marks the hyphen at a soft-hyphen break. Like a list marker, the hyphen is drawn only: no
    /// page text, no char rect, no segment.
    fn draw_hyphen(
        &mut self,
        gr: &parley::GlyphRun<'_, ()>,
        dy: f32,
        block: &TextBlock,
        end: HyphenatedEnd,
    ) -> Option<(f32, f32)> {
        let HyphenatedEnd { last, last_box, next } = end;
        let run = gr.run();
        let font = run.font();
        let font_ref = swash::FontRef::from_index(font.data.data(), font.index as usize)?;
        let charmap = font_ref.charmap();
        let id = ['\u{2010}', '-']
            .into_iter()
            .map(|c| charmap.map(c))
            .find(|&id| id != 0)?;
        let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
        let size = block
            .spans
            .iter()
            .find(|s| s.range.contains(&last))
            .map_or(run.font_size(), |s| s.style.font_size);
        let advance = font_ref.glyph_metrics(&coords).scale(size).advance_width(id);
        let x = if run.is_rtl() {
            last_box[0] - advance
        } else {
            last_box[0] + last_box[2]
        };
        let at = block.source[next];
        self.page.runs.push(GlyphRun {
            font: font.clone(),
            size,
            coords,
            // The hyphen is drawn as its last char's run is.
            embolden: run.synthesis().embolden(),
            skew: run.synthesis().skew(),
            glyphs: vec![Glyph {
                id: id.into(),
                x,
                y: gr.baseline() + dy,
            }],
            path: block.path.clone(),
            // No source text: the hyphen isn't the book's.
            source: at..at,
        });
        Some((x, advance))
    }

    /// Draws the **missing glyphs** of the page's glyph run `drawn` (#185): each `.notdef`
    /// (glyph 0) in it becomes the placeholder, `�` from Plex Mono
    /// ([`Placeholder`](crate::fonts::Placeholder)), at the run's size, centred where the
    /// `.notdef` was (the shaped advance is kept, so lines and anchors don't move). `missing` is
    /// the text of each cluster with a `.notdef`: its chars the run's face has no glyph for, but
    /// for invisible formatting ones, go to [`Page::missing`]. The user's decision on #180: a
    /// reader should notice a missing character, not see a blank box, and be able to ask for a
    /// font. Like a list marker, the placeholder is drawn only: no page text, no char rect, no
    /// segment.
    fn draw_missing(&mut self, drawn: usize, missing: &[&str]) {
        let run = &mut self.page.runs[drawn];
        let notdefs: Vec<Glyph> = run.glyphs.iter().filter(|g| g.id == 0).copied().collect();
        if notdefs.is_empty() {
            return;
        }
        run.glyphs.retain(|g| g.id != 0);
        let face = swash::FontRef::from_index(run.font.data.data(), run.font.index as usize);
        let notdef = face.map_or(0.0, |f| f.glyph_metrics(&run.coords).scale(run.size).advance_width(0));
        let p = &self.fonts.placeholder;
        let width = p.advance * run.size;
        // Plex's own bold or italic where the run is one (a real face of the run's, or one it
        // synthesizes), so the placeholder matches its neighbours' weight and slant.
        let attributes = face.map(|f| f.attributes());
        let bold = run.embolden || attributes.is_some_and(|a| a.weight().0 >= 600);
        let italic = run.skew.is_some() || attributes.is_some_and(|a| a.style() != swash::Style::Normal);
        let placeholder = GlyphRun {
            font: p.face(bold, italic),
            size: run.size,
            coords: Vec::new(),
            embolden: false,
            skew: None,
            glyphs: (notdefs.iter())
                .map(|g| Glyph {
                    id: p.glyph,
                    x: g.x + (notdef - width) / 2.0,
                    y: g.y,
                })
                .collect(),
            path: run.path.clone(),
            // No source text: the placeholder isn't the book's.
            source: run.source.start..run.source.start,
        };
        for text in missing {
            let visible = || text.chars().filter(|&c| !is_default_ignorable(c));
            // The chars the face lacks: not the base a missing combining mark sits on.
            let lacks: Vec<char> = visible()
                .filter(|&c| face.is_none_or(|f| f.charmap().map(c) == 0))
                .collect();
            if lacks.is_empty() {
                self.page.missing.extend(visible());
            } else {
                self.page.missing.extend(lacks);
            }
        }
        self.page.runs.push(placeholder);
    }

    /// Adds one line of `text` (text block `index`) to the page with its top at `top`: its glyph
    /// runs, its chars with a box each, then a `'\n'`.
    fn place_line(&mut self, line: &parley::Line<'_, ()>, text: &Text<'_>, index: usize, top: f32) {
        let (block, chars, dx) = (text.block, &text.chars, text.x);
        let height = line_height(line);
        let dy = top - line.metrics().block_min_coord;
        let range = line_range(line, block);
        // A box per byte of the line, filled from the clusters (justification is in their advance).
        let mut boxes: Vec<Option<[f32; 4]>> = vec![None; range.len()];
        let mut consumed: HashMap<usize, usize> = HashMap::new();
        // Where the line's text ends before its trailing whitespace, which hangs past the line's
        // end: it's never decorated. (A soft hyphen there has no width, so it widens nothing; the
        // drawn hyphen widens the decoration below.)
        let line_text = &block.text[range.clone()];
        let shown_end = range.start + line_text.trim_end().len();
        // When the line breaks at a soft hyphen (#160; not at the block's end, where nothing
        // follows it), the char before it: the hyphen is drawn after that.
        let hyphenated = (range.end < block.text.len() && line_text.ends_with(SOFT_HYPHEN))
            .then(|| {
                line_text[..line_text.len() - SOFT_HYPHEN.len_utf8()]
                    .char_indices()
                    .next_back()
            })
            .flatten()
            .map(|(i, _)| range.start + i);

        // The line's images, in order: their link pieces go after its text's.
        let mut images = Vec::new();
        for item in line.items() {
            let gr = match item {
                PositionedLayoutItem::GlyphRun(gr) => gr,
                // An image in the line (#182), at its place.
                PositionedLayoutItem::InlineBox(b) => {
                    let image = &block.images[b.id as usize];
                    let rect = [b.x + dx, b.y + dy, b.width, b.height];
                    self.page.images.push(PageImage {
                        rect,
                        path: image.path.clone(),
                        source: image.image.source.clone(),
                        block: false,
                        opens_block: (image.index == 0).then_some(index),
                        alt: image.image.alt.clone(),
                        link: None,
                    });
                    images.push((self.page.images.len() - 1, &image.image, rect));
                    continue;
                }
            };
            let run = gr.run();
            let text = run.text_range();
            let (start, end) = (text.start.max(range.start), text.end.min(range.end));
            self.page.runs.push(GlyphRun {
                font: run.font().clone(),
                size: run.font_size(),
                coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
                embolden: run.synthesis().embolden(),
                skew: run.synthesis().skew(),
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
            let drawn = self.page.runs.len() - 1;
            // The text of the clusters no face in the stack has.
            let mut missing = Vec::new();
            // A run can span several glyph runs; carry on where the last one stopped.
            let skip = consumed.entry(run.index()).or_default();
            let mut x = gr.offset();
            let stop = gr.offset() + gr.advance() - 0.01;
            let mut n = 0;
            // The run's extent, its trailing whitespace left out, for its decorations.
            let mut shown = (f32::MAX, f32::MIN);
            // This glyph run draws the char before the line's soft hyphen.
            let mut ends_word = false;
            for cluster in run.visual_clusters().skip(*skip) {
                if x >= stop {
                    break;
                }
                let advance = cluster.advance();
                if cluster.text_range().start < shown_end {
                    shown = (shown.0.min(x), shown.1.max(x + advance));
                }
                ends_word |= hyphenated.is_some_and(|last| cluster.text_range().contains(&last));
                for at in cluster.text_range() {
                    if let Some(slot) = at.checked_sub(range.start).and_then(|i| boxes.get_mut(i)) {
                        *slot = Some([x + dx, top, advance, height]);
                    }
                }
                if cluster.glyphs().any(|g| g.id == 0) {
                    missing.push(&block.text[cluster.text_range()]);
                }
                x += advance;
                n += 1;
            }
            *skip += n;
            self.draw_missing(drawn, &missing);
            // The glyph run of the char before the line's soft hyphen draws the hyphen after it,
            // and its decorations run under the hyphen too. (One parley run can be several glyph
            // runs, one per style: `infor<i>mation</i>`'s soft hyphen is in the italic one.)
            if let Some(last) = hyphenated.filter(|_| ends_word)
                && let Some(last_box) = boxes[last - range.start]
                && let Some((left, width)) = self.draw_hyphen(
                    &gr,
                    dy,
                    block,
                    HyphenatedEnd {
                        last,
                        last_box,
                        next: chars.at(range.end),
                    },
                )
            {
                shown = (shown.0.min(left - dx), shown.1.max(left - dx + width));
            }
            // Underline and line-through (#159): fills in ink across the run, at the offset and
            // thickness of the run's font (parley draws nothing). Ink is reader-owned, so a
            // decoration's colour and style are dropped.
            let (style, m) = (gr.style(), run.font_metrics());
            let baseline = gr.baseline() + dy;
            for (decoration, offset, size) in [
                (&style.underline, m.underline_offset, m.underline_size),
                (&style.strikethrough, m.strikethrough_offset, m.strikethrough_size),
            ] {
                if let Some(d) = decoration
                    && shown.1 > shown.0
                {
                    let (offset, size) = (d.offset.unwrap_or(offset), d.size.unwrap_or(size));
                    let (left, width) = (shown.0 + dx, shown.1 - shown.0);
                    self.page.fills.push([left, baseline - offset, width, size.max(0.5)]);
                }
            }
        }

        let hard = line_text.ends_with('\n');
        let body = line_text.strip_suffix('\n').unwrap_or(line_text);
        let start = self.page.text.len();
        let end_x = boxes.iter().flatten().map(|b| b[0] + b[2]).fold(dx, f32::max);
        // Where each of the line's chars went in the page text (a soft hyphen goes nowhere).
        let mut placed: Vec<(usize, usize, char)> = Vec::with_capacity(body.len());
        let mut sources = Vec::with_capacity(body.chars().count());
        for (i, c) in body.char_indices() {
            // A soft hyphen is never page text (#160): copy and anchors never see one.
            if c == SOFT_HYPHEN {
                continue;
            }
            placed.push((range.start + i, self.page.text.len(), c));
            // A table row's cell gap is no char of the source (its offset is the next cell's).
            let gap = if c == CELL_GAP && block.tag == "tr" {
                NOT_SOURCE
            } else {
                0
            };
            sources.push(block.source[chars.at(range.start + i)] as u32 | gap);
            self.page.text.push(c);
            self.page.rects.push(boxes[i].unwrap_or([end_x, top, 0.0, height]));
        }
        // A line's trailing whitespace can have boxes outside the column (#167): the space of a
        // justified line starts at the edge and runs on (at the left edge, in a right-to-left
        // line), `pre-wrap` keeps several, and Rune paints every char box of a selection, so the
        // highlight stuck out of the column. Clamp the whole run into it. A visible char is left
        // where it is: an overlong word overflows, and its last letter keeps a box to hit.
        let (left, right) = (dx, dx + text.width);
        let n = self.page.rects.len();
        for k in 0..placed.iter().rev().take_while(|p| p.2.is_whitespace()).count() {
            let r = &mut self.page.rects[n - 1 - k];
            let (x0, x1) = (r[0].clamp(left, right), (r[0] + r[2]).clamp(left, right));
            *r = [x0, r[1], x1 - x0, r[3]];
        }
        self.place_links(block, &placed);
        for (at, image, rect) in images {
            place_image_link(&mut self.page, at, image, rect);
        }
        self.page.segments.push(Segment {
            text: start..self.page.text.len(),
            block: index,
            path: block.path.clone(),
            source: block.source[chars.at(range.start)]..block.source[chars.at(range.end)],
            chars: sources,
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
        if self.pending_end(false) > self.geometry.height + 0.01 && self.page.has_content() {
            self.pending.clear();
        }
        self.flush(false);
        if self.page.has_content() || self.pages.is_empty() {
            self.pages.push(self.page);
        }
        self.pages
    }
}

/// The end of a line that breaks at a soft hyphen, for [`Paginator::draw_hyphen`].
struct HyphenatedEnd {
    /// The line's last char before the soft hyphen: its byte in the block's text, and its box.
    last: usize,
    last_box: [f32; 4],
    /// The next line's first char, by index: the hyphen takes its source offset, as the soft
    /// hyphen does.
    next: usize,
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

/// The byte range of `block`'s text on `line`. A line holding only images (#182) has none:
/// parley 0.12 gives it `usize::MAX..0` (`line_break.rs` unions only text runs), so it's the
/// empty range where its first image sits. Fixed upstream by linebender/parley#902 (0.13.0:
/// in-flow inline boxes are U+FFFC chars in the text, so a box-only line has a range). Drop
/// this when Rune's pin reaches parley ≥ 0.13; that migration also has to insert a U+FFFC per
/// image under `RangedBuilder`, which moves `InlineImage::index` and the text maps.
fn line_range(line: &parley::Line<'_, ()>, block: &TextBlock) -> Range<usize> {
    let range = line.text_range();
    if range.start <= range.end {
        return range;
    }
    let at = line
        .items()
        .find_map(|item| match item {
            PositionedLayoutItem::InlineBox(b) => block.images.get(b.id as usize).map(|i| i.index),
            PositionedLayoutItem::GlyphRun(_) => None,
        })
        .unwrap_or(0);
    at..at
}

/// An image in a link is a piece of that link's region (#184): its box, with no text. The
/// image (`page.images[at]`) names the region.
fn place_image_link(page: &mut Page, at: usize, image: &Image, rect: [f32; 4]) {
    if let Some(link) = &image.link {
        let fragment = LinkFragment { rect, text: None };
        page.images[at].link = Some(page.add_link(&link.href, &link.path, fragment));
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
