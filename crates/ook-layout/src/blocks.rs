//! The block model (#9): container blocks holding text blocks and replaced blocks (#182). Every
//! text block keeps its source element's path and, for each of its chars, the offset in that
//! element's source text (ADR-0003), so collapsing whitespace never loses the way back to the
//! source.
//!
//! An image (`img`, or an inline `<svg>`) alone in its block, whitespace aside, is a **replaced
//! block**, placed by that block's `text-align`; a floated one is a centred replaced block,
//! wherever it is (the text around it splits there); any other is an [`InlineImage`] in its
//! text block's line. `video`, `audio`, `object`, `embed`, `iframe` and `canvas` are dropped.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::ResourceResolver;
use crate::hyphenate::{self, SOFT_HYPHEN};
use crate::image::{lone_image, serialize_svg, svg_size};
use crate::page::ImageSource;
use crate::sheets::resolve;
use crate::style::{
    Basis, Break, Cascade, ComputedStyle, Display, Element, Features, FontFamilies, Hyphens, ListStyleType, Rel,
    ReplacedSize, Size, SizeBasis, TextAlign, TextTransform, VerticalAlign, body_size,
};
use crate::text;
use ook_core::Typography;

/// Element-child indices from `<body>`, 0-based (ADR-0003). `<body>` itself is the empty path.
pub type ElementPath = Arc<[u32]>;

/// Elements whose content isn't text: images (`img`, `svg`) are drawn (#182), the rest dropped.
const REPLACED: [&str; 9] = [
    "img", "image", "svg", "video", "audio", "object", "embed", "iframe", "canvas",
];

/// The gap between two table cells' text in a linearized row (#9): an em space, mapped to the
/// next cell's first source char.
pub const CELL_GAP: char = '\u{2003}';

#[derive(Clone, Debug)]
pub enum Block {
    Container(ContainerBlock),
    Text(TextBlock),
    Replaced(ReplacedBlock),
}

/// A **replaced block** (#182): an image laid out as a block of its own, never split.
#[derive(Clone, Debug)]
pub struct ReplacedBlock {
    /// The element's tag (`img`, `svg`).
    pub tag: String,
    /// The image element's path: a page that starts with this block anchors to it (ADR-0003).
    pub path: ElementPath,
    /// The image element's own style: its margins, borders and breaks.
    pub style: ComputedStyle,
    /// Where it sits in its column: the `text-align` of the block holding it (`justify` is the
    /// start); a floated image is centred.
    pub align: TextAlign,
    pub image: Image,
}

/// An image in a line of text (#182): a parley inline box at its size, on the baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct InlineImage {
    /// Its byte offset in its [`TextBlock`]'s text: it sits before the char there.
    pub index: usize,
    pub path: ElementPath,
    pub image: Image,
    /// Its own `vertical-align`, against the text it's in.
    pub vertical_align: VerticalAlign,
}

/// An image as layout sizes it (#182).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub source: ImageSource,
    /// Its own size in CSS pixels (1 px = 1 pt), read from its header.
    pub intrinsic: [f32; 2],
    /// The size the book asks for: its CSS `width`, `height`, `max-width` and `max-height`, and
    /// where the CSS gives no `width` or `height`, its `width` and `height` attributes.
    pub size: ReplacedSize,
    /// Its description (`alt`, trimmed): what a screen reader reads (#184). `None` for an image
    /// with no `alt` or an empty one (decorative), which a screen reader skips.
    pub alt: Option<String>,
    /// The `a[href]` it's in, if any: an image in a link is a **link region** (#184).
    pub link: Option<Arc<LinkTarget>>,
}

/// A block that holds other blocks and contributes only its edges.
#[derive(Clone, Debug)]
pub struct ContainerBlock {
    pub tag: String,
    pub path: ElementPath,
    pub style: ComputedStyle,
    /// A list item's marker, drawn on its first line.
    pub marker: Option<Marker>,
    pub children: Vec<Block>,
}

/// A list item's marker (#157): drawn outside the item, on its first line, with no page text
/// (see `typeset`'s `draw_marker`).
#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Disc,
    Circle,
    Square,
    /// A number or letter with its `.`: `3.`, `c.`, `iv.`.
    Text(String),
}

impl Marker {
    /// The marker of list item number `n` in style `style`, or none. A letter or roman style
    /// falls back to decimal for a number it can't write (as CSS's counter styles do).
    pub fn of(style: ListStyleType, n: i64) -> Option<Marker> {
        let text = match style {
            ListStyleType::None => return None,
            ListStyleType::Disc => return Some(Marker::Disc),
            ListStyleType::Circle => return Some(Marker::Circle),
            ListStyleType::Square => return Some(Marker::Square),
            ListStyleType::Decimal => None,
            ListStyleType::LowerAlpha => alpha(n),
            ListStyleType::UpperAlpha => alpha(n).map(|a| a.to_ascii_uppercase()),
            ListStyleType::LowerRoman => roman(n),
            ListStyleType::UpperRoman => roman(n).map(|r| r.to_ascii_uppercase()),
        };
        Some(Marker::Text(format!("{}.", text.unwrap_or_else(|| n.to_string()))))
    }
}

/// `a`…`z`, `aa`…: CSS's alphabetic counter, from 1.
fn alpha(n: i64) -> Option<String> {
    if n < 1 {
        return None;
    }
    let (mut n, mut out) = (n, Vec::new());
    while n > 0 {
        n -= 1;
        out.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).ok()
}

