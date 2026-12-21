//! [`Chapter`]: a content document's pages, and the mapping between its pages and text anchors
//! (ADR-0003, #13).
//!
//! Both directions go through one coordinate: a char offset into `<body>`'s descendant source
//! text. An element's text starts at a fixed offset there, so an anchor `path:offset` is the
//! offset `start(path) + offset`, and every line's segment covers a range of it. The lines'
//! ranges run in reading order and never overlap, so `page_of` is a binary search.
//!
//! An image has no text (#182): a page that starts with a **replaced block** anchors to
//! `path:0` of its element, and `page_of` an image's path is the page it's on.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use ook_core::TextAnchor;

use crate::hyphenate::declared_tag;
use crate::page::Page;

/// The tag `element` declares, if it isn't blank (a blank `xml:lang=""` is "unknown": it names
/// nothing to read in).
fn declared_language<'a>(element: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    declared_tag(element).map(str::trim).filter(|t| !t.is_empty())
}

/// A laid-out content document: its pages in reading order, and what it takes to find the page
/// a text anchor is on.
#[derive(Clone, Debug)]
pub struct Chapter {
    pages: Vec<Page>,
    /// Its content document's elements and ids: the same for every layout of it, so a restyle
    /// shares them (#204).
    index: Arc<Index>,
    /// Every line in reading order: where its source ends in the body's text, and its page. A
    /// replaced block is here too, where its element starts, so an anchor in text that isn't
    /// rendered just before it goes to it.
    lines: Vec<(usize, usize)>,
    /// The page each image is on, by its element's path (#182).
    images: HashMap<Vec<u32>, usize>,
    /// Each text block's heading level, by its index ([`Segment::block`](crate::Segment)).
    headings: Arc<[Option<u32>]>,
}

impl Chapter {
    /// Indexes `pages`, laid out from the `<body>` `index` was made of, whose text blocks have
    /// the heading levels `headings`. Panics if a segment names an element `index` doesn't have.
    pub(crate) fn new(pages: Vec<Page>, index: Arc<Index>, headings: Arc<[Option<u32>]>) -> Chapter {
        let elements = &index.elements;
        let mut lines: Vec<(usize, usize)> = pages
            .iter()
            .enumerate()
            .flat_map(|(i, page)| page.segments.iter().map(move |s| (i, s)))
            .map(|(i, s)| (elements[&*s.path].start + s.source.end, i))
            .collect();
        let mut images = HashMap::new();
        for (i, page) in pages.iter().enumerate() {
            for image in &page.images {
                images.entry(image.path.to_vec()).or_insert(i);
                if image.block {
                    lines.push((elements[&*image.path].start, i));
                }
            }
        }
        // In reading order: by place in the source, then by page (an image's element can start
        // where the text before it ends).
        lines.sort_unstable();
        Chapter {
            pages,
            index,
            lines,
            images,
            headings,
        }
    }

    /// The chapter's language spans (slice 16, #387), outer before inner: the body's own language
    /// first, then each element whose declared language differs from its parent's.
    pub fn language_spans(&self) -> &[LanguageSpan] {
        &self.index.languages
    }

    /// The tags of the spans that hold the whole of `from..to` (a selection's two anchors, `to`
    /// exclusive), innermost first: the passage's language, then outward. A path the content
    /// document doesn't have gives none.
    pub fn languages_of(&self, from: &TextAnchor, to: &TextAnchor) -> Vec<&str> {
        let elements = &self.index.elements;
        let at = |a: &TextAnchor| elements.get(a.path.as_slice()).map(|e| e.start + a.offset.min(e.len()));
        let (Some(start), Some(end)) = (at(from), at(to)) else {
            return Vec::new();
        };
        (self.index.languages.iter().rev())
            .filter(|s| s.range.start <= start && end <= s.range.end)
            .map(|s| s.tag.as_str())
            .collect()
    }

    /// The heading level of text block `block` ([`Segment::block`](crate::Segment)), from the
    /// same parse and cascade as the pages (#174): 1 for an `h1` up to 6 for an `h6`, `None` for
    /// any other block or an index past the last.
    pub fn heading_level(&self, block: usize) -> Option<u32> {
        self.headings.get(block).copied().flatten()
    }

    /// The text anchor a fragment `#id` names (#13): `path:0` of the element in `<body>` whose
    /// `id` attribute is `id`, so its page is [`page_of`](Chapter::page_of) that anchor. An
    /// element with no rendered text of its own (an empty `<a id>`, hidden content) goes forward
    /// to the next rendered char, by `page_of`'s rule. `None` when no element has that id: see
    /// [`landing`](Chapter::landing) for the fallback.
    pub fn fragment_anchor(&self, id: &str) -> Option<TextAnchor> {
        self.index.ids.get(id).map(|path| TextAnchor {
            path: path.clone(),
            offset: 0,
        })
    }

