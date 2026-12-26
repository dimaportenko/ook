//! Reading a book's SVG with usvg and drawing it, on a stack that's deep enough (#427). usvg and
//! resvg recurse into an SVG's elements and from an element into what it refers to (a pattern
//! filled with a pattern), with no limit on the second. An overflow closes the app, and for a cover
//! it would at every launch, since the library decodes its covers then.
//!
//! [`Shape::stack`] is an upper bound of the stack that takes. It doesn't follow a reference, read
//! a style or compare an id: it only counts elements by name, and has usvg itself prove how deep
//! its tree is, `<use>` expanded, by reading it with that as the limit (`Options::max_depth`).
//!
//! Why it holds: usvg goes from one element down to its children, or into a **resource** (a clip
//! path, mask, pattern, filter or marker, or what an `feImage` names).
//!
//! - A pattern is converted once, from what was converted before it, so it can't be inside itself:
//!   any one way down enters each pattern at most once. What's in it may be another pattern's (by
//!   `href`), and many may share it, so each counts as deep as the deepest.
//! - From one pattern to the next, each step is a reference written in the file, and usvg cuts those
//!   that run in a circle: each mask, marker and `feImage` is entered at most once **for each
//!   pattern**. `context-fill` is why not just once: it leads from a mask or a marker into a
//!   pattern that nothing in it names, and from there to the same mask again. Whether a file says
//!   `context-fill` isn't asked: there are too many ways to write it.
//! - In a clip path usvg ignores paint, masks, filters and markers, so only clip paths follow one:
//!   they end a way down, and each is entered at most once. A filter ends one too, unless it goes on
//!   by an `feImage`, which is counted with the filter it's in.
//!
//! **This holds only with usvg's `text` feature off.** With it on, a `text-decoration` takes its
//! paint from an ancestor, which usvg's search for circles doesn't look at. Before `text` is turned
//! on (#402), the bound has to be proved again.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use ook_core::stack;
use resvg::usvg::{self, roxmltree};
use roxmltree::{Document, Node};

/// Stack for each level of elements: at most 3.4 KB measured, 57 % of it (nested `<svg>`s in `dist`;
/// 2.6 KB in debug and `release`).
const LEVEL: usize = 6 << 10;
/// Stack for entering a resource: at most 4 KB measured (a pattern), over its content's levels.
const RESOURCE: usize = 8 << 10;
/// Stack for each part of a selector: at most 192 bytes measured.
const SELECTOR: usize = 512;
/// Stack an SVG takes that doesn't nest: at most 14 KB measured.
const BASE: usize = 48 << 10;
/// An SVG that needs no more than this is read on the thread that asks: a quarter of its 2 MB. An
/// inline one is read from inside the chapter's own walk, which takes up to 400 KB.
const HERE: usize = 512 << 10;
/// Room for the SVGs inside one, as `data:` images, one inside another: for some hundreds.
const NESTED: usize = 64 << 20;
/// The deepest usvg reads (its default): deeper, and it gives an error.
const USVG_DEPTH: usize = usvg::DEFAULT_MAX_DEPTH as usize;

/// Reads the SVG in `bytes` and gives it to `draw`, both on a stack as deep as they need. The tree
/// is dropped there too: nothing `draw` returns may hold on to it.
pub(crate) fn with_svg<T: Send>(bytes: &[u8], draw: impl FnOnce(&usvg::Tree) -> T + Send) -> Result<T, String> {
    let doc = parse(bytes)?;
    let shape = Shape::of(&doc);
    let nested = if shape.data { NESTED } else { 0 };
    let mut draw = Some(draw);
    for depth in shape.depths() {
        let need = shape.stack(depth).saturating_add(nested);
        if need > stack::MAX {
            break;
        }
        let mut run = || {
            let left = Arc::new(AtomicUsize::new(nested));
            let tree = usvg::Tree::from_xmltree(&doc, &options(depth, left));
            tree.map(|tree| (draw.take().expect("drawn once"))(&tree))
        };
        let drawn = if need <= HERE {
            run()
        } else {
            stack::on(need, run).map_err(|e| format!("no stack for it: {e}"))?
        };
        match drawn {
            Err(e) if too_deep(&e) && depth < USVG_DEPTH => {}
            drawn => return drawn.map_err(|e| e.to_string()),
        }
    }
    Err("it may nest too deeply to be read".into())
}

fn parse(bytes: &[u8]) -> Result<Document<'_>, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|e| e.to_string())
}

/// Whether usvg's tree went deeper than the limit it was given.
fn too_deep(e: &usvg::Error) -> bool {
    matches!(e, usvg::Error::ParsingFailed(roxmltree::Error::NodesLimitReached))
}

/// How usvg reads a book's SVG, which is untrusted: an `href` that isn't a `data:` URL names
/// nothing. usvg's default opens it as a path on the device. `data:` images still resolve (only
/// SVG ones are painted: no `raster-images`), and an SVG among them takes the same options.
///
/// usvg reads an SVG inside another in the middle of converting the outer one, and its tree is
/// drawn and dropped as part of the outer's: `left` is the stack there still is for it.
fn options(max_depth: usize, left: Arc<AtomicUsize>) -> usvg::Options<'static> {
    let other = usvg::ImageHrefResolver::default_data_resolver();
    usvg::Options {
        max_depth: max_depth as u32,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(move |mime, data: Arc<Vec<u8>>, options| {
                // What usvg's own resolver would read as an SVG.
                let svg = mime == "image/svg+xml" || (mime == "text/plain" && image::guess_format(&data).is_err());
                if !svg {
                    return other(mime, data, options);
                }
                nested_svg(&data, &left)
                    .inspect_err(|e| log::warn!("an SVG inside an SVG can't be read: {e}"))
                    .map(usvg::ImageKind::SVG)
                    .ok()
            }),
        },
        ..usvg::Options::default()
    }
}

