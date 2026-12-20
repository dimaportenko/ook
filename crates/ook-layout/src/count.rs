//! A book's **page count** (#360, ADR-0008): every spine item laid out under one [`LayoutKey`],
//! keeping only how many pages each has. The book view's counter runs it on a thread of its own,
//! with an engine of its own; the layout is deterministic, so its counts are the pages the strip
//! turns through under the same key (`a_count_equals_the_laid_out_chapters`).

use ook_core::{LinkTarget, Publication};

use crate::{ContentDocument, LayoutKey, ReaderEngine, ResourceResolver, StyledDocument, StylesheetCache};

impl ReaderEngine {
    /// [`ReaderEngine::style`], or for a content document that fails to parse, the one page saying
    /// so (logged), which the strip shows in its place, so turns pass over it. The book view's
    /// layout worker and its counter both style a chapter this way, so they count it alike.
    pub fn style_or_failed(
        &mut self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
    ) -> StyledDocument {
        self.style(document, resources).unwrap_or_else(|e| {
            log::warn!("{}: {e}: showing a page saying so", document.href);
            let page = failed_page(&e.to_string());
            let failed = ContentDocument {
                href: document.href,
                bytes: page.as_bytes(),
            };
            self.style(failed, resources).expect("the failed-chapter page parses")
        })
    }
}

/// The content document shown in place of one that fails to parse.
fn failed_page(error: &str) -> String {
    let escaped = error.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>This chapter couldn't be shown.</p><p>{escaped}</p></body></html>"#
    )
}

/// A book's **page count** under one layout key (#360, #375): each spine item's pages, in spine
/// order, and the page within its chapter (0-based) each ToC entry lands on, in entry order. Kept
/// in memory only; book-wide numbers are derived from it (`ook_core::BookPage`,
/// `ook_core::toc_pages`), never stored (ADR-0003, ADR-0008).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub pages: Vec<u32>,
    pub toc: Vec<u32>,
}

/// Counts every spine item's pages under `key`, in spine order, with `engine` (the book's fonts
/// registered): each one styled ([`ReaderEngine::style_or_failed`]), restyled under the key, and
/// dropped once counted, so only one chapter is held at a time (#359 §1). `linear="no"` items
/// count, as the strip turns through them; one that fails to parse counts as the page saying so;
/// one that can't be read is an empty document, as the worker reads it.
///
/// Before each chapter is dropped, every entry of `toc` (the ToC's targets, in entry order) naming
/// it gets its page there, by the navigator's own rule ([`Chapter::target_page`](crate::Chapter::target_page)).
/// An entry naming no spine item (none do: `ook_core` drops them) stays at 0.
///
/// `go_on` is asked before each spine item (its index): `false` stops the count, which returns
/// `None`. A new key or a closed book cancels a count between chapters this way.
pub fn count_pages(
    engine: &mut ReaderEngine,
    book: &StylesheetCache<Publication>,
    key: &LayoutKey,
    toc: &[LinkTarget],
    mut go_on: impl FnMut(usize) -> bool,
) -> Option<Count> {
    let mut count = Count {
        pages: Vec::with_capacity(book.spine().len()),
        toc: vec![0; toc.len()],
    };
    for (spine_index, href) in book.spine().iter().enumerate() {
        if !go_on(spine_index) {
            return None;
        }
        let bytes = book.content_document(spine_index).unwrap_or_default();
        let document = ContentDocument { href, bytes: &bytes };
        let mut styled = engine.style_or_failed(document, book);
        let chapter = engine.restyle(&mut styled, &key.typography, key.viewport);
        // An empty document is still one page (`typeset`'s last page always goes in).
        count.pages.push(chapter.pages().len() as u32);
        for (page, target) in count.toc.iter_mut().zip(toc) {
            if target.spine_index == spine_index {
                *page = chapter.target_page(target.fragment.as_deref()) as u32;
            }
        }
    }
    Some(count)
}
