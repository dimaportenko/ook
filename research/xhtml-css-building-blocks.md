# Rust building blocks for XHTML + a book-CSS subset (ticket 03)

Date: 2026-11-28. Versions, release dates and licences come from the crates.io API; behaviour claims come from crate READMEs/source or from the probe described in section 1.1. Anything I could not confirm is marked **unverified**.

## TL;DR recommendation

| Layer | Pick | Why |
|---|---|---|
| XHTML parse | **roxmltree 0.21** (+ own entity pre-pass) | Strict XML, so `<a id="x"/>` is an empty element by construction. Read-only DOM that is easy to walk. MIT/Apache. |
| CSS tokenise/parse | **cssparser 0.38** with our own property allowlist parser. **simplecss 0.2** is the cheaper first step. | cssparser is the browser-grade tokenizer that gives correct error recovery. simplecss is already a complete small stack but is CSS 2.1-only. |
| Selector matching | **selectors 0.43** only if we need `:not/:is/nth-*`. Otherwise simplecss's matcher. | selectors is powerful but churns often and is MPL-2.0. |
| Cascade | **Write our own** (about 300-500 lines): UA < author < user, specificity, order, `!important`, inheritance. | No small, maintained cascade crate fits. |
| Shaping and layout | **parley 0.13** (HarfRust + Fontique + ICU4X + Skrifa) | Closest fit to an inline-rich-text layout engine. Supports justification, text-indent, floats, inline boxes and spacing. |
| Hyphenation | **hypher 0.1.8**, wired to parley as explicit break opportunities. | Active, tiny, no deps, 48 languages. |

Licence note: cssparser, selectors, lightningcss and stylo are **MPL-2.0**. That is file-level copyleft and fine for a statically linked app, provided any modifications to those files are published. Everything else here is MIT/Apache.

---

## 1. XHTML parsing

### 1.1 Probe results

I built a throwaway crate (not committed) with roxmltree 0.21, quick-xml 0.42, html5ever 0.40, xml5ever 0.40 and simplecss 0.2. Input was `<html xmlns=…><body><a id="x"/><p>after</p></body></html>`.

| Parser | Result |
|---|---|
| roxmltree | Elements are `html, body, a, p`. `a` is empty and `p` is a sibling. Correct. |
| quick-xml | Emits `Event::Empty(a)` followed by `Start(p)`. Correct. |
| html5ever | `p` is a **child of `a`**. This reproduces the ADR-0003 bug: the HTML spec ignores `/>` on non-void elements, so the rest of the chapter is swallowed. |
| xml5ever | Does not nest `p` under `a`, but see §1.3. |

Entities: `<p>a&nbsp;b</p>` with no DOCTYPE, and also with the XHTML 1.1 DOCTYPE, fails in roxmltree 0.21: `unknown entity reference 'nbsp'`. EPUB 2 content commonly uses named entities declared only in the external DTD. quick-xml does not fail; it emits `Event::GeneralRef("nbsp")` and the caller resolves it. Unclosed `<br>` fails in roxmltree with `expected 'br' tag, not 'p'`.

### 1.2 Comparison