    /// Where a jump to this content document, `#fragment` or not, lands: the fragment's anchor,
    /// else the document start (`TextAnchor::default()`). A fragment the document doesn't have
    /// lands on the start too, with a warning (#17): a sloppy ToC or link still gets close. The
    /// chapter doesn't know its href, so the caller logs which document it was.
    pub fn landing(&self, fragment: Option<&str>) -> TextAnchor {
        let Some(id) = fragment else {
            return TextAnchor::default();
        };
        self.fragment_anchor(id).unwrap_or_else(|| {
            log::warn!("fragment #{id} names no element of this chapter: landing at its start");
            TextAnchor::default()
        })
    }

    /// The page a jump to this content document lands on (#374 §1): page 0 with no fragment, else
    /// the [`page_of`](Chapter::page_of) its [`fragment_anchor`](Chapter::fragment_anchor), and
    /// page 0 for a fragment the document doesn't have (#17). The one rule for both the
    /// navigator's ToC jump (`ook-ui`'s `book::resolve`) and the counter's ToC pages, so the
    /// number a ToC entry shows is where a tap on it lands. It doesn't log: the landing does, once,
    /// where the spine item is known (`Book::go`); the counter would log on every count.
    pub fn target_page(&self, fragment: Option<&str>) -> usize {
        fragment
            .and_then(|id| self.fragment_anchor(id))
            .map_or(0, |anchor| self.page_of(&anchor))
    }

    /// The pages, in reading order. There's always at least one.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// The chapter's **missing glyphs** (#185): each char no face has, with how many times its
    /// pages draw the placeholder for it, in code point order.
    pub fn missing_glyphs(&self) -> BTreeMap<char, usize> {
        let mut counts = BTreeMap::new();
        for &c in self.pages.iter().flat_map(|p| &p.missing) {
            *counts.entry(c).or_default() += 1;
        }
        counts
    }

    /// The text anchor of page `page`'s first char, or `path:0` of the replaced block it starts
    /// with (#182): what a turn or opening the chapter stores as the reading position. Panics if
    /// there's no such page.
    pub fn anchor_of(&self, page: usize) -> TextAnchor {
        let page = &self.pages[page];
        // A page whose first content is an image anchors to its element (#182): a replaced block
        // above the page's first line with text, or an image on a line of its own above it (its
        // line has an empty source range, so it names no char: the next page's first char would
        // claim it). A page with no line of text anchors to its first image. An image below the
        // first text line never does: a blank `<br>` line above the text doesn't count (ADR-0003).
        let first_text_top = page.segments.iter().find(|s| !s.text.is_empty()).map(|s| {
            let first = page.text[..s.text.start].chars().count();
            page.rects[first][1]
        });
        let first_image = page
            .images
            .iter()
            .find(|i| first_text_top.is_none_or(|top| i.rect[1] + i.rect[3] <= top + 0.01));
        if let Some(image) = first_image {
            return TextAnchor {
                path: image.path.to_vec(),
                offset: 0,
            };
        }
        match page.segments.first() {
            Some(s) => TextAnchor {
                path: s.path.to_vec(),
                offset: s.source.start,
            },
            // Only a chapter with no text or images has a page with neither.
            None => TextAnchor::default(),
        }
    }

    /// The line holding `anchor`'s char, as its page and its index in that page's
    /// [`Page::segments`] (#230): resolved as [`Chapter::page_of`] resolves it, so an anchor in an
    /// element with no text of its own (an empty `<a id>` before a note's text) goes to the next
    /// line. `None` for a path the content document doesn't have, or an anchor past the
    /// chapter's last text.
    pub fn line_of(&self, anchor: &TextAnchor) -> Option<(usize, usize)> {
        let elements = &self.index.elements;
        let element = elements.get(anchor.path.as_slice())?;
        let at = element.start + anchor.offset.min(element.len());
        self.pages.iter().enumerate().find_map(|(p, page)| {
            (page.segments.iter())
                .position(|s| elements[&*s.path].start + s.source.end > at)
                .map(|k| (p, k))
        })
    }

