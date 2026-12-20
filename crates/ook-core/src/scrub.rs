//! The scrubber's track (#359 §4, #362): where along it a page sits, and which page or chapter a
//! place on it lands on. Pure maths: the view drives a slider whose value is a fraction of the
//! track, 0 at its start and 1 at its end.
//!
//! Once the book is counted, the track is its pages, evenly: page `n` of `N` sits at
//! `(n - 1) / (N - 1)`, and a place lands on the nearest page. Before the count lands it's its
//! content documents, each as wide as its share of their uncompressed sizes (equal shares if a
//! size is missing): a page sits at `(before + share × page / pages) / total`, and a place lands on
//! the start of the chapter it's in.

use crate::nav::Spot;
use crate::reader::{BookPage, chapter_label};
use crate::toc::TocEntry;

/// What the track measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track<'a> {
    /// The book's page count under the layout on screen: each spine item's pages (#360).
    Pages(&'a [u32]),
    /// Each spine item's share of the track, summing to 1 ([`shares`]).
    Chapters(&'a [f64]),
}

/// Where a place on the track lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// This page (counted).
    Page(Spot),
    /// This spine item's start (before the count).
    Chapter(usize),
}

/// Each spine item's share of the track from its content document's uncompressed size: equal
/// shares if any size is missing or they're all 0. Empty for an empty spine.
pub fn shares(sizes: &[Option<u64>]) -> Vec<f64> {
    let known: Option<Vec<u64>> = sizes.iter().copied().collect();
    let total: u64 = known.iter().flatten().sum();
    match known {
        Some(sizes) if total > 0 => sizes.iter().map(|&s| s as f64 / total as f64).collect(),
        _ => vec![1.0 / sizes.len().max(1) as f64; sizes.len()],
    }
}

impl Track<'_> {
    /// Where page `spot` sits, of a chapter laid out into `pages` pages: 0 to 1. `None` when the
    /// count doesn't hold that page (it's from another layout) or the spine item isn't on the
    /// track.
    pub fn fraction(&self, spot: Spot, pages: usize) -> Option<f32> {
        match *self {
            Track::Pages(counts) => {
                let here = *counts.get(spot.spine_index)? as usize;
                if spot.page >= here {
                    return None;
                }
                let before: usize = counts[..spot.spine_index].iter().map(|&c| c as usize).sum();
                let total: usize = counts.iter().map(|&c| c as usize).sum();
                Some(if total <= 1 {
                    0.0
                } else {
                    (before + spot.page) as f32 / (total - 1) as f32
                })
            }
            Track::Chapters(shares) => {
                let share = *shares.get(spot.spine_index)?;
                let before: f64 = shares[..spot.spine_index].iter().sum();
                let within = if pages == 0 {
                    0.0
                } else {
                    spot.page.min(pages - 1) as f64 / pages as f64
                };
                Some((before + share * within).clamp(0.0, 1.0) as f32)
            }
        }
    }

    /// Where `fraction` of the track lands: the nearest page once counted, else the start of the
    /// chapter the place is in. `None` on an empty track.
    pub fn landing(&self, fraction: f32) -> Option<Landing> {
        let fraction = f64::from(fraction.clamp(0.0, 1.0));
        match *self {
            Track::Pages(counts) => {
                let total: usize = counts.iter().map(|&c| c as usize).sum();
                if total == 0 {
                    return None;
                }
                let mut left = (fraction * (total - 1) as f64).round() as usize;
                for (spine_index, &count) in counts.iter().enumerate() {
                    let count = count as usize;
                    if left < count {
                        return Some(Landing::Page(Spot {
                            spine_index,
                            page: left,
                        }));
                    }
                    left -= count;
                }
                None
            }
            Track::Chapters(shares) => {
                let last = shares.len().checked_sub(1)?;
                let mut end = 0.0;
                for (spine_index, &share) in shares.iter().enumerate() {
                    end += share;
                    // In `f32`, as [`Track::fraction`] gives a chapter's start: its own start
                    // lands on it, never on the chapter before by a rounding.
                    if (fraction as f32) < end as f32 {
                        return Some(Landing::Chapter(spine_index));
                    }
                }
                Some(Landing::Chapter(last))
            }
        }
    }
}

