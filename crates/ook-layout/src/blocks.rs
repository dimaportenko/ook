//! The block model (#9): container blocks holding text blocks. Replaced blocks are dropped
//! with a debug log until slice 7. Every text block keeps its source element's path and, for
//! each of its chars, the offset in that element's source text (ADR-0003), so collapsing
//! whitespace never loses the way back to the source.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::style::{Cascade, ComputedStyle, Display, Element};

/// Element-child indices from `<body>`, 0-based (ADR-0003). `<body>` itself is the empty path.
pub type ElementPath = Arc<[u32]>;

/// Elements whose content is an image rather than text: dropped until slice 7.
const REPLACED: [&str; 9] = [
    "img", "image", "svg", "video", "audio", "object", "embed", "iframe", "canvas",
];

#[derive(Clone, Debug)]
pub enum Block {
    Container(ContainerBlock),
    Text(TextBlock),
}

/// A block that holds other blocks and contributes only its edges.
#[derive(Clone, Debug)]
pub struct ContainerBlock {
    pub tag: String,
    pub path: ElementPath,
    pub style: ComputedStyle,
    pub children: Vec<Block>,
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
    /// The block's own style (margins, alignment, indent); an anonymous block has no margins.
    pub style: ComputedStyle,
    /// The text after whitespace collapsing; `'\n'` is a hard line break.
    pub text: String,
    /// Inline styles over byte ranges of `text`, covering all of it in order.
    pub spans: Vec<Span>,
    /// For each char of `text`, its offset (in Unicode scalar values) in the source element's
    /// descendant text, plus one more entry: the offset where the block's source ends.
    pub source: Vec<usize>,
}

impl TextBlock {
    /// The heading level when the source element is `h1`–`h6`.
    pub fn heading_level(&self) -> Option<u8> {
        match self.tag.as_str() {
            "h1" => Some(1),
            "h2" => Some(2),
            "h3" => Some(3),
            "h4" => Some(4),
            "h5" => Some(5),
            "h6" => Some(6),
            _ => None,
        }
    }
}

/// The inline style of a run of text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InlineStyle {
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
}

