//! What the reader shows about where you are, independent of any UI.

use crate::toc::{self, TocEntry};

/// Where a page is in the whole book once the book is counted (#360): its number, from 1, and the
/// book's **page count** under the layout key it was counted at. Always derived from the counts
/// and the spot, never stored (ADR-0003, ADR-0008).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookPage {
    pub number: usize,
    pub total: usize,
}

impl BookPage {
    /// Page `page` (0-based) of spine item `spine_index`, given every spine item's page count in
    /// spine order: `sum(counts[..spine_index]) + page + 1` of `sum(counts)`. `None` when the
    /// counts don't hold that page (another spine, or a chapter the count laid out shorter): a
    /// number that might be wrong is never shown.
    pub fn of(counts: &[u32], spine_index: usize, page: usize) -> Option<BookPage> {
        let here = *counts.get(spine_index)? as usize;
        if page >= here {
            return None;
        }
        let before: usize = counts[..spine_index].iter().map(|&c| c as usize).sum();
        let total = counts.iter().map(|&c| c as usize).sum();
        Some(BookPage {
            number: before + page + 1,
            total,
        })
    }
}

/// Each ToC entry's book-wide page once the book is counted (#374 §1): entry *i*'s page within
/// its chapter (`in_chapter[i]`, the counter's, by the navigator's own rule) as a [`BookPage`]
/// number, `sum(pages[..spine]) + in_chapter[i] + 1`. Derived each time, never stored (ADR-0003,
/// ADR-0008). `None` for an entry the counts don't hold (a page past its chapter, a spine item
/// past them, an entry with no page): a number that might be wrong is never shown.
///
/// One pass over `pages` for the pages before each spine item, so a long ToC (2,014 entries in the
/// corpus) costs no more than its length.
pub fn toc_pages(pages: &[u32], entries: &[TocEntry], in_chapter: &[u32]) -> Vec<Option<usize>> {
    let before: Vec<usize> = (pages.iter())
        .scan(0, |sum, &p| {
            let at = *sum;
            *sum += p as usize;
            Some(at)
        })
        .collect();
    entries
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let page = *in_chapter.get(i)? as usize;
            let spine = entry.target.spine_index;
            (page < *pages.get(spine)? as usize).then(|| before[spine] + page + 1)
        })
        .collect()
}

/// The folio under the page (#359 §2) for `page` (0-based) of a chapter of `count` pages, with the
/// book-wide page once it's counted, the short form on a page `narrow`er than 360 pt:
///
/// | | ≥ 360 pt | narrow |
/// |---|---|---|
/// | counted, 2+ left | `124 of 380 · 3 left in chapter` | `124 of 380 · 3 left` |
/// | counted, the chapter's last page | `124 of 380 · Last page in chapter` | `124 of 380 · Last page` |
/// | counted, a one-page chapter | `1 of 380` | `1 of 380` |
/// | counting | `3 left in chapter` / `Last page in chapter` / nothing | `3 left` / `Last page` / nothing |
/// | the chapter not laid out (`count` 0) | nothing | nothing |
///
/// "Left in chapter" counts the pages after this one in its content document. No thousands
/// separators (the view sets tabular figures).
pub fn folio(page: usize, count: usize, book: Option<BookPage>, narrow: bool) -> String {
    if count == 0 {
        return String::new();
    }
    let left = count.saturating_sub(page + 1);
    let chapter = match (count, left, narrow) {
        (1, ..) => None,
        (_, 0, false) => Some("Last page in chapter".to_string()),
        (_, 0, true) => Some("Last page".to_string()),
        (_, left, false) => Some(format!("{left} left in chapter")),
        (_, left, true) => Some(format!("{left} left")),
    };
    match (book, chapter) {
        (Some(book), Some(chapter)) => format!("{} of {} · {chapter}", book.number, book.total),
        (Some(book), None) => format!("{} of {}", book.number, book.total),
        (None, Some(chapter)) => chapter,
        (None, None) => String::new(),
    }
}

