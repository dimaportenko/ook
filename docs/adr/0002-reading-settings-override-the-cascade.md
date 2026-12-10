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
