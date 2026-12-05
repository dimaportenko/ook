//! What the reader shows about where you are, independent of any UI.

/// The "N of M" label for `page` (0-based) of `count` pages. Until the chapter is laid out
/// (`count` is 0) it's an ellipsis, never "1 of 0".
pub fn page_label(page: usize, count: usize) -> String {
    match count {
        0 => "…".to_string(),
        count => format!("{} of {}", page + 1, count),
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
}