    /// The page holding `anchor`'s char (#13), or the image its path names (#182). An anchor in
    /// content that isn't rendered (hidden text, collapsed whitespace between blocks, an image
    /// with no file) goes to the next rendered char or replaced block, and one past the end of
    /// the chapter's text to the last page. A path the content
    /// document doesn't have goes to the chapter start, with a warning: it never blocks.
    pub fn page_of(&self, anchor: &TextAnchor) -> usize {
        if let Some(&page) = self.images.get(anchor.path.as_slice()) {
            return page;
        }
        let Some(element) = self.index.elements.get(anchor.path.as_slice()) else {
            log::warn!("text anchor {anchor} names no element of this chapter: opening at its start");
            return 0;
        };
        let at = element.start + anchor.offset.min(element.len());
        // The first line whose source reaches past `at`: the one holding it, or the next.
        let line = self.lines.partition_point(|&(end, _)| end <= at);
        self.lines.get(line).map_or(self.pages.len() - 1, |&(_, page)| page)
    }
}

/// A stretch of a chapter's text in one declared language (slice 16, #387): the source range of an
/// element whose `xml:lang` (else `lang`) differs from its parent's, and the tag it declares. The
/// chapter's own language (the `<html>`'s or `<body>`'s, inherited by the body) is a span of the
/// whole body. Kept in memory with the chapter; nothing is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageSpan {
    /// Where the element's text is in `<body>`'s source text, in chars (the coordinate of
    /// [`TextAnchor`]s: an element's start plus the offset in it).
    pub range: Range<usize>,
    /// The tag as written (`fr`, `la`, `x-local`): never checked, so it may be malformed.
    pub tag: String,
}

/// What one walk of `<body>` gathers: every element's range in the body's text, the path of
/// every `id`, and its language spans.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// Every element in `<body>` (and `<body>` itself, the empty path): its range in the body's
    /// source text.
    elements: HashMap<Vec<u32>, Range<usize>>,
    /// The path of every element in `<body>` with an `id` attribute, by that id. A duplicated
    /// id names its first element in document order.
    ids: HashMap<String, Vec<u32>>,
    /// The language spans, outer before inner (the order a walk meets them).
    languages: Vec<LanguageSpan>,
}

impl Index {
    /// Indexes `<body>`: itself (the empty path, and its own id first) and everything under it.
    pub(crate) fn of(body: roxmltree::Node<'_, '_>) -> Index {
        let mut index = Index::default();
        if let Some(id) = body.attribute("id") {
            index.ids.insert(id.to_owned(), Vec::new());
        }
        // The languages the body is in, outermost first: each one `<html>` and `<body>` declare,
        // a repeat of the one outside it dropped. Each is a span of the whole body, so a passage
        // goes outward through `<html>`'s when `<body>`'s differs.
        let mut roots: Vec<&str> = Vec::new();
        let declared = body
            .ancestors()
            .filter(|n| n.is_element())
            .filter_map(declared_language);
        for tag in declared.collect::<Vec<_>>().into_iter().rev() {
            if roots.last() != Some(&tag) {
                roots.push(tag);
            }
        }
        let end = index.walk(body, &mut Vec::new(), 0, roots.last().copied());
        index.elements.insert(Vec::new(), 0..end);
        for (i, tag) in roots.into_iter().enumerate() {
            index.languages.insert(
                i,
                LanguageSpan {
                    range: 0..end,
                    tag: tag.to_owned(),
                },
            );
        }
        index
    }

    /// Records every element under `node` (at `path`), whose text starts at `at` in the body's
    /// text, and returns where `node`'s text ends. Counts text nodes only, as the block builder
    /// does.
    /// `language` is the tag `node` is in (its own, or inherited): a child that declares another
    /// starts a [`LanguageSpan`].
    fn walk(
        &mut self,
        node: roxmltree::Node<'_, '_>,
        path: &mut Vec<u32>,
        mut at: usize,
        language: Option<&str>,
    ) -> usize {
        let mut element = 0;
        for child in node.children() {
            if child.is_text() {
                at += child.text().map_or(0, |t| t.chars().count());
            } else if child.is_element() {
                path.push(element);
                if let Some(id) = child.attribute("id") {
                    self.ids.entry(id.to_owned()).or_insert_with(|| path.clone());
                }
                let own = declared_language(child).filter(|tag| Some(*tag) != language);
                let span = own.map(|tag| {
                    self.languages.push(LanguageSpan {
                        range: at..at,
                        tag: tag.to_owned(),
                    });
                    self.languages.len() - 1
                });
                let end = self.walk(child, path, at, own.or(language));
                if let Some(span) = span {
                    self.languages[span].range.end = end;
                }
                self.elements.insert(path.clone(), at..end);
                path.pop();
                at = end;
                element += 1;
            }
        }
        at
    }
}
