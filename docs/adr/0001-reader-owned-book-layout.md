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

## Addendum: slice 6 (#155, #156)

> **Approval delegated.** Written with #156 under the user's "yes" to the slice-6 check-ins; not a rewrite of the decision above.

- **`Page` gains `fills`:** filled rects in page points, drawn by `raster` in the theme's ink before the glyphs. Borders, rules (`hr`), text decorations and list markers that aren't glyphs are fills (#157, #159). A fill has no page text, no char rect and no segment, so selection, copy and anchors never see one.
- **Drawn glyphs without page text.** List markers drawn as glyphs (#157) and the hyphen drawn at a hyphenated line's end (#160) are glyph runs with no page text and no segment, like fills: they aren't copied, aren't in anchors and aren't read by VoiceOver.
- **The resources reach every block pass.** `ReaderEngine::blocks` and `has_text` take the `ResourceResolver` as `paginate` does, so a book's stylesheets style the blocks a caller reads (the book view's heading levels) exactly as they style the pages. A caller that keeps a publication open wraps it in `StylesheetCache` to read each sheet once per book.
- **Heading levels come with the pages (#174).** `paginate` records each text block's heading level on the `Chapter` (`Chapter::heading_level`), so the book view reads them from the layout's own parse and cascade instead of a `blocks` pass of its own: one parse per lay-out.

## Addendum: slice 7, links (#181)

> **Approval delegated.** Written with #181 under the user's "yes" to the slice-7 check-ins; not a rewrite of the decision above.

- **`Page` gains `links`:** one **link region** per link on the page, in the order its first piece comes. A region holds the `href` as the book wrote it (`ook-layout` only emits hrefs; resolving them against the spine is `ook-core`'s `resolve_internal_link`, #17), the `a` element's path (what tells two links to one place apart), and one piece per line it covers: the union of its chars' rects in page points, and its byte range in `Page::text`, without whitespace at either end. The range is optional, so an image in a link (#184), which has no text, is a piece of the same shape. A link a page break cuts has a region on each page; a break rule that moves a line moves that line's pieces with it.
- **What links.** An `a[href]` links the text inside it, the innermost one if they nest, and so does an `a` that is a block or holds blocks (the text blocks inside it). `TextBlock::links` carries them through the block model as byte ranges with their target, as `spans` carry styles.
- **The book view doesn't hit-test them.** `ook-ui` hands each piece to Rune as a link span on the block's text layer (ADR-0005's slice-7 addendum): Rune hit-tests the glyph boxes, so `Page::links` is data for the view, the snapshots and #184, never a hit-testing structure of ours.

## Addendum: slice 7, images (#182)

> **Approval delegated.** Written with #182 under the user's "yes" to the slice-7 check-ins; not a rewrite of the decision above.

- **`Page` gains `images`:** each image on the page in reading order, with its box in page points, its element's path, what it draws (a zip path, or an inline `<svg>` written out as a file) and whether it's a **replaced block** or inline in a line. Like fills, an image has no page text, no char rect and no segment.
- **Anchors to images.** A page that starts with a replaced block anchors to `path:0` of its element, and so does a page whose first line has no text (only an image, and the `<br>` after it); `Chapter::page_of` that path is the image's page. Image-only documents (a cover, a plate) lay out to pages holding their image.
- **Decoded in the raster, on the worker.** `raster` takes the `ResourceResolver` and decodes each image at its drawn size in device pixels, through `decode_image`, every time the page is drawn: no decoded image is kept, so an image's memory lives in its page's raster alone (#133). Each decode runs under its own `catch_unwind`: an image that can't be read, or panics its decoder, leaves its box empty with a warning, and the page and the worker go on.
- **Sizes at layout.** An image's own size is read from its header once per book (`ResourceResolver::image`, cached by `StylesheetCache` beside the sheets). The cover idiom, an SVG (inline or a file) whose only drawing is one `<image>`, draws that image, since resvg as Rune builds it draws no raster image inside an SVG.

## Addendum: slice 7, embedded fonts (#183)

> **Approval delegated.** Written with #183 under the user's "yes" to the slice-7 check-ins; not a rewrite of the decision above.

- **A publication's fonts register into its own engine, never Rune's.** When the book opens, before its first layout, the worker registers the `@font-face` faces of every stylesheet in the manifest (`ReaderEngine::register_book_fonts`), each under its CSS family name prefixed per engine (so a book's "Literata" never shadows the bundled one), with the rule's weight and style (fontique's `FontInfoOverride`). The engine is made per book and ends with it; the corpus sweep makes one per book too. What a chapter can name is fixed at open, whichever chapter is laid out first, so `LayoutKey::font_set` stays 0. A content document's own `<style>` faces register at its first layout under a name carrying its href: only that document sees them.
- **Formats and obfuscation.** A source's bytes are de-obfuscated when `META-INF/encryption.xml` lists them (IDPF's SHA-1 key over 1040 bytes, Adobe's UUID key over 1024; `ook-core` reads the identifier and the entries), then sniffed: TrueType, OpenType and collections as they are, WOFF and WOFF2 decoded to sfnt (`wuff`, pure Rust). Any other algorithm is DRM: skipped. A source that can't be read, decoded or parsed is skipped with a warning and the next is tried; a family with none left drops out of every stack. A font never fails the book.
- **The stack.** Under the Publisher font choice an element's `font-family` list becomes a parley font stack in its own order, which parley falls back through per character: embedded families at their place, the generics as the reading font (`monospace` as Plex Mono) at theirs, any other name skipped; Literata and Plex Mono end every stack (Plex first for monospace text). Blocks carry only the author's list (`ComputedStyle::font_family`); the stack is built in `typeset`, where the fonts are, so `blocks()` stays `&self` and the engine `Sync`. Small caps are real in a face with `smcp` and synthesized in one without, read from the span's first face.

## Addendum: slice 7, missing glyphs (#185)

> **Approval delegated.** Written with #185 under the user's "yes" to the slice-7 check-ins and the user's decision on #180 (a missing character draws a distinct placeholder); not a rewrite of the decision above.

- **No `.notdef` reaches the page.** A char no face in its stack has (a **missing glyph**) shapes to glyph 0 in the stack's first face. Layout takes each glyph 0 out of its run and draws the placeholder, U+FFFD `�` from IBM Plex Mono's regular face (Literata has none), at the run's size, centred where the `.notdef` was; the shaped advance stays, so a line, its char boxes and its anchors are what they were. Like a list marker or a hanging hyphen, the placeholder is drawn only: no page text, no char rect, no segment. The char stays in the page text, so it copies and anchors as written.
- **`Page::missing` and `Chapter::missing_glyphs`.** Each page lists the chars it drew a placeholder for (in a cluster with a `.notdef`, the chars the face has no glyph for, invisible formatting chars aside), and a chapter counts them per code point. Debug builds log a content document's missing code points once per engine; `just corpus` holds each book's counts at its first viewport to `crates/ook-layout/tests/layout/missing-glyphs.txt`, a ratchet.
- **Invisible formatting chars** (Unicode's `Default_Ignorable_Code_Point`: variation selectors, joiners, U+FEFF) are hidden by the shaper (harfrust, as HarfBuzz does: the face's space glyph at zero advance), so they never draw a box or take room; ook only keeps them out of the missing list. A known parley 0.12 behaviour: a joiner counts toward a cluster's font coverage, so in `c` + ZWJ the `c` is set in the first face that has both (Plex Mono), not Literata.

## Addendum: slice 8, the theme (#203)

> **Approval delegated.** Written with #203 under the user's "yes" to the slice-8 check-ins (#201's decisions); not a rewrite of the decision above.

- **The layout key leaves the theme out.** `ReadingSettings` is the theme and a `Typography` (the font, size, line height, margins and line length): only the typography moves text. `paginate`, `blocks` and `LayoutKey` take the `Typography`, and `raster` takes the `Theme`, so a theme change can't clear the `ChapterCache` or lay a chapter out (`theme_change_does_not_relayout`).
- **The raster's theme rides on its job.** Each `Job::Raster` carries the theme to draw in, and each `Drawn` the theme it was drawn in. A theme change asks the worker for every mounted page again, the page on screen first. A raster in a theme the reader has already left is dropped on arrival, as one under an old layout is (`stale_theme_raster_is_dropped`); the worker doesn't prune such asks itself, so a quick Day → Night → Sepia draws the Night pages and drops them.
- **The swap is atomic.** The book view keeps drawing the old theme (the pages' old rasters, the paper, the chrome and the panel) until the page on screen's raster in the new theme arrives, then draws all of it in the new theme in one frame (`Book::shown_theme`, `theme_change_swaps_page_and_chrome_in_one_frame`). A neighbour's new raster that comes first waits for the swap; a neighbour with none yet counts as not drawn. Another change before the swap drops the waiting rasters, which are in the theme just left. A turn onto a page whose new raster is already waiting swaps at once, and so does a book whose worker fails (no raster will come). With no page on screen to wait for (loading, failed), the swap is at once (#211's review: `neighbour_raster_waits_for_the_swap`, `second_change_drops_a_waiting_neighbour_raster`, `turn_onto_a_waiting_page_swaps`, `worker_failing_mid_swap_draws_the_new_theme`).
- **Images draw as they are on every theme**, and links stay in the ink (#201's decisions 4 and 5): the raster's theme sets only the paper and the ink of the text and fills.
- Whether the worker keeps each page's glyph coverage for a cheaper repaint stays fog: it rasters again from the `Page`, about 5 ms a page on the Mac in a release build, the whole change about 5.2 ms from the release to the swapped frame (`theme_change_timing`).

## Addendum: slice 8, typography live and the kept styled blocks (#204)

> **Approval delegated.** Written with #204 under the user's "yes" to the slice-8 check-ins (#201's decision 7); not a rewrite of the decision above.

- **A typography change is a layout key, as a resize is.** The panel's steppers set the reader's `Typography` (a step to the typography already chosen, as two presses on + in one frame at 225 % make, does nothing: `two_presses_in_one_frame_at_a_limit_step_once`); `Book::set_typography` sends the worker the same `Job::Layout` a resize does, at the same viewport and scale, with the new typography, at once (no debounce). Latest wins: the worker takes every job in before its next unit and lays out only under the newest key, the focus chapter first, then the next, then the previous; a layout that finishes under an older key is dropped (`ChapterCache::insert`, and the view's generation check). A superseded layout runs to its end: nothing is cancelled mid-typeset.
- **The worker keeps each window chapter's styled blocks** (`StyledDocument`, ADR-0002's #204 addendum) in a map beside the `ChapterCache`, by spine index. They're evicted with the window, when the focus moves, not with the key, so a typography change or a resize restyles the window's chapters with no parse (`neighbours_relaid_after_current` reads 0 parses for each) and a chapter the window left is parsed again when it comes back (`kept_blocks_go_with_the_window`). A memory warning drops them with the glyph cache (`memory_warning_drops_kept_blocks`).
- **What the restyle saves** is the parse and cascade, measured on the Mac in release (`just perf`'s `restyle_*`, medians of 21 interleaved runs, a font-size step against a fresh layout at the same settings): pg1661 spine 3 18.6 → 16.7 ms (10 %), The Time Machine's chapter 5 15.1 → 12.4 ms (18 %), the EPUB 3 spec's spine 5 39.7 → 28.8 ms (27 %), Eliot's `poetry.xhtml` 50.7 → 32.6 ms (36 %). #212's review measured 2–12 % on typical chapters and 22–32 % on long ones (Eliot 51.0 → 34.7 ms). Typeset is most of what's left. #201's "40–50 %" estimate held only for the longest documents. A document that fails to parse keeps its "couldn't be shown" page's blocks. They cost memory: `just corpus` weighs them (the bytes dropping them frees) and prints each book's largest window of three; at #204 Eliot's (`se-t-s-eliot-poetry`) is 5.1 MB and the corpus's largest 8.8 MB (`idpf-epub30-spec`).
- **The landing.** The page on screen stays until its chapter comes back under the new key; then the view lands on `page_of` the reading position, with no slide, as a resize lands, and the reading position doesn't move (a turn or a jump made meanwhile sets it as usual, and the landing goes there). **New:** when the page size in points didn't change (a typography change, or a change of scale alone, whose old pixels are drawn at the old scale for that moment; not a resize), the old page's pixels stay over the page it lands on until that page's own raster is drawn, so the reader never sees a blank page (`typography_change_never_draws_a_blank_page`); they never count as that page's raster, so the raster is still asked for and owed, and a theme swap waits for it.

## Addendum: a mounted page's bytes on iOS (#233)

> Written with #233's PR; not a rewrite of the decision above.

- **On iOS a mounted page is held once, not twice, where four pages fit in Rune's 48 MiB of textures** (up to 12 MiB a page: upright, every iPhone measured but the 16, 17 and 18 Pro Max, and the iPad mini; no larger iPad, unless its window is small. `docs/measurements.md` has the sizes). Its `Pixels` are GPU-only (`Pixels::set_gpu_only`): Rune frees the bytes once they're a texture. A mounted page that has no texture yet (usually the one two pages on) still has its bytes.
- **A larger page keeps its bytes, as on the Mac.** A key's or a tap's turn has four pages' textures, and past 48 MiB Rune drops the oldest one off screen and asks for its bytes at once (`IMAGE_ATLAS_MAX_BYTES`), so every turn would unpack a page nobody sees, in the middle of the slide. The worker decides raster by raster from its size (`book.rs`'s `LARGEST_PACKED_PAGE`), so a rotation or a resized window is followed both ways (`no_page_is_unpacked_in_a_slide`).
- **What fills a dropped texture is a packed copy, not the worker.** Rune drops every page's texture on a memory warning and when the app goes to the background, and the next frame needs the page on screen and its neighbours. A raster from the worker takes 13 ms for a text page and up to 80 ms for an illustrated one on the iPhone, a blank page meanwhile. So the worker sends each raster with a lossless run-length copy (`ook_layout::PackedRaster`), and `Pixels::on_reload` unpacks it on the UI thread in the frame that asks (`dropped_textures_come_back_in_the_frame_that_needs_them`). The copy belongs to one raster: a new theme's or a new layout's replaces it, so an old look can't come back.
- **The line stays at four pages, though a finger's swipe has all five.** Above 9.6 MiB (iPhones larger than a 13 Pro) swipes back in a row unpack one page each, the one two ahead, about 2 ms as the drag begins and never blank. A strict five-page line, 9.6 MiB, would take the whole saving from the 17 Pro, the Air, the 15 Pro Max and their like to spare them that.
- **Rune also asks when it evicts a page nobody sees:** the one two pages back, 90 drawn frames after a key's turn, unless another turn comes first. That turn's slide is over by then. On the iPad mini, swipes forward and back in turn run into the 90 frames in the middle of a slide, one page each. A finger that drags the page for longer than about 40 frames after a slide can have one or two unpacked under it.
- **A page that packs badly keeps its bytes.** The copy is about a tenth of the raster for text, and may be at most 40 %: above that, five copies and the three pages unpacked after a memory warning are more than the five rasters were. Noise packs to 75 %.
- **The cost:** a new page is ready about 2 ms later, the packing's time on the worker.
- **The Mac keeps its bytes.** Rune's idle rest there runs 10 s after the last input and drops the textures of off-screen pages that can be reloaded, so nearly every turn would start by unpacking two pages. The iOS host has no such rest.