/// Lower-case roman numerals, 1 to 3999.
fn roman(n: i64) -> Option<String> {
    if !(1..=3999).contains(&n) {
        return None;
    }
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let (mut n, mut out) = (n, String::new());
    for (value, numeral) in NUMERALS {
        while n >= value {
            out.push_str(numeral);
            n -= value;
        }
    }
    Some(out)
}

/// One flow of styled text, laid out as lines: an element whose content is all inline, or an
/// anonymous run of inline content between the blocks of a container.
#[derive(Clone, Debug)]
pub struct TextBlock {
    /// The source element's tag.
    pub tag: String,
    /// Inline content sitting directly in a container, next to its blocks.
    pub anonymous: bool,
    /// The source element: this block's own element, or the container of an anonymous block.
    pub path: ElementPath,
    /// The block's own style (margins, alignment, indent); an anonymous block has no margins,
    /// padding or borders.
    pub style: ComputedStyle,
    /// A list item's marker, drawn on its first line.
    pub marker: Option<Marker>,
    /// The text after whitespace collapsing; `'\n'` is a hard line break. A soft hyphen
    /// ([`SOFT_HYPHEN`]) is a place the line may break with a hyphen (#160): the book's own,
    /// and under `hyphens: auto` the dictionary's. It's never page text.
    pub text: String,
    /// Inline styles over byte ranges of `text`, covering all of it in order.
    pub spans: Vec<Span>,
    /// For each char of `text`, its offset (in Unicode scalar values) in the source element's
    /// descendant text, plus one more entry: the offset where the block's source ends.
    pub source: Vec<usize>,
    /// The links over its text (an `a[href]`, #9's intrinsic link behaviour), in order: an `a`
    /// inside the block, or one around it.
    pub links: Vec<LinkSpan>,
    /// The images in its lines (#182), in order.
    pub images: Vec<InlineImage>,
}

/// A link over a byte range of a [`TextBlock`]'s text.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkSpan {
    pub range: Range<usize>,
    pub link: Arc<LinkTarget>,
}

/// An `a[href]`: its `href` as the book wrote it (`ook-layout` only emits hrefs; resolving them
/// is `ook-core`'s, #17), and the `a` element's path, which tells one link from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkTarget {
    pub href: String,
    pub path: ElementPath,
}

/// The inline style of a run of text. Its `text-transform` is already in the text.
#[derive(Clone, Debug, PartialEq)]
pub struct InlineStyle {
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    /// Set in the monospace face (#159).
    pub monospace: bool,
    /// The book's `font-family` list, which typesetting makes its font stack (#183).
    pub font_family: FontFamilies,
    pub features: Features,
    /// In points.
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub vertical_align: VerticalAlign,
    pub underline: bool,
    pub line_through: bool,
    /// The font size (a multiple of the body's) and spacings before the reading settings, which
    /// [`InlineStyle::apply`] writes `font_size`, `letter_spacing` and `word_spacing` from (#204).
    basis: InlineBasis,
}

#[derive(Clone, Debug, PartialEq)]
struct InlineBasis {
    font_size: f32,
    letter_spacing: Rel,
    word_spacing: Rel,
}

impl InlineStyle {
    pub(crate) fn of(style: &ComputedStyle) -> InlineStyle {
        InlineStyle {
            basis: InlineBasis {
                font_size: style.basis.font_size,
                letter_spacing: style.basis.letter_spacing,
                word_spacing: style.basis.word_spacing,
            },
            font_size: style.font_size,
            font_weight: style.font_weight,
            italic: style.italic,
            monospace: style.monospace,
            font_family: style.font_family.clone(),
            features: style.features.clone(),
            letter_spacing: style.letter_spacing,
            word_spacing: style.word_spacing,
            vertical_align: style.vertical_align,
            underline: style.underline,
            line_through: style.line_through,
        }
    }
}

impl InlineStyle {
    /// Writes the reading settings' body font size `body` into the run (#204), as
    /// [`ComputedStyle::apply`] does into its element.
    fn apply(&mut self, body: f32) {
        self.font_size = self.basis.font_size * body;
        self.letter_spacing = self.basis.letter_spacing.at(body);
        self.word_spacing = self.basis.word_spacing.at(body);
    }
}

impl fmt::Display for InlineStyle {
    /// For the block tree's span lines: size and weight always, then only what's set.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.1}pt w{}", self.font_size, self.font_weight)?;
        if self.italic {
            write!(f, " italic")?;
        }
        self.fmt_type(f)
    }
}