/// The preview bubble's two lines for a place on the track (#359 §5): counted, `Page 124 of 380`
/// and the chapter's label (its ToC label, else "Chapter N of M"); before the count, the chapter's
/// label and then "Chapter N of M". `None` on an empty track.
pub fn preview(track: &Track<'_>, fraction: f32, toc: &[TocEntry], spine_count: usize) -> Option<[String; 2]> {
    match track.landing(fraction)? {
        Landing::Page(Spot { spine_index, page }) => {
            let book = BookPage::of(
                match track {
                    Track::Pages(counts) => counts,
                    Track::Chapters(_) => return None,
                },
                spine_index,
                page,
            )?;
            Some([
                format!("Page {} of {}", book.number, book.total),
                chapter_label(toc, spine_index, spine_count),
            ])
        }
        Landing::Chapter(spine_index) => Some([
            chapter_label(toc, spine_index, spine_count),
            format!("Chapter {} of {}", spine_index + 1, spine_count),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(spine_index: usize, page: usize) -> Spot {
        Spot { spine_index, page }
    }

    /// Counted, the track is the book's pages evenly, first to last, and each page's place lands
    /// back on it; a place between two pages lands on the nearer.
    #[test]
    fn counted_pages_map_both_ways() {
        let counts = [1, 3, 0, 6];
        let track = Track::Pages(&counts);
        // Each page and its index in the book (spine item 2 has none).
        for (n, s, p) in [(0, 0, 0), (1, 1, 0), (2, 1, 1), (3, 1, 2), (4, 3, 0), (9, 3, 5)] {
            let at = spot(s, p);
            let f = track.fraction(at, 99).expect("on the track");
            assert_eq!(f, n as f32 / 9.0, "{at:?}");
            assert_eq!(track.landing(f), Some(Landing::Page(at)), "{at:?}");
        }
        assert_eq!(track.fraction(spot(3, 9), 9), None, "a page the count doesn't hold");
        assert_eq!(track.fraction(spot(4, 0), 1), None, "past the spine");
        // Page 2 of 10 sits at 1/9; just past half-way to page 3 lands on page 3.
        assert_eq!(track.landing(1.6 / 9.0), Some(Landing::Page(spot(1, 1))));
        assert_eq!(track.landing(1.4 / 9.0), Some(Landing::Page(spot(1, 0))));
        assert_eq!(track.landing(0.0), Some(Landing::Page(spot(0, 0))));
        assert_eq!(track.landing(1.0), Some(Landing::Page(spot(3, 5))));
        assert_eq!(track.landing(7.0), Some(Landing::Page(spot(3, 5))), "clamped");
        // A one-page book sits at the start, and lands on its page.
        assert_eq!(Track::Pages(&[1]).fraction(spot(0, 0), 1), Some(0.0));
        assert_eq!(Track::Pages(&[1]).landing(0.8), Some(Landing::Page(spot(0, 0))));
        assert_eq!(Track::Pages(&[]).landing(0.5), None);
    }

    /// Before the count each chapter is as wide as its share of the bytes: a page sits that far
    /// into its chapter's share, and any place lands on the start of the chapter it's in.
    #[test]
    fn chapters_map_by_byte_weights() {
        let shares = shares(&[Some(100), Some(300), Some(600)]);
        assert_eq!(shares, [0.1, 0.3, 0.6]);
        let track = Track::Chapters(&shares);
        assert_eq!(track.fraction(spot(0, 0), 1), Some(0.0));
        assert_eq!(track.fraction(spot(1, 0), 3), Some(0.1));
        assert_eq!(track.fraction(spot(1, 2), 4), Some((0.1 + 0.3 * 0.5) as f32));
        assert_eq!(track.fraction(spot(2, 3), 6), Some(0.7));
        for (f, chapter) in [(0.0, 0), (0.09, 0), (0.1, 1), (0.39, 1), (0.4, 2), (0.99, 2), (1.0, 2)] {
            assert_eq!(track.landing(f), Some(Landing::Chapter(chapter)), "{f}");
        }
        // Each chapter's rest place lands on that chapter, where it's laid out.
        for (s, pages) in [(0, 1), (1, 3), (2, 6)] {
            for page in 0..pages {
                let f = track.fraction(spot(s, page), pages).unwrap();
                assert_eq!(track.landing(f), Some(Landing::Chapter(s)), "{s}/{page}");
            }
        }
        assert_eq!(Track::Chapters(&[]).landing(0.5), None);
    }

    /// A size missing (a spine item the zip doesn't hold under its name), or none at all, gives
    /// every chapter an equal share.
    #[test]
    fn chapters_fall_back_to_equal_shares() {
        assert_eq!(shares(&[Some(100), None, Some(600), Some(300)]), [0.25; 4]);
        assert_eq!(shares(&[Some(0), Some(0)]), [0.5; 2]);
        assert_eq!(shares(&[]), Vec::<f64>::new());
        let even = shares(&[None, None, None, None]);
        let track = Track::Chapters(&even);
        assert_eq!(track.fraction(spot(2, 0), 5), Some(0.5));
        assert_eq!(track.landing(0.74), Some(Landing::Chapter(2)));
        assert_eq!(track.landing(0.75), Some(Landing::Chapter(3)));
    }

    /// The bubble's lines in both states: the page and the chapter's label once counted (the ToC's
    /// label, else "Chapter N of M"); before, the label and "Chapter N of M".
    #[test]
    fn the_preview_says_the_page_and_the_chapter() {
        use crate::epub::LinkTarget;
        let entry = |label: &str, spine_index| TocEntry {
            label: label.to_owned(),
            depth: 0,
            target: LinkTarget {
                spine_index,
                fragment: None,
            },
        };
        // Spine item 0 has no entry; 1 and 2 are "Cover" (a skipped document keeps the entry
        // before it); 3 is "Two".
        let toc = [entry("Cover", 1), entry("Two", 3)];
        let counts = [1, 3, 0, 6];
        let counted = Track::Pages(&counts);
        let at = |f| preview(&counted, f, &toc, 4);
        assert_eq!(at(0.0), Some(["Page 1 of 10".into(), "Chapter 1 of 4".into()]));
        assert_eq!(at(1.0), Some(["Page 10 of 10".into(), "Two".into()]));
        assert_eq!(at(2.0 / 9.0), Some(["Page 3 of 10".into(), "Cover".into()]));
        let shares = [0.1, 0.3, 0.6];
        let by_chapter = Track::Chapters(&shares);
        assert_eq!(
            preview(&by_chapter, 0.2, &toc, 3),
            Some(["Cover".into(), "Chapter 2 of 3".into()])
        );
        assert_eq!(
            preview(&by_chapter, 0.5, &toc, 3),
            Some(["Cover".into(), "Chapter 3 of 3".into()])
        );
        assert_eq!(preview(&Track::Pages(&[]), 0.5, &toc, 0), None);
    }
}
