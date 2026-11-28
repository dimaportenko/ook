# Blitz as a future full-publisher-CSS-fidelity path (ticket 04)

Researched 2026-11-28 against Blitz `main` (HEAD 2026-11-27, workspace version `0.3.0-beta.6`, the latest GitHub release, a pre-release dated 2026-11-27) and the `anyrender` repo `main`.
Sources: the cloned repos (`Cargo.toml`, `README.md`, crate source), blitz.is/status/css, and roadmap issue DioxusLabs/blitz#119.

## Verdict: viable with caveats, as a later path only

Blitz is the only Rust-native engine with a real CSS cascade (Stylo), flex/grid/block/float layout (Taffy) and Parley text.
It can be embedded without Dioxus.
It lacks features EPUB readers depend on: multi-column/fragmentation, hyphenation, CSS counters, and inline-level vertical writing.
It is still beta.
That makes it a good target for the seam, but not a day-one engine.
The reader-owned typography plan stands.

## 1. Maturity and status

- The README calls Blitz **beta**: "can already render many popular no-JS websites... many bugs and missing features" (README Status).
- Version is `0.3.0-beta.6`, Rust edition 2024, MSRV 1.91 (workspace `Cargo.toml`).
- It depends on `winit =0.31.0-beta.4` and `dioxus 0.8.0-alpha.*`, both pre-release. The windowing crates (`blitz-shell`) carry those; `blitz-dom`, `blitz-paint` and `blitz-html` don't need them.
- Roadmap #119: 0.3 beta was "estimated Aug 2026" and is still in progress. 1.0 is undated.
- The 1.0 list still includes table layout, `position: sticky`, `line-clamp` and a richer accessibility tree.
- Core crates: `blitz-dom` (Stylo + Taffy + Parley, covering style, layout and events), `blitz-html` (parsing), `blitz-paint` (DOM to anyrender commands), `blitz-traits`, `blitz-net`, `blitz-shell` (winit window glue) (README Architecture).

## 2. CSS coverage (blitz.is/status/css), as it matters to EPUB

Supported:
- Block, inline, inline-block, flex, grid and `display: contents`. `float` and `clear` are marked supported on the status page, but in the crate floats sit behind the `floats` feature.
- Box model, borders and radius, backgrounds, `@font-face` (WOFF via `wuff`), `font-feature-settings` and `font-variant-*`.
- Text properties: `text-indent`, `text-align`, `text-align-last`, `white-space`, `word-break`, `overflow-wrap`, `letter-spacing`, `vertical-align`, `text-transform` (ICU), `text-decoration*`, `line-height`.
- Media queries, CSS variables and `calc()`.
- Basic `list-style-type`, and `<table>` emulated on CSS Grid (partial).

Missing or partial, and relevant to publisher CSS:
- **Multi-column**: `column-count`, `column-width`, `column-fill` and `column-rule` are all "Not supported". It is listed under "Backlog: Fragmented (paginated) layout, multi-column layout" in #119.
- **Fragmentation**: `break-before`, `break-after`, `break-inside`, `page-break-*`, `@page` and `box-decoration-break` are unsupported.
- **`hyphens`**: unsupported. `text-justify` and `line-clamp` are also unsupported.
- **Counters**: `counter-reset`, `counter-increment` and `content: counter()` are unsupported. `quotes` is unsupported, and `content` supports strings only.
- **`font-synthesis`**: ignored. Italics are always synthesised when no italic face exists, so publisher `font-synthesis: none` is lost.
- **`writing-mode`**: partial. It works for block-level layout only, not inline or text layout, and needs the `writing-mode` crate feature. `text-orientation` and `unicode-bidi` are unsupported, and `direction` is box-level only. Vertical Japanese text and ruby (backlog) therefore can't be done.
- **Other**: `overflow: auto` is unsupported, `position: sticky` is in progress, and 3D transforms are unsupported. SVG presentation properties (`fill`, `stroke`) can't be styled from CSS.

Verdict on coverage: covers most reflowable-EPUB CSS (typography, floats, tables, images, `@font-face`), but not paginated multi-column layout, hyphenation, CSS counters or vertical text.

## 3. XHTML handling