impl InlineStyle {
    /// Its type beyond size, weight and italic, each part only when set: ` monospace small-caps
    /// onum letter-spacing 2.0 super underline`. The block tree's block lines name the same.
    pub(crate) fn fmt_type(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.monospace {
            write!(f, " monospace")?;
        }
        // Only a list that names a family says more than ` monospace` does (#183).
        if self.font_family.names_a_family() {
            write!(f, " family {}", self.font_family)?;
        }
        write!(f, "{}", self.features)?;
        if self.letter_spacing != 0.0 {
            write!(f, " letter-spacing {:.1}", self.letter_spacing)?;
        }
        if self.word_spacing != 0.0 {
            write!(f, " word-spacing {:.1}", self.word_spacing)?;
        }
        match self.vertical_align {
            VerticalAlign::Baseline => {}
            VerticalAlign::Sub => write!(f, " sub")?,
            VerticalAlign::Super => write!(f, " super")?,
        }
        if self.underline {
            write!(f, " underline")?;
        }
        if self.line_through {
            write!(f, " line-through")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: InlineStyle,
}

/// A content document's blocks: the children of `<body>`.
#[derive(Clone, Debug)]
pub struct BlockTree {
    pub body: ContainerBlock,
}

impl TextBlock {
    /// The heading level of the block's tag: 1 for `h1` up to 6 for `h6`.
    pub fn heading_level(&self) -> Option<u32> {
        let level = self.tag.strip_prefix('h')?.parse().ok()?;
        (1..=6).contains(&level).then_some(level)
    }
}

impl BlockTree {
    /// Every text block, in reading order.
    pub fn text_blocks(&self) -> Vec<&TextBlock> {
        fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a TextBlock>) {
            for b in blocks {
                match b {
                    Block::Container(c) => walk(&c.children, out),
                    Block::Text(t) => out.push(t),
                    Block::Replaced(_) => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.body.children, &mut out);
        out
    }
}

/// Writes the reading settings into every style of `tree` (ADR-0002, #204): each block's, each
/// run's and each image's size, from what the cascade left. A tree [`build`] made, applied under
/// one typography and then another, equals one applied under the second alone, so the cascade
/// runs once per document whatever the settings do.
pub(crate) fn apply(tree: &mut BlockTree, typography: &Typography) {
    fn walk(blocks: &mut [Block], typography: &Typography, body: f32) {
        for block in blocks {
            match block {
                Block::Container(c) => {
                    c.style.apply(typography);
                    walk(&mut c.children, typography, body);
                }
                Block::Text(t) => {
                    t.style.apply(typography);
                    for span in &mut t.spans {
                        span.style.apply(body);
                    }
                    for image in &mut t.images {
                        image.image.size.apply(body);
                    }
                }
                Block::Replaced(r) => {
                    r.style.apply(typography);
                    r.image.size.apply(body);
                }
            }
        }
    }
    let body = body_size(typography);
    tree.body.style.apply(typography);
    walk(&mut tree.body.children, typography, body);
}

/// Builds the block tree of `body`, from the content document at zip path `href`, whose images'
/// sizes come from `resources`, before the reading settings: [`apply`] writes them in.
pub fn build(
    body: roxmltree::Node<'_, '_>,
    cascade: &Cascade<'_>,
    href: &str,
    resources: &dyn ResourceResolver,
) -> BlockTree {
    let root = &ComputedStyle::root();
    let styles = Styles::compute(body, cascade, root);
    let body_style = styles.get(body).clone();
    let children = Builder {
        styles: &styles,
        href,
        resources,
    }
    .children(body, &[]);
    BlockTree {
        body: ContainerBlock {
            tag: "body".into(),
            path: Arc::from([]),
            style: body_style,
            marker: None,
            children,
        },
    }
}

/// The computed style of every element in `<body>`, by node id.
struct Styles {
    by_id: Vec<Option<ComputedStyle>>,
}

impl Styles {
    fn compute(body: roxmltree::Node<'_, '_>, cascade: &Cascade<'_>, root: &ComputedStyle) -> Styles {
        let len = body.document().descendants().count();
        let mut by_id: Vec<Option<ComputedStyle>> = vec![None; len];
        // The ancestors of body (html) cascade too, so `html { … }` rules reach the body.
        let mut parent = root.clone();
        for ancestor in body
            .ancestors()
            .filter(|n| n.is_element())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            parent = cascade.compute(Element(ancestor), &parent);
            by_id[ancestor.id().get_usize()] = Some(parent.clone());
        }
        for node in body.descendants().filter(|n| n.is_element()).skip(1) {
            let parent = node
                .parent_element()
                .and_then(|p| by_id[p.id().get_usize()].as_ref())
                .unwrap_or(root);
            let style = cascade.compute(Element(node), parent);
            by_id[node.id().get_usize()] = Some(style);
        }
        Styles { by_id }
    }

    fn get(&self, node: roxmltree::Node<'_, '_>) -> &ComputedStyle {
        self.by_id[node.id().get_usize()]
            .as_ref()
            .expect("every element in body has a style")
    }

    fn parent_of(&self, text: roxmltree::Node<'_, '_>) -> &ComputedStyle {
        self.get(text.parent_element().expect("a text node in body has a parent element"))
    }
}

fn is_replaced(node: roxmltree::Node<'_, '_>) -> bool {
    let name = node.tag_name().name();
    REPLACED.iter().any(|r| name.eq_ignore_ascii_case(r))
}

/// An element's tag, lowercased: an older book may write `<P>` (#14), and its RS defaults
/// match regardless (`style.rs`).
fn tag(node: roxmltree::Node<'_, '_>) -> String {
    node.tag_name().name().to_ascii_lowercase()
}

/// Chars of `node`'s descendant source text.
fn text_len(node: roxmltree::Node<'_, '_>) -> usize {
    if node.is_text() {
        return node.text().map_or(0, |t| t.chars().count());
    }
    node.descendants()
        .filter(|n| n.is_text())
        .map(|n| n.text().map_or(0, |t| t.chars().count()))
        .sum()
}

struct Builder<'s> {
    styles: &'s Styles,
    /// The content document's zip path: an image's `src` resolves against it.
    href: &'s str,
    resources: &'s dyn ResourceResolver,
}

impl Builder<'_> {
    /// The image `node` (an `img` or `svg`, styled `style`, in `link` or no link) draws, sized:
    /// `None` (logged) for one that isn't an image, has no file, or whose size can't be read: it
    /// lays out as nothing.
    fn image(
        &self,
        node: roxmltree::Node<'_, '_>,
        style: &ComputedStyle,
        link: Option<Arc<LinkTarget>>,
    ) -> Option<Image> {
        let tag = node.tag_name().name().to_ascii_lowercase();
        let (source, intrinsic) = match tag.as_str() {
            "img" => {
                let src = node.attribute("src").unwrap_or("").trim();
                let Some(href) = resolve(self.href, src) else {
                    if src.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:")) {
                        log::debug!("a data: image skipped (only the book's files are read)");
                    } else {
                        log::debug!("dropped <img> with no src in the book: {src:?}");
                    }
                    return None;
                };
                let info = self.resources.image(&href)?;
                (ImageSource::Href(info.draws.unwrap_or(href)), info.size)
            }
            "svg" => {
                let bytes = serialize_svg(node);
                let Some(size) = svg_size(&bytes) else {
                    log::warn!("an inline <svg> in {} doesn't parse: laid out as nothing", self.href);
                    return None;
                };
                // The cover idiom: an SVG wrapping one image draws that image, resolved against
                // the SVG's own href (an inline SVG's is its document's).
                let source = match lone_image(node).and_then(|inner| resolve(self.href, inner)) {
                    Some(inner) => ImageSource::Href(inner),
                    None => ImageSource::Svg(Arc::from(bytes)),
                };
                (source, size)
            }
            _ => {
                log::debug!("dropped <{tag}> (only images are drawn)");
                return None;
            }
        };
        // The attributes are presentational hints: any CSS size beats them.
        let attribute = |name| node.attribute(name).and_then(Size::attribute).map(SizeBasis::from);
        let [width, height, max_width, max_height] = style.size.basis;
        let size = ReplacedSize::from_basis([
            width.or_else(|| attribute("width")),
            height.or_else(|| attribute("height")),
            max_width,
            max_height,
        ]);
        // An SVG has no `alt`: it's read by nothing (its `<title>` is out of scope).
        let alt = (node.attribute("alt").map(str::trim))
            .filter(|alt| !alt.is_empty())
            .map(str::to_owned);
        Some(Image {
            source,
            intrinsic,
            size,
            alt,
            link,
        })
    }

    /// A replaced block for the image `node` (at `path`), aligned in a block styled `holder`.
    fn replaced(&self, node: roxmltree::Node<'_, '_>, path: &[u32], holder: &ComputedStyle) -> Option<Block> {
        let style = self.styles.get(node);
        let image = self.image(node, style, enclosing_link(node, path))?;
        Some(Block::Replaced(ReplacedBlock {
            tag: tag(node),
            path: Arc::from(path),
            style: style.clone(),
            align: placed(style, holder),
            image,
        }))
    }

    /// Whether `node` takes part as a block: it's display: block, or an inline element that
    /// holds blocks (it then passes through as a container).
    fn is_block(&self, node: roxmltree::Node<'_, '_>) -> bool {
        node.is_element()
            && match self.styles.get(node).display {
                Display::Block | Display::ListItem => true,
                Display::None => false,
                Display::Inline | Display::TableCell => !is_replaced(node) && self.has_block_child(node),
            }
    }

    fn has_block_child(&self, node: roxmltree::Node<'_, '_>) -> bool {
        node.children().any(|c| self.is_block(c))
    }

    /// The blocks for the children of `node` (at `path`).
    fn children(&self, node: roxmltree::Node<'_, '_>, path: &[u32]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut run: Option<InlineRun> = None;
        let mut offset = 0;
        let mut index = 0u32;
        // The list items among the children are numbered from `ol[start]`, or 1; an item's
        // `value` renumbers it and the ones after (#157). `reversed` is dropped.
        let mut number = node
            .tag_name()
            .name()
            .eq_ignore_ascii_case("ol")
            .then(|| node.attribute("start")?.trim().parse::<i64>().ok())
            .flatten()
            .unwrap_or(1);
        for child in node.children() {
            let child_path = || [path, &[index]].concat();
            if self.is_block(child) {
                if let Some(r) = run.take() {
                    out.extend(r.finish_anonymous(node, path, self.styles.get(node)));
                }
                let style = self.styles.get(child);
                let marker = if style.display == Display::ListItem {
                    if let Some(value) = child.attribute("value").and_then(|v| v.trim().parse::<i64>().ok()) {
                        number = value;
                    }
                    number += 1;
                    Marker::of(style.list_style_type, number - 1)
                } else {
                    None
                };
                if let Some(b) = self.block(child, &child_path(), marker) {
                    out.push(b);
                }
            } else {
                let r = run.get_or_insert_with(|| InlineRun::new(offset, enclosing_link(node, path)));
                r.node(child, &child_path(), self);
            }
            offset += text_len(child);
            if child.is_element() {
                index += 1;
            }
        }
        if let Some(r) = run.take() {
            out.extend(r.finish_anonymous(node, path, self.styles.get(node)));
        }
        out
    }

    fn block(&self, node: roxmltree::Node<'_, '_>, path: &[u32], marker: Option<Marker>) -> Option<Block> {
        let style = self.styles.get(node).clone();
        let tag = tag(node);
        if style.display == Display::None {
            return None;
        }
        if is_replaced(node) {
            // A block-level image, placed by the block holding it.
            let holder = node.parent_element().map_or(&style, |p| self.styles.get(p));
            return self.replaced(node, path, holder);
        }
        let path: ElementPath = Arc::from(path);
        if self.has_block_child(node) {
            let children = self.children(node, &path);
            return Some(Block::Container(ContainerBlock {
                tag,
                path,
                style,
                marker,
                children,
            }));
        }
        let mut run = InlineRun::new(0, enclosing_link(node, &path));
        run.children(node, &path, self);
        let end = text_len(node);
        let mut pieces = run.finish(end);
        if let [Piece::Text(_)] = pieces.as_slice() {
            let Some(Piece::Text(c)) = pieces.pop() else {
                unreachable!()
            };
            return Some(Block::Text(c.block(tag, false, path, style, marker)));
        }
        // An empty block still has its edges; one whose images are blocks, or whose text a float
        // splits, holds them.
        let children = pieces
            .into_iter()
            .map(|piece| piece.block(&tag, &path, &style))
            .collect();
        Some(Block::Container(ContainerBlock {
            tag,
            path,
            style,
            marker,
            children,
        }))
    }
}

