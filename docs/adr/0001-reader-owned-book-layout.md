# Book layout is reader-owned and Rune-free

Book text never goes through Rune's text stack. A platform-free `ook-layout` crate, built on parley + swash with no Rune dependency, owns all of book layout:
- parsing
- line breaking, justification and hyphenation
- widows/orphans and pagination
- rasterizing
- converting between pages and text anchors

It also owns the fonts used for book text: bundled reading fonts plus fonts embedded in the EPUB, never system fonts. Its output is a **Page**: positioned glyph runs, a rect for every char, the page's plain text, and segments that map that text to anchors. Rune only wraps the rasterized page in `Pixels`, lays a glyph-less `positioned_text` layer over it for selection and copy, and animates page turns. We chose this because Rune's text spans can't set a font family or small caps, it has no hyphenation, and it exposes pagination only through hidden parley internals. Owning layout also keeps it pure Rust and identical on macOS and iOS, and lets us test pages headlessly as golden images. [Spike a paginated, selectable chapter in Rune](https://github.com/dimaportenko/ook/issues/7) proved the approach without forking Rune. Decided in [Decide who owns book layout](https://github.com/dimaportenko/ook/issues/8).

## Considered options

- **Rune's own text primitives**: rejected for the gaps above. Working around them would have meant forking Rune.
- **Seam at the block model**: rejected because a future full-fidelity engine such as Blitz consumes XHTML/CSS directly and never sees our block model.
- **Seam at the raster**: rejected because every engine would then have to rebuild selection and anchors.

## Consequences

- The seam for a future full-fidelity engine is a `BookEngine` trait: a content document, its resources and the reading settings go in, `Page`s come out. Any engine has to produce glyph runs, char rects and anchor segments, not only pixels.
- There are two font stacks in memory, one for book text in `ook-layout` and Rune's for UI chrome. Don't merge them: that would make book layout depend on system fonts.
- Hyphenation, widows/orphans, and the visual quality of justified text are our responsibility.
- Page images cost memory (8–12 MB each at 3x) and raster time on a worker thread. If text sharpness suffers under live transforms, the answer is to re-raster, not to fall back to Rune shaping.