/// Where the page is, in words for a screen reader (#359 §2): `124 of 380` once the book is
/// counted, else `3 of 12 in this chapter`. The page's label is "Page " and this; a turn into
/// another chapter announces the chapter first (#220).
pub fn page_words(page: usize, count: usize, book: Option<BookPage>) -> String {
    match book {
        Some(book) => format!("{} of {}", book.number, book.total),
        None => format!("{} of {count} in this chapter", page + 1),
    }
}

/// The folio button's accessible label (#359 §6, #363): where the reader is, then what it does.
/// `Page 124 of 380. Show page scrubber`, or `… Hide page scrubber` while `shown`. While the book
/// is being counted the chapter's part stands in: `3 pages left in chapter. Show page scrubber`
/// (`1 page left in chapter`, `Last page in chapter`), and on a one-page chapter just the action.
pub fn folio_label(page: usize, count: usize, book: Option<BookPage>, shown: bool) -> String {
    let action = if shown {
        "Hide page scrubber"
    } else {
        "Show page scrubber"
    };
    let left = count.saturating_sub(page + 1);
    let place = match (book, count, left) {
        (Some(book), ..) => Some(format!("Page {} of {}", book.number, book.total)),
        (None, 0 | 1, _) => None,
        (None, _, 0) => Some("Last page in chapter".to_string()),
        (None, _, 1) => Some("1 page left in chapter".to_string()),
        (None, _, left) => Some(format!("{left} pages left in chapter")),
    };
    match place {
        Some(place) => format!("{place}. {action}"),
        None => action.to_string(),
    }
}

