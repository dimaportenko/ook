//! [`Chapter`]: a content document's pages, and the mapping between its pages and text anchors
//! (ADR-0003, #13).
//!
//! Both directions go through one coordinate: a char offset into `<body>`'s descendant source
//! text. An element's text starts at a fixed offset there, so an anchor `path:offset` is the
//! offset `start(path) + offset`, and every line's segment covers a range of it. The lines'
//! ranges run in reading order and never overlap, so `page_of` is a binary search.

use std::collections::HashMap;
use std::ops::Range;

use ook_core::TextAnchor;

use crate::page::Page;

/// A laid-out content document: its pages in reading order, and what it takes to find the page
/// a text anchor is on.
#[derive(Clone, Debug)]
pub struct Chapter {
    pages: Vec<Page>,
    /// Every element in `<body>` (and `<body>` itself, the empty path): its range in the body's
    /// source text.
    elements: HashMap<Vec<u32>, Range<usize>>,
    /// Every line in reading order: where its source ends in the body's text, and its page.
    lines: Vec<(usize, usize)>,
}

impl Chapter {
    /// Indexes `pages`, laid out from `body`. Panics if a segment names an element `body`
    /// doesn't have.
    pub(crate) fn new(pages: Vec<Page>, body: roxmltree::Node<'_, '_>) -> Chapter {
        let mut elements = HashMap::new();
        let end = index(body, &mut Vec::new(), 0, &mut elements);
        elements.insert(Vec::new(), 0..end);
        let lines = pages
            .iter()
            .enumerate()
            .flat_map(|(i, page)| page.segments.iter().map(move |s| (i, s)))
            .map(|(i, s)| (elements[&*s.path].start + s.source.end, i))
            .collect();
        Chapter { pages, elements, lines }
    }

    /// The pages, in reading order. There's always at least one.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// The text anchor of page `page`'s first char: what a turn or opening the chapter stores
    /// as the reading position. Panics if there's no such page.
    pub fn anchor_of(&self, page: usize) -> TextAnchor {
        match self.pages[page].segments.first() {
            Some(s) => TextAnchor {
                path: s.path.to_vec(),
                offset: s.source.start,
            },
            // Only a chapter with no text has a page without lines.
            None => TextAnchor::default(),
        }
    }

    /// The page holding `anchor`'s char (#13). An anchor in content that isn't rendered (hidden
    /// text, collapsed whitespace between blocks, a dropped image) goes to the next rendered
    /// char, and one past the end of the chapter's text to the last page. A path the content
    /// document doesn't have goes to the chapter start, with a warning: it never blocks.
    pub fn page_of(&self, anchor: &TextAnchor) -> usize {
        let Some(element) = self.elements.get(anchor.path.as_slice()) else {
            log::warn!("text anchor {anchor} names no element of this chapter: opening at its start");
            return 0;
        };
        let at = element.start + anchor.offset.min(element.len());
        // The first line whose source reaches past `at`: the one holding it, or the next.
        let line = self.lines.partition_point(|&(end, _)| end <= at);
        self.lines.get(line).map_or(self.pages.len() - 1, |&(_, page)| page)
    }
}

/// Records the range of every element under `node` (at `path`), whose text starts at `at` in
/// the body's text, and returns where `node`'s text ends. Counts text nodes only, as the block
/// builder does.
fn index(
    node: roxmltree::Node<'_, '_>,
    path: &mut Vec<u32>,
    mut at: usize,
    out: &mut HashMap<Vec<u32>, Range<usize>>,
) -> usize {
    let mut element = 0;
    for child in node.children() {
        if child.is_text() {
            at += child.text().map_or(0, |t| t.chars().count());
        } else if child.is_element() {
            path.push(element);
            let end = index(child, path, at, out);
            out.insert(path.clone(), at..end);
            path.pop();
            at = end;
            element += 1;
        }
    }
    at
}