/// What one flow of inline content becomes (#182): runs of text, and the images that are blocks
/// of their own (alone, whitespace aside, or floated), in order.
enum Piece {
    Text(Collapsed),
    Image(Box<Found>),
}

impl Piece {
    /// The piece as a block inside a block styled `holder` (with tag `tag`, at `path`): its text
    /// an anonymous text block, its image a replaced block.
    fn block(self, tag: &str, path: &ElementPath, holder: &ComputedStyle) -> Block {
        match self {
            Piece::Text(c) => Block::Text(c.block(tag.to_owned(), true, path.clone(), anonymous(holder), None)),
            Piece::Image(found) => Block::Replaced(ReplacedBlock {
                tag: found.tag,
                path: found.image.path,
                align: placed(&found.style, holder),
                style: found.style,
                image: found.image.image,
            }),
        }
    }
}

/// Where a replaced block styled `style` sits in a block styled `holder`: centred if it floats
/// (#9), else by the holder's `text-align`.
fn placed(style: &ComputedStyle, holder: &ComputedStyle) -> TextAlign {
    if style.float {
        TextAlign::Center
    } else {
        holder.text_align
    }
}

/// An image found in inline content, with what makes it a block or not.
#[derive(Clone)]
struct Found {
    tag: String,
    style: ComputedStyle,
    image: InlineImage,
}

