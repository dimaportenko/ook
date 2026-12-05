//! What the reader shows about where you are, independent of any UI.

use crate::toc::{self, TocEntry};

/// The "N of M" label for `page` (0-based) of `count` pages. Until the chapter is laid out
/// (`count` is 0) it's an ellipsis, never "1 of 0".
pub fn page_label(page: usize, count: usize) -> String {
    match count {
        0 => "…".to_string(),
        count => format!("{} of {}", page + 1, count),
    }
}

/// The label for the chapter at `spine_index` (0-based) of `spine_count`: its ToC label (see
/// [`toc::label_for_spine`]), else "Chapter N of M".
pub fn chapter_label(entries: &[TocEntry], spine_index: usize, spine_count: usize) -> String {
    match toc::label_for_spine(entries, spine_index) {
        Some(label) => label.to_string(),
        None => format!("Chapter {} of {}", spine_index + 1, spine_count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from ook-reader's `ui/reader.rs`.
    #[test]
    fn the_page_label_waits_for_a_real_count() {
        assert_eq!(page_label(0, 0), "…");
        assert_eq!(page_label(3, 0), "…");

        assert_eq!(page_label(0, 12), "1 of 12");
        assert_eq!(page_label(11, 12), "12 of 12");
    }

    // Ported from ook-reader's `ui/reader.rs`.
    #[test]
    fn the_chapter_label_prefers_the_toc_entry_over_the_ordinal() {
        let book = crate::Publication::open(ook_testkit::fixture("pg1661.epub")).expect("open fixture book");
        let entries = book.toc();
        let count = book.spine().len();

        assert_eq!(chapter_label(entries, 2, count), "I. A SCANDAL IN BOHEMIA");

        assert_eq!(chapter_label(entries, 0, count), "Chapter 1 of 15");

        assert_eq!(chapter_label(&[], 2, 15), "Chapter 3 of 15");
    }
}