| Crate | Version / date | Licence | Model | Fit |
|---|---|---|---|---|
| roxmltree | 0.21.2, 2026-10-24 | MIT OR Apache-2.0 | Read-only DOM. Full namespaces. Resolves only internal `<!ENTITY>`. Ignores the rest of the DTD and has no external DTD ([parsing.md](https://github.com/RazrFalcon/roxmltree/blob/master/docs/parsing.md)). | **Best.** Strict, tiny, DOM walking is easy. Needs an entity pre-pass. |
| quick-xml | 0.42.0, 2026-08-22 | MIT | Pull reader of events. Near zero-copy. `Empty` events for `<x/>`. Does not resolve unknown entities for you. | Good if we stream straight into the block model without a DOM. More code, and we write our own tree/stack. |
| html5ever | 0.40.1, 2026-09-14 | MIT OR Apache-2.0 | HTML5 tree builder. | **Reject for content docs.** Reproduces the bug. The HTML spec, not the crate, is the cause. |
| xml5ever | 0.40.0, 2026-09-11 | MIT OR Apache-2.0 | Push parser. README: "alpha quality", "trades well-formedness for error recovery", for badly formatted XML ([README](https://github.com/servo/html5ever/blob/main/xml5ever/README.md)). | Possible lenient fallback only. |
| xmlparser | 0.13.6, 2023-09-30 | MIT/Apache | Tokenizer under roxmltree. | Not needed directly. |

### 1.3 Recommendation

1. Parse with **roxmltree**. Treat XHTML as XML, which is what the EPUB spec says content documents are.
2. Before parsing, run a small pre-pass over the text that:
   - replaces the HTML named entities that appear without a declaration (`&nbsp; &mdash; &copy; …`) with numeric references. A table of the roughly 250 HTML 4 entities is enough.
   - strips or ignores the DOCTYPE.
3. Keep a **fallback lenient path**. If strict parsing fails, either (a) retry with xml5ever, or (b) surface a per-chapter error. Real-world EPUBs contain malformed XHTML. I did not measure how often; **unverified**. Decide the policy after running the parser over a corpus.
4. Use **quick-xml** instead only if memory for very large chapters becomes a problem. roxmltree stores the whole tree.

---

## 2. CSS parsing, selector matching, cascade

### 2.1 Candidates

| Crate | Version / date | Licence | What it is | Notes |
|---|---|---|---|---|
| cssparser | 0.38.0, 2026-09-07 | MPL-2.0 | CSS Syntax L3 tokenizer + parser toolkit ([README](https://github.com/servo/rust-cssparser)). Values are tokens, so we write the property grammar. | Maintained by Servo. The foundation under Firefox, Servo and lightningcss. |
| selectors | 0.43.0, 2026-11-11 | MPL-2.0 | Selector parsing and matching against any tree that implements its `Element` trait ([README](https://github.com/servo/stylo/blob/main/selectors/README.md)). | README warns that breaking changes are frequent. Pin it. Needs a hand-written `Element` impl over roxmltree. |
| lightningcss | 1.0.0-alpha.72, 2026-07-20 | MPL-2.0 | Parser, transformer and minifier with **typed** property values, built on cssparser and selectors ([README](https://github.com/parcel-bundler/lightningcss)). | Still alpha. Large API for features we do not need (minify, vendor prefixes). It parses selectors but does not match them against a tree. I found no matching API; **unverified**. Good for typed `font-size`/`margin` values, heavy for a subset. |
| simplecss | 0.2.2, 2025-01-06 | Apache-2.0 OR MIT | CSS 2.1 parser plus selector matcher ([README](https://github.com/linebender/simplecss)). Linebender project, `no_std`, no unsafe. | See limits below. Last release is almost two years old. |
| stylo | 0.24.0, 2026-11-11 | MPL-2.0 | Firefox's full style engine. | Far too big. Mentioned only to rule it out. |
| css-inline | 0.25.0, 2026-11-17 | MIT | Inlines CSS into `style=""` attributes. | Wrong output model. Rule out. |

**simplecss limits** (from its README and source): property values are **not parsed** and come out as raw strings. Most at-rules are skipped, and only `@font-face` is kept. The parser is case-sensitive and requires lowercase keywords. Unicode escapes are unsupported. Pseudo-classes are only `first-child, link, visited, hover, active, focus, lang()`. Combinators are descendant, child and adjacent sibling. Attribute operators are exists, `=`, `~=`, `|=`. There is no `:not`, no `nth-*`, no `+`/`~` general sibling and no `::before/::after`. Rules are sorted by specificity.

I confirmed on the probe that `@media print { p {x:y} }` is skipped entirely, `!important` is parsed, and `p.a` becomes `p[class~='a']` with specificity `[0,1,1]`. Note that specificity ordering does not carry source order.

### 2.2 What an allowlist cascade costs

Effort estimate (my judgement, not sourced):

- **simplecss path:** about 1 week. Wrap roxmltree nodes in simplecss's `Element` trait (5 methods). Parse the strings for allowed properties (`font-style`, `font-weight`, `text-align`, `text-indent`, `margin-*`, `text-decoration`, `font-variant`, `page-break-*`, `float`, `display`, `color`…) ourselves, and write the cascade (specificity + source order + important + inheritance). Weak spot: a book that uses `:not()` or `nth-child` in a selector parses as an error or gets dropped. Unknown selectors are then dropped by the parser, which is arguably the right fallback.
- **cssparser + selectors path:** about 2-3 weeks. More correct on modern EPUB 3 CSS (`:is`, `:not`, `nth-child`, `::first-letter`, attribute selectors with `^= $= *=`). More code to own, plus MPL-2.0 and API churn.
- **lightningcss path:** shortest for value parsing, but you carry a large alpha dependency. I would not choose it.

A pragmatic route is to **start on simplecss, behind our own trait `StyleSource`**, and swap to cssparser + selectors if corpus testing shows enough books depend on selectors it lacks. I did not run such a corpus test.

### 2.3 Layering model (Readium CSS)

Readium CSS ([CSS06](https://github.com/readium/css/blob/master/docs/CSS06-stylesheets_order.md)) defines the order: `ReadiumCSS-before.css`, then the author's stylesheets (or `ReadiumCSS-default.css` for unstyled books), then `ReadiumCSS-after.css` with pagination, scroll and user settings. User settings override author rules through `!important` and CSS variables. Readium's classification of overrides ([CSS11](https://github.com/readium/css/blob/master/docs/CSS11-overrides_classification.md)):

- **Required, always applied:** paged/scrolled view, font-family, font-size.
- **Advanced, applied if offered:** line-height, text-align and hyphens, paragraph spacing and indent, letter-spacing, word-spacing, ligatures, ruby hiding, theme colours, image filters, columns, line length.

That matches the ticket's "USER > author > reading-system defaults". For a native engine, apply it as three origin buckets in the cascade, and treat each user-setting as a computed-value override that wins over author declarations. `!important` semantics are not needed inside our own cascade, because we control the ordering.

[CSS21](https://github.com/readium/css/blob/master/docs/CSS21-epub_compat.md) lists legacy items that real books still depend on: `@page` margins from old Adobe RMSDK, `@supports`, `-epub-*` prefixed properties, and others. The excerpt I read was truncated, so the full list is **unverified**; read it when finalising the allowlist.

---

## 3. Text shaping, line breaking, hyphenation (if we own layout)

| Crate | Version / date | Licence | Role |
|---|---|---|---|
| parley | 0.13.0, 2026-11-12 | Apache-2.0 OR MIT | Rich text layout: line breaking, bidi, alignment, selection. Built on **Fontique** (font enumeration and fallback), **HarfRust** (shaping), **Skrifa** (font reading, outlines) and **ICU4X** (segmentation, bidi, locale) ([README](https://github.com/linebender/parley)). MSRV 1.96. |
| fontique | 0.13.0, 2026-11-12 | Apache-2.0 OR MIT | System font enumeration. Platform-specific backends; check iOS/Android coverage before depending on it. **unverified** |
| harfrust | 0.16.2, 2026-11-27 | MIT | Pure-Rust HarfBuzz port, the successor to rustybuzz. |
| rustybuzz | 0.20.1, 2024-11-12 | MIT | Older shaper, effectively superseded by harfrust. Avoid for new work. |
| cosmic-text | 0.19.0, 2026-04-22 | MIT OR Apache-2.0 | Shaping (HarfRust), custom layout, swash rendering, fontdb fonts. Its README roadmap lists "Wrapping with indentation", "No wrapping" and "Ellipsize" as **not done** ([README](https://github.com/pop-os/cosmic-text)). Editor-oriented. Per its README, font fallback is complete on Linux/macOS/Windows and "other platforms may need to implement" it. |
| swash | 0.2.10, 2026-07-17 | Apache-2.0 OR MIT | Shaper and rasteriser. Used by cosmic-text. |
| unicode-linebreak | 0.1.5, 2023-07-25 | Apache-2.0 | UAX #14 only. Fine if we compose pieces ourselves. |
| icu_segmenter | 2.4.0, 2026-10-22 | Unicode-3.0 | UAX #14/#29 with CJK dictionary support via ICU4X. |
| hypher | 0.1.8, 2026-09-17 | MIT OR Apache-2.0 | Knuth-Liang hyphenation. Patterns embedded as automata, no deps, no std, no unsafe. 48 languages, about 1.1 MiB for all ([README](https://github.com/typst/hypher)). Maintained by the Typst team. |
| hyphenation | 0.8.4, 2021-08-19 | Apache-2.0/MIT | Same algorithm, also non-standard (Németh) hyphenation. Larger dictionaries (about 2.8 MB). **Stale since 2021.** |
| textwrap | 0.16.4, 2026-09-13 | MIT | Terminal-oriented wrapping. Not suitable. |

### Parley vs cosmic-text for a reader

- Parley's test suite contains snapshot tests for justification, `text-indent` (including RTL), floats, `word-spacing`, `letter-spacing`, ligature on/off, small-caps, vertical-align, per-style font-weight/width/variation axes, and trailing-nbsp behaviour (file names under `parley_tests/` in the repo tree). Its crate docs also mention inline boxes. That matches reader typography settings closely.
- I found **no hyphenation API** in either crate, by searching file paths and GitHub issues. **Treat as absent**, and plan to insert hyphenation break opportunities ourselves, either by supplying soft hyphens (U+00AD) or by splitting runs with hypher output. How cleanly parley accepts custom break opportunities needs a spike.
- Parley is an active Linebender project and its dependency stack (ICU4X, HarfRust, Skrifa) is the same one other Rust GUI toolkits are converging on. Churn is real: the repo has open work on a `parley_core` rewrite ([PR #634](https://github.com/linebender/parley/pull/634)) and recent closed reshaping work ([PR #908](https://github.com/linebender/parley/pull/908)). Pin versions.
- **Pagination is ours either way.** Neither crate does paged layout, widows/orphans or page breaks. Expect to run line layout per block, then flow lines into pages ourselves.
- Both are pure Rust. The font-discovery layer is where platform differences live. On Apple platforms the simplest route may be to bypass Fontique's enumeration and supply fonts explicitly (bundled fonts plus user-chosen files), which also gives reproducible layout. That is my suggestion, not a documented parley feature.

If we do **not** own layout (e.g. hand blocks to Core Text on Apple platforms), skip this section. That choice belongs to a separate ticket, and it trades portability for native shaping quality.

---

## 4. How established native readers handle EPUB CSS

### 4.1 crengine (CoolReader / KOReader)

- crengine is a native C++ DOM/XML/CSS ebook rendering library. Its header describes "a subset of CSS2 properties" ([cssdef.h](https://github.com/koreader/crengine/blob/master/crengine/include/cssdef.h)). It is **GPL v2**, so it is a design reference only and not reusable in our stack ([README.TXT](https://github.com/koreader/crengine/blob/master/README.TXT)).
- The KOReader fork's property table, read from `lvstsheet.cpp`, now covers far more than CSS2:
  - **Text:** `display, white-space, text-align(-last), text-decoration, text-transform, hyphens` plus `-epub-`, `-webkit-` and `adobe-hyphenate`/`adobe-text-layout` aliases, `text-indent, line-height, letter-spacing, direction, line-break, word-break, vertical-align, initial-letter`.
  - **Fonts:** `font-family/size/style/weight/stretch`, `font-variant-*`, `font-feature-settings`, `font-optical-sizing`.
  - **Box:** `width/height/min-/max-`, `margin*`, `padding*`, `border*` and radii, `background*`, `float, clear, box-sizing, visibility`.
  - **Lists and tables:** `list-style*`, `border-collapse, border-spacing, caption-side`.
  - **Pagination:** `page-break-*`, `break-*`, `orphans, widows`.
  - **Misc:** `ruby-position, content`.
  - **crengine-only:** `-cr-hint, -cr-only-if, -cr-apply-func`.
- Selectors supported: type, class, id, attribute, combinators, and pseudo-classes `root, dir, first-child, first-of-type, nth-child, nth-of-type, last-*, nth-last-*, only-*, empty, is, where, not`. Pseudo-elements: `::before ::after ::first-letter ::first-line`.
- At-rules seen in the source: `@font-face, @import, @media, @supports, @page, @charset, @namespace`. Others are parsed to be skipped. I did not verify which are acted on versus ignored, so treat this list as "recognised".
- **Why a subset:** crengine's own approach is to render by its own box model rather than a browser engine, so unsupported layout (grid, flex, transforms, animations) is silently dropped.
- **Reader-owned override of the author's CSS:** KOReader exposes "style tweaks", which are CSS snippets appended after the book's CSS ([css_tweaks.lua](https://github.com/koreader/koreader/blob/master/frontend/ui/data/css_tweaks.lua)). The list shows what readers choose to overrule: "Ignore publisher page margins", "Ignore all horizontal/vertical margins/padding", "Avoid publisher page breaks", "Ignore publisher orphan and widow rules", text alignment (left/justify, all or most elements), text direction, "Allow hyphenation on all text", "Ignore publisher line-break restrictions", "Disable common ligatures", ruby options, "Ignore publisher font families", "Ignore publisher font sizes", "Ignore publisher line heights", "Enforce steady line heights". So the common pattern is: honour author CSS by default, with per-property opt-outs for margins, page breaks, fonts, line-height, alignment and hyphenation.
- I did not find a first-party document stating *why* crengine chose its subset beyond the header comment above. The reasoning in this section is inference from the property list and the tweak list.

### 4.2 Other native readers

I did not survey Apple Books, Kindle, Thorium or Calibre's viewer, because they are closed source or webview-based. Readium's native toolkits (Swift/Kotlin) wrap web views, so they are not a webview-free precedent. **Not covered; no primary source gathered.**

### 4.3 Suggested allowlist, drawing on §2.3 and §4.1

This is a proposal, not a sourced result.

- **Honour (inline):** `font-style`, `font-weight`, `font-variant` (small-caps, ligature/numeric features), `text-decoration`, `vertical-align` (sub/super/baseline), `text-transform`, `letter-spacing` and `word-spacing` if the user setting is unset, `color` (only when no user theme overrides).
- **Honour (block):** `display` (block/inline/none/list-item/table family), `text-align`, `text-indent`, `margin-top/bottom` and shorthands (scaled or clamped), `page-break-*` / `break-*`, `float` (images and drop caps), `width`/`max-width` for images, `hyphens`, `white-space`, `direction`/`writing-mode` for RTL/CJK, `list-style-type`.
- **Reader-owned (ignore author):** `font-family`, `font-size` (keep relative `em/%` ratios, and ignore absolute sizes), `line-height`, left/right margins and padding (clamped by reader margins), `background-color` and `color` under a theme.
- **Ignore:** positioning, flex/grid, transforms, animations, `@media` queries other than `print`/`screen` handling, `@page` (except possibly legacy margins), pseudo-elements other than `::first-letter` and perhaps `::before/::after` simple `content`.

---

## 5. Maintenance and licence summary

| Crate | Last release | Licence | Status |
|---|---|---|---|
| roxmltree | 2026-10-24 | MIT OR Apache-2.0 | Active |
| quick-xml | 2026-08-22 | MIT | Active |
| html5ever / xml5ever | 2026-09 | MIT OR Apache-2.0 | Active (Servo). xml5ever labelled alpha. |
| cssparser | 2026-09-07 | MPL-2.0 | Active (Servo) |
| selectors | 2026-11-11 | MPL-2.0 | Active, with frequent breaking releases |
| lightningcss | 2026-07-20 | MPL-2.0 | Alpha |
| simplecss | 2025-01-06 | Apache-2.0 OR MIT | Slow. Small and stable. |
| parley / fontique | 2026-11-12 | Apache-2.0 OR MIT | Very active, with churn |
| harfrust | 2026-11-27 | MIT | Very active |
| cosmic-text | 2026-04-22 | MIT OR Apache-2.0 | Active |
| hypher | 2026-09-17 | MIT OR Apache-2.0 | Active |
| hyphenation | 2021-08-19 | Apache-2.0/MIT | Stale |
| epub (reference only) | 2026-11-01 | GPL-3.0-or-later | Do not link, because it would force GPL |
| rbook (reference only) | 2026-11-13 | Apache-2.0 | EPUB container/OPF parser; not a renderer |

## 6. Open questions to settle by spike

1. How many real-world EPUBs fail strict roxmltree parsing after entity pre-processing? Run a corpus.
2. Does simplecss's selector coverage hold up on a corpus of EPUB 3 stylesheets, or do we need cssparser + selectors?
3. Can parley accept externally computed hyphenation break opportunities, and can Fontique or an explicit font list cover iOS, macOS and later Android?
4. Pagination design (line flow, widows/orphans, floats across pages) is not provided by any crate here. It needs its own ticket.

## Sources

- crates.io API for all version, date and licence data (fetched 2026-11-28).
- roxmltree: https://github.com/RazrFalcon/roxmltree (README, docs/parsing.md)
- quick-xml: https://github.com/tafia/quick-xml
- html5ever / xml5ever: https://github.com/servo/html5ever
- cssparser: https://github.com/servo/rust-cssparser
- selectors: https://github.com/servo/stylo/tree/main/selectors
- lightningcss: https://github.com/parcel-bundler/lightningcss
- simplecss: https://github.com/linebender/simplecss (README, src/lib.rs, src/selector.rs)
- parley: https://github.com/linebender/parley
- cosmic-text: https://github.com/pop-os/cosmic-text
- hypher: https://github.com/typst/hypher, hyphenation: https://github.com/tapeinosyne/hyphenation
- Readium CSS docs: https://github.com/readium/css/tree/master/docs
- crengine: https://github.com/koreader/crengine (`README.TXT`, `crengine/include/cssdef.h`, `crengine/src/lvstsheet.cpp`)
- KOReader style tweaks: https://github.com/koreader/koreader/blob/master/frontend/ui/data/css_tweaks.lua