/// The style of an anonymous block of `holder`'s inline content: its own, without the edges and
/// breaks, which are the holder's.
fn anonymous(holder: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        // The edges `apply` writes (#204).
        basis: Basis {
            margin: [Rel::ZERO; 4],
            padding: [Rel::ZERO; 4],
            border: [Rel::ZERO; 4],
            ..holder.basis.clone()
        },
        margin: [0.0; 4],
        padding: [0.0; 4],
        border: [0.0; 4],
        // Its container's breaks are the container's (#158).
        break_before: Break::Auto,
        break_after: Break::Auto,
        break_inside_avoid: false,
        ..holder.clone()
    }
}

/// The `a[href]` that `node` (at `path`) is, or is inside, if any, up to `<body>`: the link a
/// block's text starts in (a block-level `a`, or an `a` around blocks).
fn enclosing_link(node: roxmltree::Node<'_, '_>, path: &[u32]) -> Option<Arc<LinkTarget>> {
    // `node` is `path.len()` elements below `<body>`; its `k`th element ancestor (itself at 0)
    // is at `path[..len - k]`.
    node.ancestors()
        .filter(|n| n.is_element())
        .take(path.len())
        .enumerate()
        .find_map(|(k, n)| link_of(n, &path[..path.len() - k]))
}

/// The link `node` (at `path`) makes, if it's an `a` with an `href`.
fn link_of(node: roxmltree::Node<'_, '_>, path: &[u32]) -> Option<Arc<LinkTarget>> {
    let href = node.attribute("href")?;
    node.tag_name().name().eq_ignore_ascii_case("a").then(|| {
        Arc::new(LinkTarget {
            href: href.to_owned(),
            path: Arc::from(path),
        })
    })
}

/// What one flow of inline content collapses to: a [`TextBlock`]'s text, spans, source map,
/// links and inline images.
struct Collapsed {
    text: String,
    spans: Vec<Span>,
    source: Vec<usize>,
    links: Vec<LinkSpan>,
    images: Vec<InlineImage>,
}

impl Collapsed {
    fn block(
        self,
        tag: String,
        anonymous: bool,
        path: ElementPath,
        style: ComputedStyle,
        marker: Option<Marker>,
    ) -> TextBlock {
        TextBlock {
            tag,
            anonymous,
            path,
            style,
            marker,
            text: self.text,
            spans: self.spans,
            source: self.source,
            links: self.links,
            images: self.images,
        }
    }

    /// Splits off the text from byte `at` on (a float's place, #182), its own spans, source,
    /// links and images moved to start at 0.
    fn split_off(&mut self, at: usize) -> Collapsed {
        let chars = self.text[..at].chars().count();
        let text = self.text.split_off(at);
        // The source map has one more entry than chars: where the text ends. Both halves keep it.
        let source = self.source[chars..].to_vec();
        self.source.truncate(chars + 1);
        let clip = |r: &Range<usize>| r.start.max(at) - at..r.end.max(at) - at;
        let spans = (self.spans.iter())
            .map(|s| Span {
                range: clip(&s.range),
                style: s.style.clone(),
            })
            .filter(|s| !s.range.is_empty())
            .collect();
        let links = (self.links.iter())
            .map(|l| LinkSpan {
                range: clip(&l.range),
                link: l.link.clone(),
            })
            .filter(|l| !l.range.is_empty())
            .collect();
        let images = (self.images.iter())
            .filter(|i| i.index >= at)
            .map(|i| InlineImage {
                index: i.index - at,
                ..i.clone()
            })
            .collect();
        for s in &mut self.spans {
            s.range.end = s.range.end.min(at);
        }
        self.spans.retain(|s| !s.range.is_empty());
        for l in &mut self.links {
            l.range.end = l.range.end.min(at);
        }
        self.links.retain(|l| !l.range.is_empty());
        self.images.retain(|i| i.index < at);
        Collapsed {
            text,
            spans,
            source,
            links,
            images,
        }
    }