/// An SVG inside another, read on the outer one's stack, out of what is `left` of it.
fn nested_svg(bytes: &[u8], left: &Arc<AtomicUsize>) -> Result<usvg::Tree, String> {
    let doc = parse(bytes)?;
    let shape = Shape::of(&doc);
    let before = left.load(Relaxed);
    for depth in shape.depths() {
        let Some(rest) = before.checked_sub(shape.stack(depth)) else {
            break;
        };
        // For those inside it. The next one beside it has all of `before` again.
        left.store(rest, Relaxed);
        let tree = usvg::Tree::from_xmltree(&doc, &options(depth, left.clone()));
        left.store(before, Relaxed);
        match tree {
            Err(e) if too_deep(&e) && depth < USVG_DEPTH => {}
            tree => return tree.map_err(|e| e.to_string()),
        }
    }
    Err("no stack left for it".into())
}

/// How deep a resource is, and how deep its own elements go below it, or `None` when a `<use>` in it
/// may bring in others.
type Resource = (usize, Option<usize>);

/// What bounds how deeply usvg and resvg recurse into an SVG.
struct Shape {
    /// How deeply its elements nest.
    depth: usize,
    /// How deeply the elements in a `<text>` go below it.
    text: usize,
    /// Each clip path and filter.
    once: Vec<Resource>,
    /// Each mask and marker.
    again: Vec<Resource>,
    patterns: Vec<Resource>,
    fe_images: usize,
    /// Whether it may hold a `data:` image.
    data: bool,
    /// The most parts a selector can have that are matched one inside another.
    selector: usize,
}

impl Shape {
    fn of(doc: &Document<'_>) -> Shape {
        let nodes: Vec<Node<'_, '_>> = doc.descendants().collect();
        let mut depths = vec![0usize; nodes.len()];
        // How deep the elements below each go, and whether one is a `<use>`. Names are compared
        // without their namespace, so nothing is missed.
        let mut below = vec![(0usize, false); nodes.len()];
        let index = |node: Node<'_, '_>| node.id().get_usize();
        for node in &nodes {
            let above = node.parent().map_or(0, |p| depths[index(p)]);
            depths[index(*node)] = above + usize::from(node.is_element());
        }
        let mut css = 0;
        for node in nodes.iter().rev().filter(|n| n.is_element()) {
            let (height, uses) = below[index(*node)];
            let name = node.tag_name().name();
            if name == "style" {
                css += node.children().filter_map(|c| c.text()).map(str::len).sum::<usize>();
            }
            if let Some(parent) = node.parent() {
                let parent = &mut below[index(parent)];
                *parent = (parent.0.max(height + 1), parent.1 || uses || name == "use");
            }
        }
        let named = |name: &str| nodes.iter().filter(|n| n.tag_name().name() == name).count();
        let says = |what: &str| {
            let mut values = nodes.iter().flat_map(|n| n.attributes()).map(|a| a.value());
            values.any(|v| v.contains(what))
                || nodes
                    .iter()
                    .any(|n| n.is_text() && n.text().unwrap_or("").contains(what))
        };
        let resources = |names: &[&str]| -> Vec<Resource> {
            let named = nodes.iter().filter(|n| names.contains(&n.tag_name().name()));
            named
                .map(|n| {
                    let (height, uses) = below[index(*n)];
                    (depths[index(*n)], (!uses).then_some(height))
                })
                .collect()
        };
        Shape {
            depth: depths.iter().copied().max().unwrap_or(0),
            text: (nodes.iter().filter(|n| n.tag_name().name() == "text"))
                .map(|n| below[index(*n)].0)
                .max()
                .unwrap_or(0),
            once: resources(&["clipPath", "filter"]),
            again: resources(&["mask", "marker"]),
            patterns: resources(&["pattern"]),
            fe_images: named("feImage"),
            data: says("data:"),
            selector: (css / 2).min(nodes.len()),
        }
    }

    /// The limits to have usvg read it with, one after another until one is enough: as deep as it
    /// is written, with a `<use>` or two (each adds two levels and what it names), and usvg's own.
    fn depths(&self) -> Vec<usize> {
        let mut depths = [self.depth + 2, 2 * self.depth + 16, USVG_DEPTH]
            .map(|depth| depth.min(USVG_DEPTH))
            .to_vec();
        depths.dedup();
        depths
    }

    /// The most stack that reading it, drawing it and dropping it can take, when usvg's tree is no
    /// more than `max_depth` deep. usvg doesn't count the elements in a `<text>` there, so they're
    /// counted besides.
    fn stack(&self, max_depth: usize) -> usize {
        let whole = max_depth + 1 + self.text;
        let levels = |n: usize| n.saturating_mul(LEVEL);
        let entered = |&(at, below): &Resource| RESOURCE + levels(below.unwrap_or(whole.saturating_sub(at)));
        let all = |resources: &[Resource]| resources.iter().map(entered).fold(0, usize::saturating_add);
        let deepest = self.patterns.iter().map(entered).max().unwrap_or(0);
        let fe_images = self.fe_images.saturating_mul(2 * RESOURCE + levels(whole));
        let again = all(&self.again).saturating_add(fe_images);
        levels(whole)
            .saturating_add(all(&self.once))
            .saturating_add(deepest.saturating_mul(self.patterns.len()))
            .saturating_add(again.saturating_mul(self.patterns.len() + 1))
            .saturating_add(self.selector.saturating_mul(SELECTOR))
            .saturating_add(BASE)
    }
}
