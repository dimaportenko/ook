# Reading settings override the cascade as typed values, not CSS

ADR-0003 in `ook-reader` layers **reading settings** over **author styles** over **RS defaults** with CSS custom properties and `!important`. `ook-layout` keeps that USER > author > RS order but expresses it differently:
- **RS defaults** are real CSS, bundled, parsed by the same parser as the book's stylesheets, and cascaded at the lowest origin. Element semantics (what is a block, what is italic, how much a blockquote indents) live there, not in code. Only intrinsic behaviour is coded: replaced elements, `br`, links, whitespace-preserving `pre`/`code`, and dropped `head`/`script`/`style`.
- **Author styles** are the book's `<link>`/`<style>` sheets (one level of `@import`) plus `style` attributes, filtered by a property allowlist. Author `!important` only outranks other author rules.
- **Reading settings** are not CSS at all. A typed `ReadingSettings` value is applied to the computed style *after* the cascade, on the **reader-owned properties** only, so it beats even author `!important`.

We chose this because a native engine has no `var()` to lean on, and a post-cascade override makes "the reader always wins on these properties" a structural guarantee instead of a specificity contest. It also lets a settings change restyle without reparsing. Decided in [Define the block model and the book-CSS allowlist](https://github.com/dimaportenko/ook/issues/9).

## Consequences

- Reader-owned on every element: `font-family` (except under the "Publisher" font choice, which allows embedded fonts only), `line-height`, `color`, `background-color`, page margins and column width. Links get theme styling; ook-reader's leak of author link colours into night mode is gone.
- Body font size follows ook-reader: the user size everywhere, with author relative sizes kept only on `h1`–`h6`, `sub`, `sup` and `small`.
- Author horizontal margins and padding are honoured inside `body` (in `em`/`%`) so verse and blockquote indents survive. Each side's margin, border and padding, summed with every enclosing block's on that side, are clamped to ⅓ of the column (margin cut first, then border), and the open boxes' top edges, and their bottom edges, to ⅓ of the page each (#157), so text keeps at least a third of the column and fills stay on the page. Margins on `html`/`body` are ignored.
- The allowlist can grow property by property without touching this design.

## Addendum: slice 6, the generic `monospace` (#155, #159)

> **Approval delegated.** Written with #159 under the user's "yes" to the slice-6 check-ins (#155's decision on IBM Plex Mono); it narrows the decision above by one generic family, it doesn't rewrite it.

- **`font-family` stays reader-owned, except for the generic `monospace`.** A `font-family` list that names the unquoted generic `monospace` anywhere (from the RS defaults or the book: `"Courier New", Courier, monospace`) sets the element in the bundled **IBM Plex Mono**; every other list, and every other family in it, is replaced by the reading font. A quoted `"monospace"` is a family name, not the generic, so it's replaced too. The RS defaults set `font-family: monospace` on `pre`, `code`, `kbd`, `samp` and `tt`, so code samples and ASCII art line up whatever the reading font is; a book that gives its `pre` a serif gets the reading font there.
- **Why:** monospace is a semantic choice (columns, code), not a look, and no reading font keeps columns. Plex Mono is bundled (OFL, `crates/ook-layout/fonts/IBMPlexMono-OFL.txt`), never a system font (ADR-0001).
- **Small caps in Plex Mono are synthesized:** it has no `smcp`, so `font-variant: small-caps` there shapes lowercase letters as capitals at 0.7 of the size; the page text keeps the source's case. Literata's own `smcp`/`c2sc` are used where it sets the text.
- **List markers** follow their item's family (as CSS's `::marker` inherits from the `li`), not the item's first run: an item that opens with `<code>` keeps a reading-font number.

## Addendum: slice 7, the Publisher stack (#183)

> **Approval delegated.** Written with #183 under the user's "yes" to the slice-7 check-ins (#180's decision 8).

- **Under the Publisher font choice, the book's `font-family` list is a font stack in its own order** (ADR-0001's slice-7 addendum): the families the book embeds keep their place, every generic but `monospace` and `ui-monospace` is the reading font at its place, those two are Plex Mono at their place, any other name is skipped, and Literata and Plex Mono end it. So the slice-6 addendum's "every other family in it is replaced by the reading font" now holds only for names the book doesn't embed. The other font choices are slice 8's (the reading font would lead, the embedded families following as fallback only); until then nothing sets one, and `typeset` builds the Publisher stack.

## Addendum: slice 8, restyle without reparsing (#204)