    /// Drops the whitespace a split left at the start: a line never starts with a collapsed space.
    fn trim_start(&mut self) {
        let n = self.text.len() - self.text.trim_start_matches(' ').len();
        if n == 0 {
            return;
        }
        let rest = self.split_off(n);
        *self = rest;
    }
}

/// A char waiting to be pushed (a collapsed space, a cell gap): its source offset, style and
/// link.
type Waiting = (usize, InlineStyle, Option<Arc<LinkTarget>>);

/// Inline content being collapsed into one flow of text.
struct InlineRun {
    text: String,
    spans: Vec<Span>,
    source: Vec<usize>,
    links: Vec<LinkSpan>,
    /// The images found, at their byte offsets in `text`.
    images: Vec<Found>,
    /// The link the next text is in.
    link: Option<Arc<LinkTarget>>,
    /// The source offset of the whitespace waiting to become one space.
    pending_space: Option<Waiting>,
    /// The source offset of a table cell's start, waiting to become a [`CELL_GAP`] before its
    /// first char (an empty cell adds none).
    pending_gap: Option<Waiting>,
    /// The source offset of the next char.
    offset: usize,
    /// For each char of `text`, the dictionary it's hyphenated with: `None` unless it's
    /// `hyphens: auto` in a language hypher has (#160).
    langs: Vec<Option<hypher::Lang>>,
    /// The dictionary of the text being pushed.
    lang: Option<hypher::Lang>,
}

impl InlineRun {
    fn new(offset: usize, link: Option<Arc<LinkTarget>>) -> InlineRun {
        InlineRun {
            text: String::new(),
            spans: Vec::new(),
            source: Vec::new(),
            links: Vec::new(),
            images: Vec::new(),
            link,
            pending_space: None,
            pending_gap: None,
            offset,
            langs: Vec::new(),
            lang: None,
        }
    }

    /// `node`'s children (`node` at `path`).
    fn children(&mut self, node: roxmltree::Node<'_, '_>, path: &[u32], builder: &Builder<'_>) {
        let mut index = 0u32;
        for child in node.children() {
            self.node(child, &[path, &[index]].concat(), builder);
            if child.is_element() {
                index += 1;
            }
        }
    }

    /// `node`, at `path` if it's an element.
    fn node(&mut self, node: roxmltree::Node<'_, '_>, path: &[u32], builder: &Builder<'_>) {
        let styles = builder.styles;
        if node.is_text() {
            let style = styles.parent_of(node);
            self.text_node(node.text().unwrap_or(""), style);
            return;
        }
        if !node.is_element() {
            return;
        }
        let style = styles.get(node);
        let tag = node.tag_name().name();
        if style.display != Display::None
            && is_replaced(node)
            && let Some(image) = builder.image(node, style, self.link.clone())
        {
            // In the flow, the whitespace before it is before it; a float takes no place in the
            // line (#182).
            if !style.float
                && let Some((at, space_style, space_link)) = self.pending_space.take()
                && !self.text.is_empty()
                && !self.text.ends_with('\n')
            {
                self.push_linked(' ', at, space_style, space_link);
            }
            self.images.push(Found {
                tag: tag.to_ascii_lowercase(),
                style: style.clone(),
                image: InlineImage {
                    index: self.text.len(),
                    path: Arc::from(path),
                    image,
                    vertical_align: style.vertical_align,
                },
            });
        }
        if style.display == Display::None || is_replaced(node) {
            self.offset += text_len(node);
            return;
        }
        if tag.eq_ignore_ascii_case("br") {
            self.pending_space = None;
            self.pending_gap = None;
            self.push('\n', self.offset, InlineStyle::of(style));
            return;
        }
        // A cell after another in its row starts with the cell gap, which takes the place of the
        // whitespace between the cells.
        if style.display == Display::TableCell && !self.text.is_empty() && !self.text.ends_with('\n') {
            self.pending_gap = Some((self.offset, InlineStyle::of(style), self.link.clone()));
        }
        // An `a[href]` links what's in it (the innermost one, if they nest).
        let outer = match link_of(node, path) {
            Some(link) => self.link.replace(link),
            None => self.link.clone(),
        };
        self.children(node, path, builder);
        self.link = outer;
    }

    fn text_node(&mut self, text: &str, style: &ComputedStyle) {
        let inline = InlineStyle::of(style);
        self.lang = style
            .dictionary
            .filter(|_| style.hyphens == Hyphens::Auto)
            .map(|d| d.lang());
        for c in text.chars() {
            let at = self.offset;
            self.offset += 1;
            // `hyphens: none` takes the book's soft hyphens out: the line never breaks there.
            if c == SOFT_HYPHEN && style.hyphens == Hyphens::None {
                continue;
            }
            let shown = style.preserve_whitespace && c != '\r' || !c.is_ascii_whitespace();
            if shown && let Some((gap_at, gap_style, gap_link)) = self.pending_gap.take() {
                self.pending_space = None;
                self.push_linked(CELL_GAP, gap_at, gap_style, gap_link);
            }
            if style.preserve_whitespace {
                match c {
                    '\r' => {}
                    '\t' => self.push(' ', at, inline.clone()),
                    c => self.shown(c, at, &inline, style.text_transform),
                }
            } else if c.is_ascii_whitespace() {
                if self.pending_space.is_none() {
                    self.pending_space = Some((at, inline.clone(), self.link.clone()));
                }
            } else {
                if let Some((space_at, space_style, space_link)) = self.pending_space.take()
                    && !self.text.is_empty()
                    && !self.text.ends_with('\n')
                {
                    self.push_linked(' ', space_at, space_style, space_link);
                }
                self.shown(c, at, &inline, style.text_transform);
            }
        }
    }

