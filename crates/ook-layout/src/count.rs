//! A book's **page count** (#360, ADR-0008): every spine item laid out under one [`LayoutKey`],
//! keeping only how many pages each has. The book view's counter runs it on a thread of its own,
//! with an engine of its own; the layout is deterministic, so its counts are the pages the strip
//! turns through under the same key (`a_count_equals_the_laid_out_chapters`).

use ook_core::Publication;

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

/// Counts every spine item's pages under `key`, in spine order, with `engine` (the book's fonts
/// registered): each one styled ([`ReaderEngine::style_or_failed`]), restyled under the key, and
/// dropped once counted, so only one chapter is held at a time (#359 §1). `linear="no"` items
/// count, as the strip turns through them; one that fails to parse counts as the page saying so;
/// one that can't be read is an empty document, as the worker reads it.
///
/// `go_on` is asked before each spine item (its index): `false` stops the count, which returns
/// `None`. A new key or a closed book cancels a count between chapters this way.
pub fn count_pages(
    engine: &mut ReaderEngine,
    book: &StylesheetCache<Publication>,
    key: &LayoutKey,
    mut go_on: impl FnMut(usize) -> bool,
) -> Option<Vec<u32>> {
    let mut counts = Vec::with_capacity(book.spine().len());
    for (spine_index, href) in book.spine().iter().enumerate() {
        if !go_on(spine_index) {
            return None;
        }
        let bytes = book.content_document(spine_index).unwrap_or_default();
        let document = ContentDocument { href, bytes: &bytes };
        let mut styled = engine.style_or_failed(document, book);
        // An empty document is still one page (`typeset`'s last page always goes in).
        counts.push(engine.restyle(&mut styled, &key.typography, key.viewport).pages().len() as u32);
    }
    Some(counts)
}
