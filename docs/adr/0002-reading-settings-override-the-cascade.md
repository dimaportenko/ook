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
