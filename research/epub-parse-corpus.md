# Do real EPUBs break strict `roxmltree` parsing or `simplecss`? (ticket #14)

Date: 2026-11-29. Answers open spikes 1 and 2 of [the building-blocks survey](https://github.com/dimaportenko/ook/blob/research/xhtml-css-building-blocks/research/xhtml-css-building-blocks.md).
Everything here is measured by the harness in `research/epub-parse-corpus/harness/` (Rust, `roxmltree 0.21.2`, `simplecss 0.2.2`, `cssparser 0.38.0` as the reference tokenizer). The raw run is in `run-output.txt`; the corpus URLs are in `corpus.txt`. EPUBs were read in memory from the zip and never extracted or executed.

## Short answer

1. **XHTML: no xml5ever fallback is needed for v1.** 0 of 3,764 content documents (56 books) fail `roxmltree` after the entity pre-pass.
   - **Gotcha that matters more than entities:** `roxmltree::Document::parse` with default options **rejects every document that has a `<!DOCTYPE>`** (`Error::DtdDetected`). That was **2,545 of 3,764 documents (67.6 %)**, including every Project Gutenberg book. We must parse with `ParsingOptions { allow_dtd: true, .. }` (or strip the DOCTYPE in the pre-pass).
   - **The entity pre-pass was a no-op on this corpus.** 0 named HTML entities (`&nbsp;` etc.) occur anywhere in the 56 books. The pre-pass is unit-tested (`cargo test` in the harness: `&nbsp; &mdash; &hellip;` under an XHTML 1.1 DOCTYPE fail raw, pass after the pre-pass), but this corpus does not exercise it. See limitations.
2. **CSS: stay on `simplecss`; do not switch to `cssparser` + `selectors` for v1.** On 6,122 allowlisted declarations that ook would honour (non-print), `simplecss` loses 120 (2.0 %), and the loss is almost entirely **at-rule handling, not selector power**:
   - 64 decls inside `@supports` (all Standard Ebooks books), 25 inside `@media` with a condition such as `max-width` or `orientation` (ook ignores those by design), 5 inside plain `@media screen/all`.
   - Only **26 decls (0.4 %)** were lost to unsupported selectors, nearly all from `[epub|type~=…]` namespaced attribute selectors in IDPF demo books, plus 2 `:last-child`, 1 `:nth-child`, 1 `:target`.
   - **0 declarations were dropped inside a rule that simplecss kept, and 0 values differed** from the cssparser reference for allowlisted properties.
   - A cheap pre-step (unwrap `@media screen|all`, decide on `@supports`) removes most of the loss without a new parser.

## Corpus

56 EPUBs, 3,764 XHTML/HTML documents, 146 stylesheets (347 KB) plus 19 inline `<style>` blocks:

| Source | Books | Docs | Notes |
|---|---|---|---|
| Project Gutenberg (`pg*.epub`, via the pglaf mirror, plus one `-images` variant) | 20 | 507 | Current epubmaker output: XHTML with a DOCTYPE, 2 stylesheets each. |
| Standard Ebooks (EPUB 3, `source=download` URL) | 12 | 542 | Heavy modern CSS: `@supports`, `prefers-color-scheme`, `epub-type-*` classes. |
| IDPF `epub3-samples` 2023-07-04 release | 24 | 2,715 | Deliberately odd books: SVG spine, Japanese vertical, Arabic, MathML, bindings, media queries, embedded fonts, an O'Reilly accessible book. |

`corpus.txt` lists the 71 URLs attempted; 56 downloaded and passed `unzip -t`, and only those were analysed. 15 downloads failed (the PG mirror throttles and `gutenberg.org` itself returned 503 with `retry-after: 21600`): `pg-16 pg-2600 pg-1400 pg-205 pg-28054 pg-1661 pg-2701 pg-5200 pg-4300 pg-100 pg-3207 pgimg-1342 pgimg-11`, plus SE `the-raven` and `twenty-thousand-leagues`.

## 1. XHTML parsing

Method: for each `.xhtml/.html/.htm` in the zip, decode UTF-8 (BOM stripped), run `roxmltree` three ways: default options on raw text; `allow_dtd: true` on raw text; `allow_dtd: true` after the entity pre-pass (replace each `&name;` found in the HTML5 entity table, except the five XML ones, with numeric references).

| Config | Failing docs | of |
|---|---|---|
| default options, raw | **2,545 (67.6 %)**, all `DtdDetected` | 3,764 |
| `allow_dtd`, raw | 0 | 3,764 |
| `allow_dtd` + entity pre-pass | **0** | 3,764 |
| Docs where the pre-pass replaced anything | 0 (0 entities replaced in total) | |
| Non-UTF-8 docs | 0 | |

Every book with a DOCTYPE parses fine as soon as DTDs are allowed. `roxmltree` ignores external DTDs and resolves only internal entities, so allowing the DOCTYPE costs nothing.

**What this does and does not show.** The corpus is curated, well-formed, and EPUB 3-leaning. It says nothing about the long tail of commercial or self-published EPUB 2 files with `&nbsp;`, unclosed `<br>`, or encoding problems. The survey's probe already showed raw `&nbsp;` and unclosed `<br>` fail strict XML.

**Recommendation (decision 1):** no xml5ever/html5ever fallback for v1. Parse with `roxmltree` and `allow_dtd: true`, keep the entity pre-pass (cheap, tested), and surface a per-chapter error (offer plain-text extraction of that chapter) if a document still fails. Revisit when user bug reports show a failure class; the per-chapter error path should log the `roxmltree` error kind so we can count it.

## 2. CSS through `simplecss`

Method: tokenise every sheet with `cssparser` 0.38 into at-rules and qualified rules (recursing into `@media`/`@supports`), then for each rule that declares at least one **allowlisted property** (the issue #9 list: font-style/weight/size/shorthand, font-variant*, font-feature-settings, text-decoration, vertical-align, text-transform, letter/word-spacing, white-space, display, text-align(-last), text-indent, margin*/padding*/border* except radius/image/collapse/spacing, list-style(-type), hyphens and `-epub-`/`-webkit-` aliases, page-break-*/break-*, orphans/widows, direction) test:
- each comma-separated selector alone through `simplecss` (kept or dropped),
- the declaration block through `simplecss` (names dropped; values compared after lowercasing/whitespace normalising).

"Ook-wanted" excludes rules in `@media print/speech/other`, pseudo-element selectors (`::before`, `:first-letter`: cut in #9) and dynamic pseudo-classes. Counts are declarations, multiplied by selector count where a block was lost entirely.

| Metric | Count |
|---|---|
| Stylesheets analysed | 146 (+19 `<style>` blocks) |
| Rules `simplecss` produced | 4,211 (one per selector) |
| Top-level rule-selectors touching an allowlisted property | 3,865, of which **50 dropped** (1.3 %) |
| Allowlisted decls, screen/all or unconditional | **6,122** |
| Lost, ook-wanted | **120 (2.0 %)** |
| – inside `@supports` | 64 |
| – inside `@media` with a condition (`max-width`, `orientation`, `prefers-color-scheme`) | 25 |
| – inside `@media screen` / `@media all` | 5 |
| – unsupported selector | 26 (18 selectors) |
| – dropped inside a kept rule | **0** |
| Values that differ from the cssparser reference | **0** |
| `simplecss` panics | 0 |
| Books with ≥1 ook-wanted loss | 21 of 56 |
| … with ≥1 % / ≥5 % of their allowlisted decls lost | 19 / 8 |

Books at 0 loss: all 20 PG books (their two sheets are simple type/class rules) and 15 others. The books with ≥5 % loss are small IDPF test/demo books (`childrens-literature` 31 %, `childrens-media-query` 52 %, `georgia-cfi`, `jlreq-in-english`, `wasteland`) plus SE `hamlet` (10 %, the `td` drama layout under `@media all and (max-width: 400px)`) and `dracula`/`frankenstein` (5 %). Typical SE books lose 2–3 %, always the same `@supports` block (below).

### What is lost, with examples

- **`@supports`** (29 uses). `simplecss` skips the whole block. Standard Ebooks uses it as a gate: `@supports(font-size: 0){ section.titlepage h1, … { display: block } }` re-shows blocks that an earlier rule hides with `display: none` "for ADE". Ignoring the block leaves them hidden, which is how an old reader would render them. Other blocks gate `filter: invert()` (dark mode, not ours), `display: flex` for a centred dedication, `selector(::marker)`.
- **`@media`** (39 uses): 31 with conditions (`prefers-color-scheme`, `orientation`, `max-width`), 4 print/speech, 4 plain `screen`/`all`. `simplecss` skips them all. ADR/issue #9 says honour `screen`/`all` only, so the 5 lost decls in plain `@media screen|all` (e.g. IDPF `jlreq-in-english`: `ins { text-decoration: underline }`) are a real gap; the conditional ones are policy.
- **Namespaced attribute selectors**: `div[epub|type="chapter"]`, `span[epub|type~='pagebreak']`, `nav[epub\:type~='toc']`. 12 selectors in 3 IDPF books. Dropped because `simplecss` has no `@namespace`/`ns|attr` support (50 `@namespace` rules exist in the corpus) and `\:` escapes are unsupported.
- **Structural pseudo-classes**: `p:last-child`, `li:last-child` (2), `p > span:nth-child(even)` (1), `.biblioentry:target` (1). The corpus contains no `:not()`, `:is()`, `:where()`, or `^= $= *=` attribute selectors on allowlisted rules. Standard Ebooks styles through generated `epub-type-contains-word-*` classes instead.
- **Pseudo-elements** (`::before`, `::after`, `::marker`, `:first-letter`) are all dropped (32 selectors), which matches the #9 cut.
- `@font-face` appears 40 times and `@import` 8 times (1 level deep, IDPF `internallinks` and `wasteland`); `@page` 2.

### `simplecss` behaviours verified with `examples/probe.rs`

- `@media` blocks are skipped whole; `!important` is parsed.
- Property **names keep their case** (`FONT-STYLE` stays uppercase), type selectors do too, and `P.Foo` becomes `P[class~='Foo']`, so we should lowercase property names and type selectors before matching. Pseudo-classes are case-sensitive (`p:LINK` is dropped).
- `p ~ p`, `:not()`, `:nth-*`, `:first-of-type`, `:root`, `:empty` and `^= $= *=` attribute selectors are all dropped.
- Unsupported selectors drop the single selector in a comma list, not the whole rule.

**Recommendation (decision 2):** keep `simplecss` behind our own `StyleSource` trait for v1; **do not take on `cssparser` + `selectors`** (MPL-2.0, API churn, 2-3 weeks) on this evidence. Spend the effort on cheap handling around it:
1. Pre-split top-level `@media` blocks: for `screen`/`all` (no condition), feed the inner text to `simplecss` as normal rules, and drop the rest.
2. Decide a simple `@supports` rule (my suggestion: evaluate as true when the property is one we support, otherwise skip). It touches 1 pattern in 12 SE books.
3. Lowercase property names and type selectors.
4. Optional, low value: rewrite `[epub|type~=x]` and `[epub\:type~=x]` to `[epub-type~=x]` or similar before matching, if we ever want to honour them (3 of 56 books, all IDPF test content).
Switch parsers only if later bug reports show real books depending on `:not()`, `:nth-*`, `:last-child` or `^=`-style selectors on honoured properties: this corpus has 4 such rule-selectors out of 3,865.

## Limitations

- 56 books, curated and mostly well-formed; sample too small and too clean to bound failure rates for the long tail (Calibre conversions, self-published EPUB 2, Word exports). 13 candidate PG titles and 2 SE titles failed to download.
- Zero named entities in the corpus, so the pre-pass has only synthetic coverage. I could not find a free source of older entity-heavy EPUB 2 files in the time budget (gutenberg.org returned 503; the epub-testsuite repo listing was unreachable via the API).
- "Lost" counts are per declaration, per selector, and judged by the cssparser reference tokeniser plus my allowlist. They do not model cascade effects (a lost `display:none` can matter more than ten lost margins) or inline `style=` attributes (3,400 present, not analysed; they use the same declaration grammar).
- Selector classification is textual. The `:*-of-type` counter in `run-output.txt` includes two class names (`nth-of-type-5`), not real pseudo-classes.
- All documents were read as UTF-8; no non-UTF-8 documents were found, so charset sniffing is untested.
- XHTML parse errors beyond DTD and entities (unclosed tags, bad attributes) did not occur, so their handling is untested.

## Per-book results

`fail` columns are counts of failing documents. "Lost" is ook-wanted lost declarations.

| book | docs | fail (default opts) | fail (allow_dtd, no pre-pass) | fail (allow_dtd + pre-pass) | CSS sheets (+`<style>`) | allowlisted decls (screen) | lost, ook-wanted | % |
|---|---|---|---|---|---|---|---|---|
| idpf-accessible_epub_3 | 22 | – | 0 | 0 | 2+1 | 228 | 0 | 0.0 |
| idpf-childrens-literature | 3 | – | 0 | 0 | 2+0 | 45 | 14 | 31.1 |
| idpf-childrens-media-query | 2 | – | 0 | 0 | 2+0 | 25 | 13 | 52.0 |
| idpf-cole-voyage-of-life | 11 | – | 0 | 0 | 1+0 | 7 | 0 | 0.0 |
| idpf-epub30-spec | 11 | – | 0 | 0 | 1+0 | 160 | 1 | 0.6 |
| idpf-figure-gallery-bindings | 3 | – | 0 | 0 | 3+0 | 60 | 1 | 1.7 |
| idpf-georgia-cfi | 3 | – | 0 | 0 | 1+0 | 7 | 2 | 28.6 |
| idpf-haruko-ahl | 15 | – | 0 | 0 | 3+0 | 8 | 0 | 0.0 |
| idpf-hefty-water | 2 | – | 0 | 0 | 0+1 | 3 | 0 | 0.0 |
| idpf-indexing-for-eds-and-auths-3md | 23 | – | 0 | 0 | 1+0 | 654 | 0 | 0.0 |
| idpf-internallinks | 9 | – | 0 | 0 | 16+1 | 312 | 1 | 0.3 |
| idpf-israelsailing | 13 | – | 0 | 0 | 1+0 | 71 | 0 | 0.0 |
| idpf-jlreq-in-english | 160 | – | 0 | 0 | 2+0 | 99 | 5 | 5.1 |
| idpf-kusamakura-preview | 4 | – | 0 | 0 | 2+0 | 100 | 0 | 0.0 |
| idpf-linear-algebra | 94 | – | 0 | 0 | 2+0 | 188 | 0 | 0.0 |
| idpf-mahabharata | 2015 | – | 0 | 0 | 1+0 | 8 | 0 | 0.0 |
| idpf-moby-dick-mo | 144 | – | 0 | 0 | 1+0 | 128 | 0 | 0.0 |
| idpf-moby-dick | 144 | – | 0 | 0 | 1+0 | 128 | 0 | 0.0 |
| idpf-page-blanche | 11 | – | 0 | 0 | 1+0 | 3 | 0 | 0.0 |
| idpf-quiz-bindings | 3 | – | 0 | 0 | 2+0 | 28 | 1 | 3.6 |
| idpf-regime-anticancer-arabic | 4 | – | 0 | 0 | 1+0 | 16 | 0 | 0.0 |
| idpf-sous-le-vent | 14 | – | 0 | 0 | 1+13 | 359 | 0 | 0.0 |
| idpf-trees | 3 | – | 0 | 0 | 1+3 | 15 | 0 | 0.0 |
| idpf-wasteland-otf-obf | 2 | – | 0 | 0 | 3+0 | 16 | 1 | 6.2 |
| pg-1080 | 3 | – | 0 | 0 | 2+0 | 43 | 0 | 0.0 |
| pg-11 | 14 | – | 0 | 0 | 2+0 | 64 | 0 | 0.0 |
| pg-120 | 38 | – | 0 | 0 | 2+0 | 104 | 0 | 0.0 |
| pg-1232 | 38 | – | 0 | 0 | 2+0 | 71 | 0 | 0.0 |
| pg-1342 | 17 | – | 0 | 0 | 2+0 | 107 | 0 | 0.0 |
| pg-174 | 23 | – | 0 | 0 | 2+0 | 66 | 0 | 0.0 |
| pg-1952 | 3 | – | 0 | 0 | 2+0 | 48 | 0 | 0.0 |
| pg-2554 | 44 | – | 0 | 0 | 2+0 | 82 | 0 | 0.0 |
| pg-2814 | 18 | – | 0 | 0 | 2+0 | 66 | 0 | 0.0 |
| pg-345 | 32 | – | 0 | 0 | 2+0 | 93 | 0 | 0.0 |
| pg-35 | 19 | – | 0 | 0 | 2+0 | 65 | 0 | 0.0 |
| pg-46 | 5 | – | 0 | 0 | 2+0 | 49 | 0 | 0.0 |
| pg-55 | 27 | – | 0 | 0 | 2+0 | 65 | 0 | 0.0 |
| pg-64317 | 7 | – | 0 | 0 | 2+0 | 65 | 0 | 0.0 |
| pg-730 | 55 | – | 0 | 0 | 2+0 | 54 | 0 | 0.0 |
| pg-76 | 50 | – | 0 | 0 | 2+0 | 89 | 0 | 0.0 |
| pg-84 | 31 | – | 0 | 0 | 2+0 | 64 | 0 | 0.0 |
| pg-844 | 5 | – | 0 | 0 | 2+0 | 48 | 0 | 0.0 |
| pg-98 | 47 | – | 0 | 0 | 2+0 | 58 | 0 | 0.0 |
| pgimg-84 | 31 | – | 0 | 0 | 2+0 | 64 | 0 | 0.0 |
| se-arthur-conan-doyle-the-hound-of-the-baskervilles | 22 | – | 0 | 0 | 3+0 | 162 | 4 | 2.5 |
| se-bram-stoker-dracula | 36 | – | 0 | 0 | 3+0 | 218 | 12 | 5.5 |
| se-charles-dickens-great-expectations | 64 | – | 0 | 0 | 3+0 | 146 | 4 | 2.7 |
| se-fyodor-dostoevsky-crime-and-punishment-constance-garnett | 54 | – | 0 | 0 | 3+0 | 152 | 4 | 2.6 |
| se-h-g-wells-the-time-machine | 19 | – | 0 | 0 | 3+0 | 138 | 4 | 2.9 |
| se-herman-melville-moby-dick | 146 | – | 0 | 0 | 3+0 | 240 | 5 | 2.1 |
| se-jane-austen-pride-and-prejudice | 66 | – | 0 | 0 | 3+0 | 147 | 4 | 2.7 |
| se-mary-shelley-frankenstein | 39 | – | 0 | 0 | 3+0 | 186 | 10 | 5.4 |
| se-oscar-wilde-the-picture-of-dorian-gray | 27 | – | 0 | 0 | 3+0 | 148 | 4 | 2.7 |
| se-robert-louis-stevenson-treasure-island | 49 | – | 0 | 0 | 3+0 | 157 | 4 | 2.5 |
| se-t-s-eliot-poetry | 7 | – | 0 | 0 | 3+0 | 186 | 5 | 2.7 |
| se-william-shakespeare-hamlet | 13 | – | 0 | 0 | 3+0 | 209 | 21 | 10.0 |