> **Approval delegated.** Written with #204 under the user's "yes" to the slice-8 check-ins (#201's decision 7: build it); it builds the "restyle without reparsing" consequence above, it doesn't rewrite the decision.

- **The cascade is settings-free.** RS defaults < author styles give each element a computed style that knows nothing of the reading settings: its font size as a multiple of the body size (only `h1`–`h6`, `sub`, `sup` and `small` keep a relative size of their own, as before), and every length that follows the font size (`em`, a `%` of it) as a multiple of the body size too, beside the lengths in points (`style::Basis`). The settings never reach the cascade.
- **The settings are applied in a pass of their own** (`ComputedStyle::apply`, `blocks::apply`): it writes the body size and the sizes relative to it, the line height, and every font-relative length (indents, margins, padding, borders, letter and word spacing, an image's `em` size), each run's too, from what the cascade kept and the `Typography` alone. Page margins and the column are the typesetter's, from the same `Typography` (`Geometry`); the font choice reaches `typeset`, where the stacks are built (#205). Nothing it writes depends on what it wrote before, so a style applied under one typography and then another equals one applied under the second alone.
- **So a typography change restyles, never re-parses.** `ReaderEngine::style` parses and cascades a content document once into a `StyledDocument` (its settings-free blocks, its elements' index, its headings); `ReaderEngine::restyle` lays it out under any settings and viewport: apply, typeset, paginate. `BookEngine::paginate` is the two in a row, so a fresh layout and a restyle are the same code after the cascade. The guard is the property `restyled_layout_equals_fresh_layout` (every fixture `anchors.rs` draws from, generated typography including the font and the line length: page text, segments, char rects and the whole page equal) and `just corpus`, which restyles every corpus document and checks a 125 % restyle against a fresh layout; `typography_change_reuses_cascade` pins that `parses()` doesn't move.
- **Rounding:** a font-relative length is now `(n × k) × body` where it was `n × (k × body)`, so it can differ from before in the last bit of an `f32`. No snapshot or golden moved.

## Addendum: slice 8, the font choice's stacks (#205)

> **Approval delegated.** Written with #205 under the user's "yes" to the slice-8 check-ins (#201's decisions 3 and 10, both accepted); it confirms the slice-7 addendum's "slice 8" sentence, it doesn't rewrite the decision.

- **The bundled faces.** Old style is Literata; Modern is Charter (Matthew Butterick's TTFs of the faces Bitstream gave the X Consortium, "Charter 210112", under Bitstream's own licence, `fonts/Charter-License.txt`); Sans is Source Sans 3 (Adobe 3.052R, OFL); Humanist is Fira Sans (4.301, bBox Type's continuation of Mozilla's family, OFL). Each in regular, italic, bold and bold italic, compiled in and registered with system fonts off, as Literata is (ADR-0001).
- **Publisher** keeps the slice-7 stack, but for one generic: `sans-serif` (and `system-ui`, `ui-sans-serif`) is Source Sans 3 at its place, as WebKit gave ook-reader the system sans (#201's decision 3). `serif`, `cursive`, `fantasy` and the rest stay Literata; `monospace` and `ui-monospace` stay Plex Mono.
- **A chosen face** leads every run whose list doesn't name `monospace`. After it come the families the book embeds that the run's own list names, in its order, as per-character fallback only (a char the face lacks: `idpf-israelsailing` under Sans is Latin in Source Sans 3 and Hebrew from its DejaVu); the list's generics and other names add nothing. Then Literata, then Plex Mono. A run whose list names `monospace` keeps its Publisher stack under every choice, Plex Mono at its place.
- **Small caps** are real where the face that sets the run has `smcp`, read per face, in the run's weight and slant: Literata's and Fira Sans's every face has it, Source Sans 3's uprights do and its italics don't, Charter has none. Elsewhere they're synthesized (#159).
- **`ch`, and the hanging hyphen's room, follow the body's face.** Line length is in `ch` of the first face in the body's stack that has a `0`: the chosen face, or under Publisher the book's embedded body font when it has one (else the next face in the body's list, then Literata). The room each side of the column keeps for a hanging hyphen is that face's hyphen at the body size, never less than Literata's, plus a point: Fira Sans's hyphen is wider than Literata's, and would otherwise run off the page at 250 % and the narrowest margins.
- **The missing-glyph ratchet** (`just corpus`) stays under Publisher. The sweep also lays every document out under each chosen face and prints, not as a baseline, each book and code point whose missing glyphs rise under a face (`corpus_missing_glyphs_per_face`).