- `blitz-html` depends on both `html5ever` and `xml5ever` (`packages/blitz-html/Cargo.toml`).
- `HtmlDocument::from_xml()` parses as XML (`html_document.rs:50`).
- `from_html()` sniffs XHTML from an `<?xml` prolog, an XHTML doctype, or an `xmlns="http://www.w3.org/1999/xhtml"` on the root (`html_sink.rs:78-105`).
- EPUB content documents are XHTML, so we would call `from_xml` explicitly.
- Open question: strict XML parsing may error on malformed chapters. Test against real-world EPUBs to see whether it recovers.
- `epub:type` and namespaced attributes were not checked.

## 4. Embedding in a non-Dioxus app (wgpu / offscreen)

Blitz is layered so it can be driven headlessly:

1. `blitz_html::HtmlDocument::from_xml(...)` parses a chapter (EPUB resources can be loaded through the `blitz-traits` network provider).
2. `doc.set_viewport(Viewport)` then `doc.resolve()` runs Stylo style resolution and Taffy/Parley layout (`document.rs:2413`).
3. `blitz_paint::paint_scene(&mut impl PaintScene, &mut BaseDocument, scale, width, height, x_off, y_off)` pushes draw commands into any `anyrender::PaintScene` (`blitz-paint/src/lib.rs:45`).
4. The `anyrender` traits are a thin abstraction: `PaintScene` (draw commands), `WindowRenderer` and `ImageRenderer`.
5. Backends: `anyrender_vello` (wgpu), `anyrender_vello_gpu`, `anyrender_vello_cpu`, `anyrender_skia`, `anyrender_tiny_skia`, plus `anyrender_serialize`.

Three ways to get pixels into Rune's surface:

- **CPU buffer**: `anyrender::render_to_buffer::<VelloCpuImageRenderer, _>(...)` returns RGBA8 (used in `apps/browser/src/capture.rs`). Upload it as a texture in Rune. Simple and works on any platform, but costs CPU per page.
- **GPU texture, anyrender-owned device**: `anyrender_vello` calls `render_to_texture` internally. `VelloWindowRenderer` and `VelloImageRenderer` use `wgpu_context::DeviceHandle`. `DeviceHandle` can be created from an existing device or adapter (confirm the exact constructor). Rune uses wgpu `~30.0.1` and Blitz and anyrender use wgpu 30, so versions match.
- **Own `PaintScene` implementation**: because `blitz-paint` only needs `PaintScene`, we could implement it directly on Rune's renderer, or serialise via `anyrender_serialize`, with no vello dependency. This is the cleanest seam but the most work.

Caveats:
- There is no ready-made "render into a caller-provided `wgpu::Texture`" API. The `wgpu_texture` example goes the other direction, embedding custom wgpu content inside Blitz.
- Sharing Rune's device with Blitz's renderer needs a small adapter or upstream PR.
- **Version skew**: Rune pins `parley 0.12` and `taffy 0.15`, while Blitz uses `parley 0.13` and `taffy 0.16`. Rune also vendors patched copies of `parley_engine`, `wgpu-hal` and `naga`. Two parley/taffy versions can coexist in one binary, but nothing should pass types between them. Fonts or text shaping shared between Rune and Blitz would have to cross as bytes. Rune's vendored patches would not apply to Blitz's parley.

## 5. Pagination

- There is **no fragmentation or multi-column support** (see section 2). It is listed in the backlog with no date.
- Practical approaches, in order of cost:
  1. **Scroll-snap-style paging**: lay out the chapter as one tall flow at page width, then slice the paint output at page-height offsets. `paint_scene` takes `x_offset` and `y_offset` and a viewport size, so rendering page N is a vertical offset. The weakness is that lines, images and tables can be cut at page boundaries. Mitigate by walking the layout tree (blitz-dom exposes node positions) and choosing break points between line boxes or blocks. This is what many simple readers do.
  2. **Horizontal-column emulation**: render a wide virtual viewport and slice horizontally. This gives no true column balancing and the same cut problem.
  3. **Upstream or fork** fragmentation. This is a large engine feature (Taffy fragmentation) and not realistic for us.
- `break-inside: avoid` and `orphans`/`widows` from publisher CSS would be ignored under 1 and 2 unless we implement them ourselves on the layout tree.

## 6. Selection, hit testing, accessibility