/// The scrubber's value for a screen reader (#359 §6, #363): `Page 124 of 380, The Red-Headed
/// League` once the book is counted, `The Red-Headed League, chapter 3 of 15` before. `label` is
/// the chapter's ToC label; a chapter the ToC doesn't name is "Chapter 3 of 15" (its own ordinal,
/// said once).
pub fn scrubber_words(book: Option<BookPage>, label: Option<&str>, spine_index: usize, spine_count: usize) -> String {
    let ordinal = format!("Chapter {} of {}", spine_index + 1, spine_count);
    match (book, label) {
        (Some(book), Some(label)) => format!("Page {} of {}, {label}", book.number, book.total),
        (Some(book), None) => format!("Page {} of {}, {ordinal}", book.number, book.total),
        (None, Some(label)) => format!("{label}, {}", ordinal.to_lowercase()),
        (None, None) => ordinal,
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

    fn book(number: usize, total: usize) -> Option<BookPage> {
        Some(BookPage { number, total })
    }

    // Every row of #359 §2's table, at both widths.
    #[test]
    fn the_folio_says_every_row_of_the_table() {
        let rows: &[(usize, usize, Option<BookPage>, &str, &str)] = &[
            // Counted, 2+ left; 1 left; the chapter's last page; a one-page chapter.
            (
                8,
                12,
                book(124, 380),
                "124 of 380 · 3 left in chapter",
                "124 of 380 · 3 left",
            ),
            (
                10,
                12,
                book(126, 380),
                "126 of 380 · 1 left in chapter",
                "126 of 380 · 1 left",
            ),
            (
                11,
                12,
                book(127, 380),
                "127 of 380 · Last page in chapter",
                "127 of 380 · Last page",
            ),
            (0, 1, book(1, 380), "1 of 380", "1 of 380"),
            // Counting (or the count failed).
            (8, 12, None, "3 left in chapter", "3 left"),
            (11, 12, None, "Last page in chapter", "Last page"),
            (0, 1, None, "", ""),
            // The chapter isn't laid out yet.
            (0, 0, None, "", ""),
            (0, 0, book(1, 380), "", ""),
            // No thousands separators.
            (
                6,
                18,
                book(7431, 7431),
                "7431 of 7431 · 11 left in chapter",
                "7431 of 7431 · 11 left",
            ),
        ];
        for &(page, count, book, wide, narrow) in rows {
            assert_eq!(folio(page, count, book, false), wide, "{page} of {count}, {book:?}");
            assert_eq!(
                folio(page, count, book, true),
                narrow,
                "{page} of {count}, {book:?}, narrow"
            );
        }
    }

    // The book-wide number is the pages of every earlier spine item plus the page's own, of the
    // sum; and pages left count to the content document's end, whatever the book's total.
    #[test]
    fn the_book_page_adds_the_chapters_before() {
        let counts = [1, 3, 12, 1, 5];
        assert_eq!(BookPage::of(&counts, 0, 0), book(1, 22));
        assert_eq!(BookPage::of(&counts, 1, 2), book(4, 22));
        assert_eq!(BookPage::of(&counts, 2, 8), book(13, 22));
        assert_eq!(BookPage::of(&counts, 4, 4), book(22, 22));
        assert_eq!(
            folio(8, 12, BookPage::of(&counts, 2, 8), false),
            "13 of 22 · 3 left in chapter"
        );
        // A page the counts don't hold, or a spine item past them: no number.
        assert_eq!(BookPage::of(&counts, 2, 12), None);
        assert_eq!(BookPage::of(&counts, 5, 0), None);
    }

    // A ToC entry's book-wide page (#374 §1): its chapter's first page, a page partway in, and in
    // the last chapter; a page the counts don't hold gets none.
    #[test]
    fn a_toc_entry_s_page_adds_the_chapters_before() {
        let entry = |spine_index| TocEntry {
            label: String::new(),
            depth: 0,
            target: crate::LinkTarget {
                spine_index,
                fragment: None,
            },
        };
        let pages = [1, 3, 12, 1, 5];
        let entries = [entry(0), entry(2), entry(2), entry(4), entry(1), entry(9)];
        let in_chapter = [0, 0, 7, 3, 3, 0];
        assert_eq!(
            toc_pages(&pages, &entries, &in_chapter),
            [Some(1), Some(5), Some(12), Some(21), None, None]
        );
        // An entry with no page of its own (a short list) gets none.
        assert_eq!(toc_pages(&pages, &entries[..2], &[0]), [Some(1), None]);
    }

    // The page's label and the turn announcement's words (#359 §2): book-wide once counted, the
    // chapter's while counting.
    #[test]
    fn the_page_words_say_whose_pages() {
        assert_eq!(page_words(2, 12, None), "3 of 12 in this chapter");
        assert_eq!(page_words(2, 12, book(124, 380)), "124 of 380");
    }

    // The folio button's label in every state (#359 §6): counted, counting by what's left, a
    // one-page chapter, each with the scrubber hidden and shown.
    #[test]
    fn the_folio_button_says_where_you_are_and_what_it_does() {
        let rows: &[(usize, usize, Option<BookPage>, &str)] = &[
            (8, 12, book(124, 380), "Page 124 of 380. Show page scrubber"),
            (0, 1, book(1, 380), "Page 1 of 380. Show page scrubber"),
            (8, 12, None, "3 pages left in chapter. Show page scrubber"),
            (10, 12, None, "1 page left in chapter. Show page scrubber"),
            (11, 12, None, "Last page in chapter. Show page scrubber"),
            (0, 1, None, "Show page scrubber"),
            (0, 0, None, "Show page scrubber"),
        ];
        for &(page, count, book, shown_off) in rows {
            assert_eq!(
                folio_label(page, count, book, false),
                shown_off,
                "{page} of {count}, {book:?}"
            );
            assert_eq!(
                folio_label(page, count, book, true),
                shown_off.replace("Show", "Hide"),
                "{page} of {count}, {book:?}, shown"
            );
        }
    }

    // The scrubber's value: the page and chapter once counted, the chapter alone before; a chapter
    // the ToC doesn't name says its ordinal once.
    #[test]
    fn the_scrubber_value_says_the_page_and_the_chapter() {
        let red = Some("The Red-Headed League");
        assert_eq!(
            scrubber_words(book(124, 380), red, 2, 15),
            "Page 124 of 380, The Red-Headed League"
        );
        assert_eq!(
            scrubber_words(None, red, 2, 15),
            "The Red-Headed League, chapter 3 of 15"
        );
        assert_eq!(
            scrubber_words(book(1, 380), None, 0, 15),
            "Page 1 of 380, Chapter 1 of 15"
        );
        assert_eq!(scrubber_words(None, None, 0, 15), "Chapter 1 of 15");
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