    /// Source char `c` (at source offset `at`) as `text-transform` shows it (#159): each char it
    /// becomes maps to `at`, so `ß` uppercased is `SS`, both at the `ß`. The page text, and so
    /// copy, is what's shown.
    fn shown(&mut self, c: char, at: usize, style: &InlineStyle, transform: TextTransform) {
        match transform {
            TextTransform::None => self.push(c, at, style.clone()),
            TextTransform::Uppercase => c.to_uppercase().for_each(|u| self.push(u, at, style.clone())),
            TextTransform::Lowercase => c.to_lowercase().for_each(|l| self.push(l, at, style.clone())),
            TextTransform::Capitalize if self.at_word_start() => {
                text::titlecase(c).for_each(|t| self.push(t, at, style.clone()))
            }
            TextTransform::Capitalize => self.push(c, at, style.clone()),
        }
    }

    /// Whether the next char starts a word, for `capitalize`: the text so far doesn't end in a
    /// char of a word (a letter or digit, a combining mark on one, an apostrophe: so "don't"
    /// and a decomposed "été" stay one word each). A cell gap or a space ends a word.
    fn at_word_start(&self) -> bool {
        !self.text.chars().next_back().is_some_and(text::in_word)
    }

    fn push(&mut self, c: char, source: usize, style: InlineStyle) {
        self.push_linked(c, source, style, self.link.clone());
    }

    /// [`InlineRun::push`], in `link` (or no link).
    fn push_linked(&mut self, c: char, source: usize, style: InlineStyle, link: Option<Arc<LinkTarget>>) {
        let start = self.text.len();
        self.text.push(c);
        self.source.push(source);
        self.langs.push(self.lang);
        match self.spans.last_mut() {
            Some(span) if span.style == style && span.range.end == start => span.range.end = self.text.len(),
            _ => self.spans.push(Span {
                range: start..self.text.len(),
                style,
            }),
        }
        let Some(link) = link else { return };
        match self.links.last_mut() {
            Some(l) if l.link == link && l.range.end == start => l.range.end = self.text.len(),
            _ => self.links.push(LinkSpan {
                range: start..self.text.len(),
                link,
            }),
        }
    }

    /// The pieces the run makes (#182): its text with its images inline, split where an image
    /// floats (before it, it, after it); a stretch with nothing but whitespace gives its images,
    /// each a block of its own. `end` is where the source ends.
    fn finish(self, end: usize) -> Vec<Piece> {
        let (collapsed, found) = self.collapse(end);
        let Some(mut rest) = collapsed else {
            return found.into_iter().map(|f| Piece::Image(Box::new(f))).collect();
        };
        let mut pieces = Vec::new();
        // The inline images of `rest` so far, and where `rest` starts in the whole text.
        let (mut inline, mut base) = (Vec::new(), 0);
        for f in found {
            let at = f.image.index.saturating_sub(base).min(rest.text.len());
            if !f.style.float {
                inline.push(Found {
                    image: InlineImage {
                        index: at,
                        ..f.image.clone()
                    },
                    ..f
                });
                continue;
            }
            let mut after = rest.split_off(at);
            let trimmed = after.text.len() - after.text.trim_start_matches(' ').len();
            after.trim_start();
            emit(
                &mut pieces,
                std::mem::replace(&mut rest, after),
                std::mem::take(&mut inline),
            );
            pieces.push(Piece::Image(Box::new(f)));
            base += at + trimmed;
        }
        emit(&mut pieces, rest, inline);
        pieces
    }

    /// The collapsed text, or `None` when nothing but whitespace was there, and the images found,
    /// their offsets in that text. `end` is where the source ends.
    fn collapse(mut self, end: usize) -> (Option<Collapsed>, Vec<Found>) {
        // A trailing hard break adds no line of its own.
        while self.text.ends_with('\n') && !self.text.trim().is_empty() {
            let len = self.text.len() - 1;
            self.text.truncate(len);
            self.source.pop();
            self.langs.pop();
            if let Some(span) = self.spans.last_mut() {
                span.range.end = len;
                if span.range.is_empty() {
                    self.spans.pop();
                }
            }
            if let Some(link) = self.links.last_mut().filter(|l| l.range.end > len) {
                link.range.end = len;
                if link.range.is_empty() {
                    self.links.pop();
                }
            }
        }
        let mut found = std::mem::take(&mut self.images);
        if self.text.trim().is_empty() {
            return (None, found);
        }
        let len = self.text.len();
        for f in &mut found {
            f.image.index = f.image.index.min(len);
        }
        let shift = self.insert_soft_hyphens();
        for f in &mut found {
            f.image.index += shift(f.image.index);
        }
        self.source.push(end);
        let collapsed = Collapsed {
            text: self.text,
            spans: self.spans,
            source: self.source,
            links: self.links,
            images: Vec::new(),
        };
        (Some(collapsed), found)
    }