- **Hit testing**: `BaseDocument::hit(x, y)` and `element_from_point` (`document.rs:1853-1864`) return element nodes. Text positions come from Parley.
- **Selection**: `set_text_selection`, `extend_text_selection_to_point`, `get_text_selection_ranges` and `clear_text_selection` exist (`selection.rs`, `document.rs:2958-3111`). Highlights are painted by `blitz-paint`. The roadmap lists selection and `user-select` for "desktop platforms" in 0.3.
- **Accessibility**: `BaseDocument::build_accessibility_tree()` returns an AccessKit `TreeUpdate` (`accessibility.rs`), feature `accessibility`. The roadmap lists "richer accessibility tree", "text layout / text input" and "handling accessibility events" under 1.0, so it is basic today.
- **If embedded in Rune**: Rune would own the window, so it would have to forward events (pointer, scroll) into the Blitz document and merge Blitz's AccessKit subtree into Rune's tree.
- **Reader features** (annotations, search highlights): a CFI to DOM position to rect mapping would be ours to build on `blitz-dom`'s node and layout APIs. They are not provided out of the box.

## 7. iOS / Android

- Roadmap 0.3 lists "Mobile (Android/iOS) support #323". The browser app downloads page lists Android builds, and iOS is not in its list (Windows, macOS, Linux, Android).
- `blitz-shell` and `dioxus-native` have `cfg(target_os = "ios" | "android")` code paths (`android-activity`, an iOS redraw workaround), so mobile paths exist.
- If we embed `blitz-dom` + `blitz-paint` + a renderer ourselves, mobile support is a function of wgpu/vello (and Rune), not `blitz-shell`. We would not use `blitz-shell`.
- System fonts via `parley/system` (the `system-fonts` feature) may be unavailable or differ on mobile. EPUB `@font-face` plus bundled fonts reduce the dependence. CJK on Apple platforms was a listed fix.
- Not verified here: an actual iOS build.

## 8. Dependency weight and binary size

- Not measured. I did not build it.
- Known heavy parts: Stylo (the Servo style engine, large), html5ever/xml5ever, Taffy, Parley, vello or vello_cpu, usvg, `icu_casemap` with compiled data (default feature `text-transform-icu`), `image`.
- Feature flags allow trimming: `blitz-dom` has `default = [svg, woff, accessibility, system-fonts, file-input, custom-widget, text-transform-icu]`.
- Skip `blitz-net`/reqwest, `blitz-shell`/winit and the Dioxus crates if embedding at the `blitz-dom` level.
- Expect Stylo to add several MB to a release binary. Measure with `cargo bloat` during a spike.
- Rune already includes wgpu, parley and taffy, so those are shared in kind (but not necessarily version).

## 9. Licence

- Blitz is dual-licensed MIT OR Apache-2.0 (`Cargo.toml` `license`, README License).
- `stylo_taffy` is additionally MPL-2.0.
- Stylo itself is MPL-2.0 (a Servo crate). MPL is file-level copyleft and fine for static linking in a closed app as long as modified MPL files are shared. Confirm `docs/licensing.md` and `cargo deny` output at adoption.

## 10. Implications for the seam

Design the reader's rendering boundary so a chapter can be provided either way:
- **Reader-owned typography (v1)**: our own layout using Parley, emitting glyph runs to Rune.
- **Blitz (later)**: an XHTML chapter plus its CSS and resources goes in. The out side is a `PaintScene`-style draw list or a texture, plus hit-test, selection and rect-for-range queries.

Specifically, the seam should expose:
1. Page/viewport size in, and "list of pages or a scroll extent" out. Pagination stays on our side.
2. A draw-list or texture result per page.
3. Queries: point to text position, range to rects, element to rect (for CFI, search, annotation).
4. Resource loading callbacks (EPUB zip entries) rather than URLs.

## Risks and next spike (if pursued)

1. Feed 10 real EPUB chapters through `from_xml` + `resolve()` + `render_to_buffer` and compare against reference rendering. This checks XHTML robustness and fidelity.
2. Prototype page slicing at line boundaries from the layout tree.
3. Measure binary size, and check that a second parley/taffy version builds alongside Rune's.
4. Check the cost of getting Rune's wgpu device into `anyrender_vello` (`DeviceHandle`), or writing a Rune-side `PaintScene`.

## Sources

- https://github.com/DioxusLabs/blitz: `README.md`, `Cargo.toml`, `packages/blitz-dom`, `blitz-paint`, `blitz-html`, `blitz-shell`
- https://blitz.is/status/css
- https://github.com/DioxusLabs/blitz/issues/119 (roadmap)
- https://github.com/DioxusLabs/anyrender: `README.md`, `crates/anyrender/src/lib.rs`, `crates/anyrender_vello`
- https://github.com/anomalyco/rune `Cargo.toml` (wgpu/parley/taffy versions)
