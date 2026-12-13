# Text anchors are element paths with source-text char offsets, not EPUB CFI

A **text anchor** is the path of element-child indices from `<body>` plus a character offset into that element's descendant *source* text. The text is counted after entity decoding and before whitespace collapsing, and the offset counts Unicode scalar values. It serializes as `4/2/57:153`. We chose it because it doesn't depend on layout or on our own text normalization: changing how the **book engine** collapses whitespace or honours `white-space` never invalidates a stored anchor. It also has the same shape as ook-reader's `nth-child` selector with an `@offset`, so old reading positions convert mechanically. Decided in [Define pagination and the text-anchor format](https://github.com/dimaportenko/ook/issues/13).

## Considered options

- **EPUB CFI**: the standard, and interoperable with other readers. Rejected because it's verbose, sync is out of scope, and we'd only ever use a subset. A CFI can be derived from our anchors later if sync or annotation export needs one.
- **One flat character offset into the body text**: simpler, but any parser change shifts every anchor after it, and old positions convert less directly.
- **Offsets in collapsed (rendered) text, or in UTF-16**: rejected because they tie anchors to our normalization rules or to a browser's string encoding.

## Consequences

- Only navigation sets the stored anchor: a page turn, ToC, a link, opening a book. It marks the first character of the page. (Amended by #58: a landing that waits for its chapter to be laid out commits what it aimed at instead, so opening a book or turning into a chapter not yet laid out commits the chapter start, `TextAnchor::default()`, and a jump commits its fragment's anchor. It's on the same page; see **Landing** in GLOSSARY.md.) Re-pagination maps anchor → page and never rewrites the anchor. This closes ook-reader's anchor ratchet by design.
- `ook-layout` must keep, for every laid-out run, its source element path and source-text range, including the characters that collapsing removes. Only then can both directions of the mapping be exact.
- The required property test: for every page `p`, under varied viewports and reading settings, `page_of(anchor_of(p)) == p`.
- An anchor that no longer resolves, after a book is re-imported or edited, falls back to the start of its chapter. It never blocks opening the book.

## Addendum: a selection is a range of two anchors, end exclusive (#219)

> **Approval delegated.** Written with #219 under the user's "yes" to the slice-9 check-ins (spec #216).

- **A selection's range is two anchors, the second exclusive.** The start is the anchor of the first selected char; the end is the anchor of the last selected char, one on (`offset + 1`), so the range is half-open like a Rust range, and an anchor at a line's or block's end names no char it doesn't hold. Both are on one page: a selection never crosses a page (a turn clears it), so `Book::selection_range` gives a `Position` pair with the page's spine index, and `None` for no selection or one that isn't wholly on the page on screen.
- **Only chars of the source count.** A soft wrap, a `<br/>`, a block's end and the hyphen drawn at a soft-hyphen break are page-text `'\n'`s or draws with no source char, so a range that starts on one starts at the next char and one that ends just after one ends after the char before it. A range holding no char is `None`.
- **The map is exact, per char.** Each segment carries the source offset of every char of its line (`Segment::chars`), because the line's source range alone loses where collapsed whitespace and `text-transform`'s expanded chars fall inside it. `Page::selection_anchors(start, end)` maps a byte range of the page's text through them. A char with no box of its own to land on (a collapsed space) never needs one: its offset is the space that was kept.
- **Read on demand.** The range is computed when a caller asks (slice 11's Ask AI, the tests), from Rune's `Tx::text_selection` (each selected text's key names its layer, and the layer its start in the page's text), never on every selection change.
- **A range is layout-independent:** the same words selected under two layouts give the same range (`selection_range_survives_relayout`), and from any two chars of a page it round-trips through `page_of` (`selection_range_round_trips`).