impl InlineStyle {
    fn of(style: &ComputedStyle) -> InlineStyle {
        InlineStyle {
            font_size: style.font_size,
            font_weight: style.font_weight,
            italic: style.italic,
        }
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

impl BlockTree {
    /// Every text block, in reading order.
    pub fn text_blocks(&self) -> Vec<&TextBlock> {
        fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a TextBlock>) {
            for b in blocks {
                match b {
                    Block::Container(c) => walk(&c.children, out),
                    Block::Text(t) => out.push(t),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.body.children, &mut out);
        out
    }
}

/// Builds the block tree of `body`.
pub fn build(body: roxmltree::Node<'_, '_>, cascade: &Cascade<'_>, root: &ComputedStyle) -> BlockTree {
    let styles = Styles::compute(body, cascade, root);
    let body_style = styles.get(body).clone();
    let children = Builder { styles: &styles }.children(body, &[]);
    BlockTree {
        body: ContainerBlock {
            tag: "body".into(),
            path: Arc::from([]),
            style: body_style,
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
    REPLACED.contains(&node.tag_name().name())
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
}

impl Builder<'_> {
    /// Whether `node` takes part as a block: it's display: block, or an inline element that
    /// holds blocks (it then passes through as a container).
    fn is_block(&self, node: roxmltree::Node<'_, '_>) -> bool {
        node.is_element()
            && match self.styles.get(node).display {
                Display::Block => true,
                Display::None => false,
                Display::Inline => !is_replaced(node) && self.has_block_child(node),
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
        for child in node.children() {
            let child_path = || [path, &[index]].concat();
            if self.is_block(child) {
                if let Some(r) = run.take() {
                    out.extend(r.finish_anonymous(node, path, self.styles.get(node)));
                }
                if let Some(b) = self.block(child, &child_path()) {
                    out.push(b);
                }
            } else {
                let r = run.get_or_insert_with(|| InlineRun::new(offset));
                r.node(child, self.styles);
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

    fn block(&self, node: roxmltree::Node<'_, '_>, path: &[u32]) -> Option<Block> {
        let style = self.styles.get(node).clone();
        let tag = node.tag_name().name().to_owned();
        if style.display == Display::None {
            return None;
        }
        if is_replaced(node) {
            log::debug!("dropped replaced block <{tag}> at {path:?} (images come in slice 7)");
            return None;
        }
        let path: ElementPath = Arc::from(path);
        if self.has_block_child(node) {
            let children = self.children(node, &path);
            return Some(Block::Container(ContainerBlock {
                tag,
                path,
                style,
                children,
            }));
        }
        let mut run = InlineRun::new(0);
        for child in node.children() {
            run.node(child, self.styles);
        }
        let end = text_len(node);
        match run.finish(end) {
            Some((text, spans, source)) => Some(Block::Text(TextBlock {
                tag,
                anonymous: false,
                path,
                style,
                text,
                spans,
                source,
            })),
            // An empty block still has its edges.
            None => Some(Block::Container(ContainerBlock {
                tag,
                path,
                style,
                children: Vec::new(),
            })),
        }
    }
}

/// Inline content being collapsed into one flow of text.
struct InlineRun {
    text: String,
    spans: Vec<Span>,
    source: Vec<usize>,
    /// The source offset of the whitespace waiting to become one space.
    pending_space: Option<(usize, InlineStyle)>,
    /// The source offset of the next char.
    offset: usize,
}

impl InlineRun {
    fn new(offset: usize) -> InlineRun {
        InlineRun {
            text: String::new(),
            spans: Vec::new(),
            source: Vec::new(),
            pending_space: None,
            offset,
        }
    }

    fn node(&mut self, node: roxmltree::Node<'_, '_>, styles: &Styles) {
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
        if style.display == Display::None || is_replaced(node) {
            if is_replaced(node) {
                log::debug!("dropped inline replaced element <{tag}> (images come in slice 7)");
            }
            self.offset += text_len(node);
            return;
        }
        if tag == "br" {
            self.pending_space = None;
            self.push('\n', self.offset, InlineStyle::of(style));
            return;
        }
        for child in node.children() {
            self.node(child, styles);
        }
    }

    fn text_node(&mut self, text: &str, style: &ComputedStyle) {
        let inline = InlineStyle::of(style);
        for c in text.chars() {
            let at = self.offset;
            self.offset += 1;
            if style.preserve_whitespace {
                match c {
                    '\r' => {}
                    '\t' => self.push(' ', at, inline),
                    c => self.push(c, at, inline),
                }
            } else if c.is_ascii_whitespace() {
                if self.pending_space.is_none() {
                    self.pending_space = Some((at, inline));
                }
            } else {
                if let Some((space_at, space_style)) = self.pending_space.take()
                    && !self.text.is_empty()
                    && !self.text.ends_with('\n')
                {
                    self.push(' ', space_at, space_style);
                }
                self.push(c, at, inline);
            }
        }
    }

    fn push(&mut self, c: char, source: usize, style: InlineStyle) {
        let start = self.text.len();
        self.text.push(c);
        self.source.push(source);
        match self.spans.last_mut() {
            Some(span) if span.style == style && span.range.end == start => span.range.end = self.text.len(),
            _ => self.spans.push(Span {
                range: start..self.text.len(),
                style,
            }),
        }
    }

    /// The collapsed text, or `None` when nothing but whitespace was there. `end` is where the
    /// source ends.
    #[allow(clippy::type_complexity)]
    fn finish(mut self, end: usize) -> Option<(String, Vec<Span>, Vec<usize>)> {
        // A trailing hard break adds no line of its own.
        while self.text.ends_with('\n') && !self.text.trim().is_empty() {
            let len = self.text.len() - 1;
            self.text.truncate(len);
            self.source.pop();
            if let Some(span) = self.spans.last_mut() {
                span.range.end = len;
                if span.range.is_empty() {
                    self.spans.pop();
                }
            }
        }
        if self.text.trim().is_empty() {
            return None;
        }
        self.source.push(end);
        Some((self.text, self.spans, self.source))
    }

    /// An anonymous text block of `container`'s inline content.
    fn finish_anonymous(
        self,
        container: roxmltree::Node<'_, '_>,
        path: &[u32],
        style: &ComputedStyle,
    ) -> Option<Block> {
        let end = self.offset;
        let (text, spans, source) = self.finish(end)?;
        Some(Block::Text(TextBlock {
            tag: container.tag_name().name().to_owned(),
            anonymous: true,
            path: Arc::from(path),
            style: ComputedStyle {
                margin: [0.0; 4],
                ..style.clone()
            },
            text,
            spans,
            source,
        }))
    }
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
    /// style differs from the block's: the form the `block_tree__*` snapshots review.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn block(f: &mut fmt::Formatter<'_>, b: &Block, depth: usize) -> fmt::Result {
            let pad = "  ".repeat(depth);
            match b {
                Block::Container(c) => {
                    writeln!(f, "{pad}container <{}> {} · {}", c.tag, path_str(&c.path), c.style)?;
                    for child in &c.children {
                        block(f, child, depth + 1)?;
                    }
                }
                Block::Text(t) => {
                    let anon = if t.anonymous { " (anonymous)" } else { "" };
                    writeln!(f, "{pad}text <{}>{anon} {} · {}", t.tag, path_str(&t.path), t.style)?;
                    writeln!(f, "{pad}  {}", quoted(&t.text, 80))?;
                    let base = InlineStyle::of(&t.style);
                    for span in t.spans.iter().filter(|s| s.style != base) {
                        let s = span.style;
                        let italic = if s.italic { " italic" } else { "" };
                        writeln!(
                            f,
                            "{pad}  · {:.1}pt w{}{italic} {}",
                            s.font_size,
                            s.font_weight,
                            quoted(&t.text[span.range.clone()], 40)
                        )?;
                    }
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