    /// Under `hyphens: auto`, a soft hyphen at each of the dictionary's break points (#160), as
    /// shown (after `text-transform`). Each maps to the source offset of the char after it, so
    /// it's in that char's span and adds no source text: anchors never count one.
    /// Returns how far each byte offset of the old text moved.
    fn insert_soft_hyphens(&mut self) -> impl Fn(usize) -> usize + use<> {
        let points = if self.langs.iter().all(Option::is_none) {
            Vec::new()
        } else {
            hyphenate::break_points(&self.text, &self.langs)
        };
        let positions = points.clone();
        let shift = move |at: usize| SOFT_HYPHEN.len_utf8() * positions.partition_point(|&p| p < at);
        if points.is_empty() {
            return shift;
        }
        for span in &mut self.spans {
            span.range = span.range.start + shift(span.range.start)..span.range.end + shift(span.range.end);
        }
        for link in &mut self.links {
            link.range = link.range.start + shift(link.range.start)..link.range.end + shift(link.range.end);
        }
        let mut text = String::with_capacity(self.text.len() + shift(usize::MAX));
        let mut source = Vec::with_capacity(self.source.len() + points.len());
        let mut next = points.iter().peekable();
        for ((i, c), &at) in self.text.char_indices().zip(&self.source) {
            if next.next_if(|&&p| p == i).is_some() {
                text.push(SOFT_HYPHEN);
                source.push(at);
            }
            text.push(c);
            source.push(at);
        }
        (self.text, self.source) = (text, source);
        shift
    }

    /// The blocks of `container`'s inline content (at `path`, styled `style`): anonymous text
    /// blocks and the images that are blocks of their own.
    fn finish_anonymous(self, container: roxmltree::Node<'_, '_>, path: &[u32], style: &ComputedStyle) -> Vec<Block> {
        let end = self.offset;
        let (tag, path) = (tag(container), Arc::from(path));
        (self.finish(end).into_iter())
            .map(|piece| piece.block(&tag, &path, style))
            .collect()
    }
}

/// Adds a stretch of text between floats to `pieces`, with its inline images: a text piece, or
/// when it's only whitespace, its images as blocks of their own.
fn emit(pieces: &mut Vec<Piece>, mut text: Collapsed, inline: Vec<Found>) {
    if text.text.trim().is_empty() {
        pieces.extend(inline.into_iter().map(|f| Piece::Image(Box::new(f))));
        return;
    }
    let len = text.text.len();
    text.images = (inline.into_iter())
        .map(|f| InlineImage {
            index: f.image.index.min(len),
            ..f.image
        })
        .collect();
    pieces.push(Piece::Text(text));
}

fn path_str(path: &[u32]) -> String {
    if path.is_empty() {
        return "body".into();
    }
    path.iter().map(u32::to_string).collect::<Vec<_>>().join("/")
}

fn quoted(text: &str, max: usize) -> String {
    let shown: String = text.chars().take(max).collect::<String>().replace('\n', "⏎");
    let total = text.chars().count();
    if total > max {
        format!("{shown:?}… ({total} chars)")
    } else {
        format!("{shown:?}")
    }
}

impl fmt::Display for BlockTree {
    /// One line per block with its computed style, then its text and the inline runs whose
    /// style differs from the block's: the form the `layout__block_tree__*` snapshots review.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn marker(f: &mut fmt::Formatter<'_>, marker: &Option<Marker>) -> fmt::Result {
            match marker {
                None => writeln!(f),
                Some(Marker::Text(text)) => writeln!(f, " · marker {text:?}"),
                Some(m) => writeln!(f, " · marker {}", format!("{m:?}").to_lowercase()),
            }
        }
        fn image(f: &mut fmt::Formatter<'_>, image: &Image) -> fmt::Result {
            let [w, h] = image.intrinsic;
            write!(f, "{:?} {w:.0}×{h:.0}", image.source)?;
            let s = &image.size;
            for (name, size) in [
                ("width", s.width),
                ("height", s.height),
                ("max-width", s.max_width),
                ("max-height", s.max_height),
            ] {
                match size {
                    Some(Size::Pt(pt)) => write!(f, " {name} {pt:.1}")?,
                    Some(Size::Percent(p)) => write!(f, " {name} {p:.0}%")?,
                    None => {}
                }
            }
            writeln!(f)
        }
        fn block(f: &mut fmt::Formatter<'_>, b: &Block, depth: usize) -> fmt::Result {
            let pad = "  ".repeat(depth);
            match b {
                Block::Container(c) => {
                    write!(f, "{pad}container <{}> {} · {}", c.tag, path_str(&c.path), c.style)?;
                    marker(f, &c.marker)?;
                    for child in &c.children {
                        block(f, child, depth + 1)?;
                    }
                }
                Block::Text(t) => {
                    let anon = if t.anonymous { " (anonymous)" } else { "" };
                    write!(f, "{pad}text <{}>{anon} {} · {}", t.tag, path_str(&t.path), t.style)?;
                    marker(f, &t.marker)?;
                    writeln!(f, "{pad}  {}", quoted(&t.text, 80))?;
                    let base = InlineStyle::of(&t.style);
                    for span in t.spans.iter().filter(|s| s.style != base) {
                        writeln!(f, "{pad}  · {} {}", span.style, quoted(&t.text[span.range.clone()], 40))?;
                    }
                    for l in &t.links {
                        let (href, path) = (&l.link.href, path_str(&l.link.path));
                        writeln!(
                            f,
                            "{pad}  · link {href:?} {path} {}",
                            quoted(&t.text[l.range.clone()], 40)
                        )?;
                    }
                    for i in &t.images {
                        write!(f, "{pad}  · image {} at {}: ", path_str(&i.path), i.index)?;
                        image(f, &i.image)?;
                    }
                }
                Block::Replaced(r) => {
                    write!(f, "{pad}replaced <{}> {} · {}", r.tag, path_str(&r.path), r.style)?;
                    writeln!(f, " · {}", format!("{:?}", r.align).to_lowercase())?;
                    write!(f, "{pad}  ")?;
                    image(f, &r.image)?;
                }
            }
            Ok(())
        }
        writeln!(f, "container <body> body · {}", self.body.style)?;
        for child in &self.body.children {
            block(f, child, 1)?;
        }
        Ok(())
    }
}
