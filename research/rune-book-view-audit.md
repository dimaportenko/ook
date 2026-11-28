# Rune capability audit for a native EPUB book view

Ticket: `.wayfinder/native-rewrite/02-rune-book-view-audit.md` (question 02).

**Question.** Can Rune (`github.com/anomalyco/rune`, `dev` branch) host a paginated EPUB book view and the rest of the reader app?

**Source.** Shallow clone of `dev` at `e9233e3881e2eb7e6de2e6f54c9b84bc637bf68b` (commit dated 2026-11-28), read only. No build scripts or tests were run. Every claim below was read from source or docs at that revision. **Nothing was executed or rendered**, so "supported" means "documented and present in source", not "verified to look right".

Paths are relative to the Rune repo root (`rune/` below means `crates/rune/`).

Status legend: **supported** / **partial** / **missing** / **unknown**.

---

## 1. Verdict

Rune is a serious, fast-moving, text-capable GPU UI framework. Its app-level features are a strong fit for the non-book parts of the reader: scrolling lists, text input, markdown chat, popovers, dialogs, accessibility, headless tests. It supports Android.

For the **book view itself** it has three real gaps:

- **Per-span typography is thin.** A `Span` only carries weight, italic, size, colour, underline, background and a mono flag. There is no per-span family, letter-spacing or small caps (see 2.1).
- **There is no hyphenation** (see 2.2).
- **Pagination needs the low-level text API.** A paginated view has to be built on `rune_text::TextSystem` and a parley `Layout<Ink>`. That path is public but largely `#[doc(hidden)]`, undocumented and unstable (see 3).

Other points:

- **Selection.** Cross-paragraph selection and reading the selected string are well covered (see 4).
- **Platforms.** iOS is only an embedding host, with no packaged app path (see 8).
- **Maturity.** Rune is explicitly pre-release with no releases (see 10).

---

## 2. Rich text

### 2.1 Per-span styling

| Capability | Status | Evidence |
|---|---|---|
| Per-span weight | supported | `Span::weight`, `Span::bold` in `crates/rune-text/src/layout/span.rs:12-50` |
| Per-span italic | supported | `Span::italic` (family's italic face or synthetic oblique), `span.rs:12-30,45` |
| Per-span size | supported | `Span::size`, `span.rs:25-27,63` |
| Per-span colour | supported | `Span::color`, `span.rs:67` |
| Per-span underline | supported | `Span::underline(Color)`, `span.rs` (and `El::overline`, strikethrough noted in `rune/README.md:446-457`) |
| Per-span background (rounded, padded) | supported | `Span::bg(color, pad)`, `span.rs` |
| Per-span **family** | **missing** (`mono: bool` only) | `Span` has `mono: bool` and no family field, `span.rs:12-24`. The README says "per-range weight, colour, family" (`rune/README.md:446`), but the struct only offers mono vs not. |
| Per-span **letter-spacing** | **missing** | Not in `Span`. `tracking` is in `TextStyle` (whole element): `crates/rune-core/src/tok.rs:63-80`. |
| Per-span **small caps** | **missing** | No `smcp`, `c2sc` or small-caps symbol anywhere in `crates` (grep of `.rs` files). `TextStyle::features: &'static str` (`tok.rs:73-76`) feeds `parley::FontFeature::parse_css_list` in `crates/rune-text/src/layout/shape.rs:209`. So `'smcp' 1` is achievable **per whole element** if the font has the feature. |
| Per-element family, weight, size, line height, tracking, italic, OpenType features/variations | supported | `TextStyle`, `tok.rs:63-80`; line height is absolute points (`tok.rs:67`) |
| Text case transform (upper/lower) | supported | `El::text_case`, `rune/src/el/text.rs:1230-1238`. Casing is `str::to_uppercase`, so it is not small caps. |
| Superscript/subscript, vertical-align, per-span font-features, `text-transform: capitalize` | missing / unknown | Not found in `Span` or `El`. |

**EPUB implication.**

- An EPUB paragraph with mixed fonts, small-caps leads or letter-spaced runs cannot be expressed as one `rich()` element.
- The workaround is to split a paragraph into several inline segments or `El::inline` boxes. That breaks wrapping, selection and justify across them.
- Alternatively, extend rune-text (rune-text lives in this workspace, but we would need to carry a fork).
- `Span.size` and `Span.italic` do cover the common cases (`<em>`, `<i>`, `<small>`, `<sup>` approximated with a smaller size).
- Spans may overlap and are flattened (`rich()` calls `flatten_spans`, `rune/src/el.rs:462-473`), so nested inline tags (`<b><i>`) work.

Other inline-level features that help:

- Per-range **links** (`El::link(Link::new(range, id))`, `rune/src/el/text.rs:785`; `Link` in `span.rs:595-616`) with hover, pressed and focus looks, plus `on_link`, `on_link_secondary` and `on_link_hover`. These are good for EPUB `<a href>` footnote and internal links.
- Inline icons and images (`inline_icon`, `inline_image`; see 5).
- Inline interactive boxes: `El::inline(at, InlineBox, child)` reserves an atomic inline-block slot (`rune/src/el/pills.rs:244`).

### 2.2 Paragraph layout

| Capability | Status | Evidence |
|---|---|---|
| Alignment (start/center/end) | supported | `El::align(Align)`, `rune/src/el/text.rs:1185` |
| **Justify** | supported | `El::justify()`, `text.rs:1243`. It maps to `parley::Alignment::Justify` when `wrap && justify` (`crates/rune/src/runtime/commit/text_layout.rs:63`). The doc says the last line and unwrapped text keep `align`. |
| First-line indent / hanging indent (`text-indent`) | supported | `El::text_indent(points)`, `text.rs:1267`; the doc follows CSS `text-indent` and mirrors in RTL |
| Absolute line height, `max_lines`, truncate | supported | `tok.rs:67`; `El::max_lines`, `text.rs:686` |
| RTL / bidi / base direction | supported | `RichLayoutOptions::direction`, `crates/rune-text/src/layout/rich.rs:72-122`; `El::dir` |
| `wrap_anywhere` (overflow-wrap) | supported | `rich.rs:95-101` |
| Balanced "pretty" wrapping | partial | `set_pretty_wrap`, Chromium-style last-lines scoring (`crates/rune-text/src/layout/pretty.rs:1-30`). It is off when `justify` is on (`rune/src/el/text_spec.rs:375`). |
| **Hyphenation** (automatic or `&shy;`) | **missing** | No hyphenation code in `crates/rune-text`, `crates/rune`, or `rune-core` (grep for `hyphen`). The vendored `parley_engine` only has a zero-width soft-hyphen shaping test (`vendor/parley_engine/src/shape/shaped_text.rs:687-717`). The line breaker is ICU `LineSegmenter` plus parley's (`pretty.rs:8`). I found no code that inserts a visible hyphen at a break. |
| CSS-like paragraph margins/spacing | supported (via layout) | Taffy flex/grid layout; `El` padding and margins (`rune/README.md:34-47`) |
| Widows/orphans, `page-break-*`, multi-column, CSS Regions | missing | Not present; this is app logic in a paginated view |
| Drop caps, floats, `float`/`shape-outside` | missing | Not present (flex/grid only; no float, `rune/README.md:47` lists what Taffy features are not exposed) |

**EPUB implication.** For justified text without hyphenation, narrow columns will have ugly rivers. We would need to insert soft hyphens ourselves (pre-hyphenate with a Rust crate such as `hyphenation`, then handle break-time hyphen glyph insertion). The soft-hyphen-as-break-with-visible-hyphen behaviour is unverified and probably needs a rune-text change.

---

## 3. Text measurement and pagination

This is the make-or-break area for a paginated book view.

| Capability | Status | Evidence |
|---|---|---|
| Measure rich text (width, height) at a given wrap width | supported | `rune_text::measure(text, spans, style, max_width) -> (w, h)`, `crates/rune-text/src/measure.rs:406`; `measure_with(.., RichLayoutOptions)`, `measure.rs:439`. The doc says it is "as the runtime will lay it out". |
| Min/max-content widths | supported | `measure::content_widths`, `measure.rs:524` |
| Line count / line byte ranges + baselines | partial | `measure_lines(text, style, max_width) -> Vec<(Range<usize>, baseline)>` (`measure.rs:413`) is `#[doc(hidden)]`, takes **no spans** and no inline boxes. |
| Full parley layout (line boxes, glyph positions) | partial (public but low-level) | `TextSystem::layout_rich_with(text, spans, style, scale, max_width, RichLayoutOptions) -> Rc<parley::Layout<Ink>>`, `crates/rune-text/src/layout/rich.rs:153`. `TextSystem` is `pub` (`crates/rune-text/src/lib.rs:309`) with `TextSystem::new(fonts, families)` (`lib.rs:435`); rune-text is described as "GPU-free". The app can iterate parley `Layout::lines()` for each line's `text_range()`, `metrics()` and glyph runs. `rune::text` re-exports all of rune-text (`rune/src/text.rs:4`: `pub use rune_text::*`). The app needs a matching `parley = "0.12"` dependency (workspace pins `parley = 0.12`, `Cargo.toml:236`). |
| Line boxes of a byte range | supported (hidden) | `range_boxes(layout, a, b, pill_boxes)`, `crates/rune-text/src/layout/cursor.rs:502` (`#[doc(hidden)]`) |
| Cursor/hit-test on a layout | supported (hidden) | `cursor_from_point`, `cursor_geometry`, `line_edge`, `move_line` (`cursor.rs:185-471`; re-exported at `lib.rs:111-119`) |
| Window point to byte offset in rendered text | supported | `Tx::text_offset_at(key, x, y, f)`, `Runtime::text_offset_at`, `rune/src/runtime/elements.rs:607` |
| Per-line queries on the **drawn** element | partial | `Tx::text_line` / `Runtime::text_line` work for **text fields only** (`rune/src/runtime/api.rs:572-595`: "not a text field → None"). `ElementInfo` exposes `text_cut`, `wrap`, `rect` (`rune/README.md:4466-4476`). |
| Position text pre-measured by the app (invisible selectable layer over externally painted glyphs) | supported | `PositionedText` (`crates/rune-text/src/positioned.rs`), built for PDF-page style apps |
| Layout cache / reuse of shaped text across widths | supported | "layouts are cached by a hash… a width not cached re-breaks a cached layout of the same text and style rather than shaping again" (`crates/rune-text/src/lib.rs:1-10`) |

**How a paginated view would be built on Rune.** Flow the chapter into fixed-size pages as follows:

1. Build a `TextSystem` (or use `measure`).
2. Lay out each paragraph at the column width with `layout_rich_with`.
3. Walk parley lines and split paragraphs at line boundaries until the page height is filled.
4. Render each page as a `col()` of `rich()` elements clipped to the page. Each page-fragment is a byte sub-range, so it needs span rebasing.

Risks:

- `layout_rich_with` is the same engine the runtime uses, but it is not the documented app-facing API. It returns a parley type, so the app must track Rune's parley version.
- Splitting a paragraph across pages means re-slicing text and spans by line byte-range. Selection and copy across a page break then needs `selection_group` (see 4), which handles multiple texts in tree order.
- Inline boxes (`InlineBox`) have a separate layout path (`layout_inline_with` is `pub(crate)`, `rich.rs:~200`). `measure_inline` is public, but giving line ranges for inline-box paragraphs is not exposed.

---

## 4. Selection and link hit-testing

Cross-paragraph selection is Rune's strongest match for a reader.

| Capability | Status | Evidence |
|---|---|---|
| Drag-select static, app-drawn text | supported | `text(..).selectable(true)`; drag, double-click word, triple-click paragraph, shift-click extend (`rune/README.md:2457-2469`) |
| **Selection across multiple paragraphs** | supported | `El::selection_group(true)`: "a drag crosses from one into the next in tree order… Cmd+C joins them with a newline" (`rune/README.md:2471-2480`) |
| Across virtualized/unbuilt rows | supported | Selection collection across unbuilt `virtual_rows`, capped at 10,000 rows / 4 MiB, with `truncated()` (`rune/README.md:2531-2535`); caret-browsing across them (`2508-2519`) |
| **Read the selected string** | supported | `tx.text_selection()` returns `TextSelection` with `text()`, per-text key/path/byte range, `is_whole()`; `Runtime::text_selection()`/`selected_text()` (`rune/README.md:2524-2535,2562`) |
| Set the selection from code | supported | `tx.select_text(key, range)`, `select_all_text`, `clear_text_selection` (`2536-2540`) |
| Selection-change callbacks | supported | `El::on_selection_change` (`2548-2554`) |
| Custom copy payload | supported | `El::selection_copy` (`2542-2546`) |
| Custom selection colour | supported | `El::selection_color` (`2522`) |
| Exclude bytes from copy | supported | `El::uncopied(range)` (`2477`) |
| Keyboard caret browsing in read-only text | supported | `El::caret_browsing(true)` (`2508`) |
| Links inside selectable text | supported | link inside it keeps pointing hand and opens on click (`2463-2464`); `Link`, `on_link` (`rune/src/el/text.rs:785-830`) |
| Link hit-testing / rects | supported | `Markdown::on_link_hover` reports URL and hit line box (`rune-kit/README.md:495-497`); `Runtime::link_boxes_for` (`rune/src/runtime/elements.rs:595`) |
| Selection survives streaming appends | supported | `rune/README.md:2468-2469` |
| Touch selection handles, magnifier, toolbar | supported on **Android**, unknown on iOS | `changelog/unreleased/2026-11-28-android-text-selection.md`; `rune/src/platform/android/selection.rs`. Nothing found for iOS. |
| Highlights (search results etc.) | supported | `TextHighlight`s; `markdown::find` (`rune-kit/README.md:566-569`) |

**EPUB implication.**

- Reading selected text for a "highlight/annotation" feature is supported, but only as `(text key, byte range)` per text.
- Mapping that to an EPUB CFI means the app owns the chunk-to-DOM mapping.
- `selection_group` requires all texts to be mounted, or `virtual_rows`, to be sound. A page-based view that mounts only one page cannot select across pages except through the unbuilt-row path.

---

## 5. Images and custom drawing

| Capability | Status | Evidence |
|---|---|---|
| Block images | supported | `El::pixels(&Pixels)`, `pixels_fit(.., SurfaceFit::Fit/Fill)`, `rune/README.md:3031-3110` |
| Decode PNG/APNG, JPEG, GIF, WebP, BMP, ICO, AVIF (feature), SVG/SVGZ (resvg) | supported | `ImageCache::load` etc. (`rune/README.md:3060-3070`; `crates/rune-image/Cargo.toml:9-37`) |
| EXIF orientation, ICC to sRGB, downscale-on-decode, mips | supported | `rune/README.md:3071-3096` |
| Image from URL on native | missing (by design) | "Rune has no HTTP client, so fetch remote bytes yourself and call `load`" (`rune/README.md:3099-3101`). Fine for EPUB, where bytes come from the zip. |
| **Inline image on the baseline** | supported | `El::inline_image(range, InlineImage::new(pixels, width, ascent, descent))`, `rune/src/el/pills.rs:164`. A line grows to fit; an image too wide moves to the next line. |
| Inline icon | supported | `El::inline_icon`, `pills.rs:129` |
| Inline arbitrary element | supported | `El::inline(at, InlineBox, child)`, `pills.rs:244` |
| Custom vector drawing (paths, SVG path data, fills, strokes) | supported | `El::shape(Shape)`, `canvas(shape)`, `Path::from_svg` (`rune/README.md:93-108`) |
| Custom GPU pass / compositor | supported | `Compositor` hook (`rune/README.md:3550`); `NativeSurface` (3164) |
| Image decode off the UI thread | supported | decode worker pool up to 4 threads (`rune/README.md:3077-3079`) |
| CSS-like float/wrap-around images, `object-fit` other than fit/fill | missing | no float (see 2.2) |

---

## 6. Runtime-loaded fonts (EPUB-embedded fonts)

| Capability | Status | Evidence |
|---|---|---|
| Register font bytes at runtime | **supported** | `rune_text::add_font(bytes: impl Into<Arc<[u8]>>) -> Vec<String>` (family names), `crates/rune-text/src/fonts/full_faces.rs:159`; TTF, OTF, TTC and variable fonts; ≤ 64 MiB; dedups by hash; no file I/O; picked up by every `TextSystem` and `measure` immediately (`full_faces.rs:119-145`). Reachable as `rune::text::add_font`. There is an integration test `crates/rune/tests/add_font.rs`. |
| Startup-embedded fonts | supported | `AppSpec::fonts`, `AppSpec::families = (sans, mono)` (`rune/README.md:458-459`) |
| Select a registered family | supported | `Family::Named(&'static str)` (`crates/rune-core/src/tok.rs:30-33`); `Tx::set_font_families` / `Runtime::set_font_families` (`full_faces.rs:131-134`) |
| Obfuscated EPUB fonts | n/a (app) | De-obfuscate (IDPF/Adobe) in our code, then call `add_font`. |
| WOFF/WOFF2 | unknown | Doc names TTF/OTF/TTC; no WOFF decoding seen. EPUB 3 allows WOFF, so we may need to convert. |
| `Family::Named` needs `&'static str` | partial | Dynamic family names from an EPUB must be leaked (`Box::leak`) or interned. |
| **Per-span family** | missing | See 2.1; family is per element, not per `Span`. A font-family change inside a paragraph needs a separate element. |
| `@font-face` weight/style matching | partial | Handled by parley/fontique family matching on registered faces; not tested here. |
| Fallback fonts | supported | System fonts, plus script fallbacks (`rune/README.md:4231-4245`: `RUNE_SYSTEM_FONTS=off` loads none). Set the flag for reproducible metrics. |

---

## 7. Accessibility (AccessKit) for long text

| Capability | Status | Evidence |
|---|---|---|
| AccessKit integration | supported | UIA (Windows), NSAccessibility (macOS), AT-SPI (Linux), DOM mirror (web) (`rune/README.md:4017-4023`) |
| Android TalkBack / iOS VoiceOver | **unknown / not documented** | The accessibility section lists Windows, macOS, Linux and web only. There is `rune/src/platform/android/a11y.rs`, but I did not read it. I found no iOS a11y bridge. |
| Text nodes expose line text with character positions | supported | Text field value, caret, selection and each line's characters (`rune/README.md:4032-4034`); `Role::TextRun` chunks of ≤ 255 chars (`crates/rune/src/a11y/`, `positioned.rs:26`) |
| Caret/selection published for read-only selectable text | supported | caret browsing "publishes the caret and selection to AccessKit" (`rune/README.md:2518-2519`) |
| Virtual lists | partial | "expose their mounted rows only" (`rune/README.md:4062-4063`). A screen reader sees only the mounted pages or rows. |
| Free until asked | supported | tree built only when an assistive client attaches (`rune/README.md:4025-4028`) |
| Tests | supported | `Runtime::accessibility_json/tree/action` (`rune/README.md:4069-4072`) |

---

## 8. Platform status

| Platform | Status | Evidence |
|---|---|---|
| **macOS** | supported, primary | Native Metal backend default; CoreText-matched glyph raster; native menus, tray, and so on (`rune/README.md:139-199`); `macos-tests.yml` CI |
| **Linux** | supported | X11 + Wayland (`rune/src/platform/{x11,wayland}`); needs `libxkbcommon`, `libwayland-client` dev packages; no Vulkan driver falls back to CPU painter (`rune/README.md:4180-4202`). CI only runs `cargo check -p rune -p rune-kit` on `ubuntu-latest` (`.github/workflows/check.yml`), i.e. a compile check, not pixel tests. |
| **Windows** | supported | DX12 / DirectWrite paths (not in scope here) |
| **Android** | **supported (early)** | `ANDROID.md`: Kotlin host (`RuneActivity`/`RuneView`) over `ANativeWindow` via JNI; Vulkan/GLES; insets, IME-aware keyboard inset, Back routing, SAF document picker, clipboard. CI builds `android-hello` APK for `aarch64` and `x86_64` (`.github/workflows/android.yml`). Examples: `examples/android-hello`, `examples/android-gallery`. Touch selection handles and toolbar landed 2026-11-28 (`changelog/unreleased/2026-11-28-android-text-selection.md`, the same day as the commit I read). Build recipe: `bash scripts/android-run.sh` (needs SDK, NDK, `kotlinc`, `keytool`; no Gradle). Android a11y and IME are present as source (`platform/android/{a11y,ime_window,editor}.rs`) but unverified by me. |
| **iOS** | **partial: embedding host only** | `rune` builds for `aarch64-apple-ios` and `-ios-sim` (`changelog/unreleased/2026-10-30-ios-embed.md`). The entry point is `embed::LayerHost::from_core_animation_layer`, a `CAMetalLayer` hosted by a caller-written Swift/UIKit view with its own `CADisplayLink` (`rune/src/platform/embed.rs:1-3`; `ARCHITECTURE.md:117`). Metal backend runs on the simulator (`2026-10-31-metal-ios.md`). **No in-repo iOS app, Xcode project, or packaging script** (searched `*.swift`, `*.xcodeproj`, `Info.plist`: only unrelated macOS Swift probes). `rune/README.md:1013` says URL links on iOS "isn't wired yet (winit owns the scene delegate)". Native iOS text input (`UITextInput`, IME, soft keyboard) is listed as a *target and riskiest area* in `PLAN.md:27,221,538`, with no iOS implementation found, so iOS text fields are **unknown / likely missing**. Physical-device hot reload is unsupported (`rune/README.md:4769`). Plan lists iOS shell as milestone M6 (`PLAN.md:601`). |
| Web | supported | out of scope |

Net: **desktop (macOS and Linux) is credible. Android exists, with CI and a documented build path, but it is new. iOS needs us to write and own the Swift host and packaging (device signing, lifecycle), and soft-keyboard text input on iOS is unproven.** A reading app mostly needs selection and a search/annotation field, so the iOS text-input gap may be tolerable, but it is a risk.

---

## 9. App-shell concerns

### 9.1 Async / background work

| Capability | Status | Evidence |
|---|---|---|
| Wake the UI from any thread | supported | `Waker` from `AppSpec::setup`; `AppHandle::wake/update_if` (`rune/src/app.rs:1345-1363`); `AppSpec::poll(state, clock, tx)` drains results (`rune/README.md:672-688`) |
| Built-in latest-wins background requests | supported | `rune::Latest<T>` over a small shared worker pool (≤ 4 threads) (`rune/README.md:1411`; changelog "Latest<T>") |
| Thread pool / services | supported | `crates/rune-core/src/task.rs:1-12` (a pool plus `serve`); runs on the web via `spawn_local` |
| **tokio / reqwest** | **no first-party integration; no conflict found** | `grep tokio\|reqwest` over every `Cargo.toml` in the repo found nothing, and Rune has no HTTP client (`rune/README.md:3099`). The pattern is: run a tokio runtime on your own thread; call `waker.wake()` / `AppHandle::update_if` when a result is ready; read it in `poll`. This follows from the API but **was not tried**. |
| Timers | supported | `tx.wake_after(Duration)` (`rune/README.md:683`) |
| Streaming into UI | supported | designed for LLM-style token streaming (growth stacks, `.streaming(true)`, Markdown streaming) |

### 9.2 Text input

| Capability | Status | Evidence |
|---|---|---|
| Single/multi-line text field | supported | `text_input(&edit, style)`, caret, selection, word/line motion, undo, IME preedit via winit (`rune/README.md:664-671,2130`) |
| Rich text editing (bold, italic, lists, quote, code, links, colour) | supported | `rune-edit` `Mark` enum, `crates/rune-edit/src/model.rs:13-31`; `Block` kinds `crates/rune-text/src/block.rs` |
| Kit `TextInput`/`TextArea`, labelled `Field`, composer, autocomplete, `@`-mention popovers | supported | `rune-kit/README.md:99-210` |
| Spellcheck | supported (macOS-focused) | `rune/README.md:2434` |
| Long-note editing perf | partial | A 50 KB single field types at 12 ms per keystroke (above a 120 Hz frame); scrolling and caret movement are fast (`research/27-long-note-editing.md`). Not an issue for a reader's search box. |
| iOS native soft-keyboard/IME | unknown/likely missing | see 8 |

### 9.3 Scrolling lists, drawers, popovers, markdown

| Capability | Status | Evidence |
|---|---|---|
| Smooth/momentum scrolling, sticky headers, edge fades | supported | `rune/README.md:468-530,1346` |
| Virtualized lists (library grids, TOC, annotations) | supported | `.virtual_rows(count, estimate, key, build)`; `rune-kit` `Table`, `Sidebar::virtual_rows` |
| Dialogs, popovers, menus, combobox, select, tooltip, tabs, sidebar | supported | `rune-kit/README.md:99-290` |
| **Drawer / side sheet component** | **partial** | No `Drawer`/`Sheet` component in `rune-kit` (grep of `crates/rune-kit/src` and its README). The primitive exists: `El::on_edge_drag(SwipeEdge, width, handler)` lets an ancestor claim an edge-swipe for "an app root drawer, an item page for a back swipe" (`rune/README.md:580-586`, `rune/src/el/handlers.rs:152-166`). We compose the drawer ourselves from absolute positioning, springs and a scrim, and `Modal` / `scrim_tx` (`rune-kit/README.md:257`). |
| Markdown for chat | supported | `Markdown::new(src).build(&kit)`: CommonMark + GFM tables, streaming, code with syntax highlighting, diff, mermaid, math, selectable, search highlights, link hover (`rune-kit/README.md:490-590`) |
| Gestures: pinch/rotate/two-finger pan | supported | `on_magnify`, `on_rotate`, `on_wheel` (`rune/README.md:557-586`) |
| Safe area / keyboard inset | supported (Android confirmed) | `Cx::safe_area()`, `Cx::keyboard_inset()` (`ANDROID.md:23-26`) |

### 9.4 Custom page-turn animation

Springs and tweens animate layout, opacity, scale, rotation and offset (`rune/README.md:48-73,264-289`). There is a shared-element "matched" flight and a compositor hook for custom effects. Page-curl style effects are possible through the `Compositor` or `rune-fx` hooks, but I did not evaluate this.

---

## 10. Maturity, churn and testing

| Aspect | Status | Evidence |
|---|---|---|
| Release status | **pre-release; no releases** | `CHANGELOG.md:3`: "Rune has no releases yet; consumers pin `dev` revs." `README.md`: "Rune is pre-release. Pin a rev of `dev`; `dev` is never rewritten." `crates/rune-text` is `0.0.1`. Development snapshots on crates.io as `0.0.0-dev.N` under `rune-ui` (`README.md`). |
| API churn | high | `changelog/unreleased/` holds ~1,745 entries; `CHANGELOG.md` lists "changes that can move an app's output without a code change". There is a migration note for sRGB blending that can silently produce wrong pixels (`rune/README.md:128-137`). |
| Contribution model | closed | "We don't take pull requests" (`README.md`): issues only, so a fork is the only way to patch rune-text. |
| Dependency patching | burdensome | Consumers must copy an 8-entry `[patch.crates-io]` block (`winit`, `sctk-adwaita`, `parley_engine`, `wgpu-hal`, `naga`, three `accesskit_*`) into their workspace and keep it in sync with each rev (`README.md`; `scripts/check_rune_pins.py`). These are vendored in `vendor/`. |
| License | MIT | `README.md` |
| Binary size | ok | 10.9 MB, 9.3 MB stripped on the macOS measurement (`rune/README.md:4797-4808`) |
| Performance | good | Mean frame CPU 0.13 ms in the settings bench (`rune/README.md:4797-4808`) |
| **Headless testing** | **supported, strong** | `App::new(spec).headless_runtime(size, env)` drives input (`pointer_*`, `key`, `wheel_*`, `paste`, `ime`) and a virtual clock (`rt.frame(dt)`); reads `rt.elements()` (rects, text, text style), `rt.accessibility_json()`, `rt.popup_menu()` (`rune/README.md:4419-4477`). `--snap` PNG, `--tree` JSON, `--script`, `--video`, motion gate (`4204-4300`). Pixel output depends on OS font rasteriser; set `RUNE_SYSTEM_FONTS=off` and bundle fonts for stable metrics (`4231-4245`). Linux CI needs `mesa-vulkan-drivers` or falls back to CPU painter (`4194-4202`). |
| Docs quality | good but dense | `rune/README.md` is 4,815 lines. It is written for coding agents. |
| Hot reload | macOS/Linux, needs Dioxus CLI 0.7.10 `dx` | `rune/README.md:4652-4700`. It uses the maintainers' build-worker setup unless run with `--local`. |

---

## 11. Summary table: book-view requirements

| Need | Status |
|---|---|
| Italic / size / colour / weight / underline per span | supported |
| Per-span family, letter-spacing, small caps | **missing** (element-level only) |
| Justify, indent, alignment, RTL | supported |
| Hyphenation | **missing** |
| Line boxes / glyph positions for pagination | **partial** (public `TextSystem` + parley `Layout`, but hidden and undocumented) |
| Cross-paragraph selection + selected string | supported |
| Link hit-testing | supported |
| Inline images (baseline) | supported |
| Block images / SVG | supported |
| Runtime-loaded fonts | supported (per element; `&'static str` names) |
| Accessibility on desktop | supported |
| Accessibility on mobile (iOS VoiceOver, Android TalkBack) | unknown |
| macOS | supported |
| Linux | supported (compile-checked in CI) |
| Android | supported, early (APK in CI) |
| iOS | partial (embed host only, no packaging, text input unknown) |
| Async | supported via wake and poll, no tokio glue |
| Text input / rich editing | supported (desktop) |
| Drawer | partial (build from `on_edge_drag`) |
| Markdown | supported |
| Headless tests | supported |
| API stability | **poor** (pre-release, no PRs, large patch set) |
| Mobile battery (iOS) | **moderate risk, unproven**: runtime is idle-free by design (`animating` + `wake_after_secs`), but the iOS host is ours to write, embed frames are always full draws, no iOS Low Power/ProMotion pacing, no energy measurements (section 13) |

---

## 12. Open questions (not answerable from source alone)

1. Does `TextSystem::layout_rich_with` used outside the runtime match the on-screen line breaks exactly? The `measure` doc says "as the runtime will lay it out", but this was not tested. A spike should compare `measure_lines` or parley lines against `--tree` output for a justified, multi-span paragraph.
2. Can `Family::Named` accept dynamically created names without leaking? It is `&'static str` (`tok.rs:33`).
3. How does a soft hyphen (`U+00AD`) behave at a line break? Parley keeps it as a zero-width glyph; I found nothing drawing a visible hyphen.
4. Is there a path to set small caps or letter-spacing per span without forking rune-text? `Span` is a plain struct in rune-text, and `El::spans` takes `Vec<Span>`, so a patch adding fields would be local but needs the `layout_attr_key` hash and shaping code updated (`span.rs:74-86`).
5. iOS: soft-keyboard text input, VoiceOver and app packaging need a hands-on spike.
6. Android: a11y (TalkBack) and long-text selection performance need a hands-on spike on a device.
7. Behaviour of `selection_group` across a page split into separate keyed elements, and whether unmounted pages count (relevant for "select across page turn").

---

## 13. Energy efficiency on mobile (iOS): battery risk for a reading app

Question: is Rune efficient enough not to drain an iPhone battery? Same source rev as above (`e9233e3881e2`). **No source states a power or energy goal for a phone, and no energy (joules, mW, Instruments Energy Log) measurement exists in the repo.** What exists is design intent and CPU, present and memory counters, mostly measured on macOS. Everything below is read from source and docs, not run.

### 13.1 Scheduling model: on demand or continuous?

| Question | Status | Evidence |
|---|---|---|
| Renders on demand and draws nothing when idle | **supported (desktop); host-dependent on iOS** | "Draw nothing when idle": a settings window went from 77 presents per 20 s idle to none, 2.45% to 0.85% CPU, 77 MB to 70 MB (`crates/rune/README.md:1298-1301`). `PLAN`-era note: "at rest Rune submits nothing" (`research/12-research-rendering.md:218`). Occluded windows "stop drawing and building" (`rune/README.md:434`). |
| Who owns the frame loop on iOS | **the embedding host (Swift/UIKit), not Rune** | `LayerHost` is mounted on a caller's `CAMetalLayer` "driven by `CADisplayLink`" (`crates/rune/src/platform/embed.rs:1-3`; `ARCHITECTURE.md:117`). The host calls `LayerHost::frame()` each tick (`embed.rs:507`). |
| What tells the host to stop ticking | supported | `EmbedFrame { drew, animating, wake_after_secs, cpu_us }` (`embed.rs:106-117`). `animating` is "true while springs, reveals, pending input or live bindings need another display-link tick"; `wake_after_secs` is the next timer wake, `None` when none is pending. The Android host does exactly this: it schedules a Choreographer frame only if `animating || pending_wake`, else a delayed wake, else nothing (`crates/rune/src/platform/android/machine.rs:373-384`; `RuneView.kt:569-594`). |
| Does `frame()` skip presenting when nothing changed? | **missing on embed** | The embed gate always returns `Gate::Draw` unless suspended (`crates/rune/src/platform/embed_frame.rs:95-103`). Desktop windows also have `Gate::QuietTimer`/`Outcome::Unchanged`, which steps first and skips acquire+present when a timer-woken resting window built the same pixels (`crates/rune/src/frame/host_step.rs:25-60`). So on iOS, **every call to `frame()` is a full draw and present.** Idle efficiency therefore depends on our Swift host **stopping** the `CADisplayLink` (or pausing it) when `animating == false`, and re-arming on touch and `wake_after_secs`. The mechanism is there; the host code is ours to write and nothing in the repo does it for iOS. |
| Reference iOS host | **missing** | No Swift host, Xcode project or packaging for iOS in the repo (see section 8). Android's Kotlin host is the only reference implementation of the idle-stop pattern. |

### 13.2 What keeps frames running (and does it stop when settled?)

`rt.animating` is an OR of per-source flags, each of which clears when its work settles (`crates/rune/src/runtime/frame/motion.rs:87-178`): spring tracks, growth, scroll (including momentum), reveals, loops, scale-settle, video, animated icons, text flights, text fill. Layout, input and live-value queues also count (`embed_frame.rs:318,332`: `rt.stale() || has_pending_input() || live_pending()`).

| Source | Status | Evidence |
|---|---|---|
| Springs and tweens | supported, stops when settled | Analytic springs; "Nothing animates on the first frame" (`rune/README.md:48-62`); contributes `AnimSource::TRACKS` only while unsettled (`motion.rs:91-93,119`). Reduced motion makes spatial travel snap (`rune/README.md:70-72`). |
| Scroll momentum / fling | supported, stops when settled | `animating |= step_scroll(..)` (`motion.rs:103`); `ScrollSource::Momentum/EdgeReturn` reported (`rune/README.md:468-475`). Touch rubber-band and edge-return are per-platform tuned (`PLAN.md:277`). |
| Hover | supported, no frame cost at rest | "Hover and press only retarget tracks; they never re-run the view" (`rune/README.md:12-14`). Not relevant on a touchscreen. |
| **Text-field caret blink** | **supported by absence: there is no blink timer** | I found no caret blink or flash timer in `crates/rune`, `rune-edit`, or `rune-text` (grep for `blink` hits only Blink/Chromium comments, plus a Linux portal setting reader `desktop_settings.rs:7`). The caret is drawn solid when focused (`crates/rune/src/runtime/paint/build.rs:590-594`). Good for idle, a small UX difference. **Unverified by running.** |
| Looping animations (spinners, animated SVG icons) | supported, wake only while visible | `LoopSpec`; "only request frames while visible through ancestor clips" (`rune/README.md:428-434`). A spinner left on screen keeps the display link running. |
| Live values (`Live<T>`, `LiveText`) | supported, only wake windows that show them | `Pixels::set` and `Live` writes "wake only the windows whose scene shows" them (`rune/README.md:3036-3039`). |
| Streaming text reveal | supported, with an optional rate cap | `App::reveal_fps` (macOS-enforced; `rune/README.md:645-657`). |
| Delayed timers (`wake_after`) | supported | "the shell sleeps until the earliest deadline without a timer thread" (`rune/README.md:683-686`); "A due `wake_after` on a resting window runs `poll` first and draws only if it returns true" (`1298`). |
| macOS display-link "coasting" | desktop only | ~150 ms of coasting after settling (`crates/rune/src/platform/display_link.rs:5-8`); iOS has none (host-owned). |

A reading app that shows static pages and runs a short page-turn spring should return to `animating == false` after the spring settles, so a correct host stops ticking. Risk comes from anything left running: a spinner, a `looping` or `live` binding, an `El::reveal`, or a custom `Compositor` that reports `animating()` (default false: "a still one lets its window rest too", `rune/README.md:1298-1300`).

### 13.3 Damage tracking, caching and per-frame cost

| Capability | Status | Evidence |
|---|---|---|
| Partial redraw (damage rects) | **partial; not on iOS/embed** | `render::damaged` keeps the last frame, redraws at most 4 rectangles, copies to the drawable and presents only those (`crates/rune/src/render/damaged.rs:1-35`, `MAX_RECTS = 4`). The changelog entry is "**Windows**: a frame redraws and presents only what changed" (`changelog/unreleased/2026-11-13-windows-partial-frames.md`); the only `arm_damage` call sites besides the renderer itself are the web host (`crates/rune/src/platform/web/gpu.rs:511`) and Windows. The embed path calls `draw_default` for every frame (`embed.rs:540`). Earlier research explicitly says "skip for now" for Metal/TBDR and that it would need drawable-age bookkeeping (`research/12-research-rendering.md:200-222`; `research/17-research-perf-architecture.md:170-182`: "First measure whether a full pass at rest-with-small-change costs notable energy"). That energy measurement was never done in the repo. |
| Settled-subtree cache | supported | `El::cache()` / `.cache_key(u64)` rasterizes a settled subtree once into an offscreen `Rgba16Float` layer and composites one quad per frame; auto-invalidated; bypassed while anything inside animates; LRU budget 64 MiB, textures capped at 4096x4096 (`rune/README.md:290-309`). Useful for a page of static text during a page-turn slide. Note: a full-bleed page image or a page larger than 4096 device px would exceed the cap. |
| Layout and text caches | supported | Layout and shaping cached by hash across frames; resize re-breaks without re-running the view; view-less commit reuse (`crates/rune-text/src/lib.rs:1-10`; `CHANGELOG.md` entries on resize and `memo`). |
| Glyph atlas, instanced draw | supported | one uber-quad pipeline, glyph atlas (`rune/README.md:74-80`); mean frame CPU 0.13 ms, p95 0.29 ms on an Apple-silicon Mac (`rune/README.md:4797-4808`) |
| Virtualized content | supported | only an overscanned window of rows is shaped and mounted (`rune/README.md:476-493`), which bounds per-frame cost for a long chapter. |
| Effects that force whole-frame draws | partial risk | A frame with backdrop blur, an effect slot, native surface, turned or blurred layer draws whole (`2026-11-13-windows-partial-frames.md`). Blur, glass and `rune-fx` are power-heavy; a reader should avoid them. |

### 13.4 Refresh rate, present mode, ProMotion, Low Power Mode, thermals

| Capability | Status | Evidence |
|---|---|---|
| macOS Low Power Mode cap (60 Hz), thermal-state pacing, `ambient_fps` / `unfocused_fps` caps | supported **on macOS only** | `crates/rune/src/platform/display_link.rs:1-15`, `display_link_machine.rs:11-30`, `rune/README.md:1565-1590`: "Enforced on macOS `DisplayLink` windows today; Windows, Linux, web, overlays, and headless runs ignore it." Changelogs `2026-11-25-ambient-fps.md`, `2026-11-28-thermal-unfocused-pacing.md`. |
| iOS Low Power Mode / thermal / ProMotion handling | **missing in Rune** | No reference to `isLowPowerModeEnabled`, `preferredFrameRateRange`, `CAFrameRateRange`, `preferredFramesPerSecond` or `maximumFramesPerSecond` in `crates/rune/src/platform/embed.rs` or the Android host (grep). The `CADisplayLink` is the host's, so **the host picks 120/60/30 Hz** and can set `preferredFrameRateRange`. Rune's frame clock steps by real elapsed time (`FrameClock`, `crates/rune/src/frame/clock.rs`), so a lower rate is safe for correctness. |
| Present mode / vsync | unknown on embed | The embed path takes `window::surface_config(..)` defaults and `configure` (`embed.rs:164-169`). Explicit `PresentMode::Fifo` appears only on the web (`platform/web/gpu.rs:298`). Desktop windows set `desired_maximum_frame_latency` (`App::frame_latency`, 1 = 2 drawables; "for a rarely animating window it saves one full window-sized IOSurface", `rune/README.md:1593-1597`); the embed path does not expose it. On iOS a `CAMetalLayer` presents with vsync via the host's display link. |
| GPU adapter selection | partial | Defaults to `PowerPreference::LowPower`; `WGPU_POWER_PREF=low/high/none` override (`crates/rune-gpu/src/pick.rs:133-156`; `rune/README.md:1152`). Moot on iPhone (single integrated GPU). On macOS and iOS, "Rune's native Metal backend" (about 36% fewer instructions and CPU per frame than wgpu on the iOS simulator; `changelog/unreleased/2026-10-31-metal-ios.md`) is opt-in via `prewarm_gpu_on(GpuBackend::Metal)` on iOS; wgpu is the default there. |
| Background / occluded throttling | desktop supported; iOS depends on host | Desktop: covered/occluded/hidden windows stop drawing; "stopping the link while idle or hidden" (`rune/README.md:4399`). iOS: `LayerHost::detach_surface` and `suspended()` skip drawing when detached (`embed.rs:447`, `embed_frame.rs:95-97`), so the host must call them on background. Android shows the same pattern (`ANDROID.md:11-14`). |
| Memory release when resting | supported | `window::rest` / `Runtime::rest` "releases state not needed to redraw the current view" after `REST_AFTER` (`crates/rune/src/runtime/api.rs:725-730`) |
| Shader compile at launch on iOS | partial cost | iOS native Metal loads precompiled metallibs; iOS on wgpu "compiles WGSL at launch"; "launch and first-frame time are unchanged, since iOS still compiles shaders at run time on both backends" (`rune/README.md:1148-1150`; `2026-10-31-metal-ios.md`). One-off battery and latency cost per launch. |

### 13.5 Measurements and stated goals

- **Stated goal:** feel like "SwiftUI-on-iOS at 120 Hz" (`PLAN.md:9`). The battery benefit of damage tracking is called out as "battery and thermals, not feel" and **deferred** (`research/12-research-rendering.md:218`). The energy-log measurement is an open item (`research/17-research-perf-architecture.md:298`).
- **Measured:** frame CPU on an Apple-silicon Mac (0.13 ms mean), idle present counts and CPU on a macOS settings window (77 to 0 presents per 20 s; 2.45% to 0.85% CPU), launch times, memory floors (`examples/hello-floor`), and a per-frame cost note for GPU fill: "full-window GPU fill scales with drawable pixel area x refresh rate (for example, a 3840x2160 HiDPI external display at 100 Hz shades ~829 Mpixels/s when scrolling or streaming), streaming apps targeting fanless laptops should pair `ambient_fps(60.0)`..." (`rune/README.md:1583-1590`).
- **Not measured:** battery drain, Instruments Energy Log, or any iPhone number. The iOS evidence in the repo is limited to simulator rendering tests (`2026-10-31-metal-ios.md`).
- Tooling to measure it ourselves exists: `--native --trace` records per-frame CPU submission timestamps and macOS present times, and `rune::tooling` counts presents (`rune/README.md:4390-4415`; `Runtime::surface_stats`). These are macOS-centric; for iPhone we would use Xcode Instruments (Energy Log, GPU counters, Metal System Trace) on a device.

### 13.6 Verdict for a reading app (mostly static pages, occasional page-turn)

**Rune's core is designed to be idle-free, so the battery risk is in our host and our use of it, not in an always-on redraw loop. Overall: moderate, manageable, and unproven on a phone.**

Reasons it should be fine:

- The runtime computes an explicit `animating` flag from per-source settle conditions and hands the host `animating` and `wake_after_secs` (`embed.rs:106-117`). A static page with no spinner, loop or live binding reports `animating == false` after the page-turn spring settles.
- There is no caret blink or other ambient timer; hover only matters on desktop; scroll momentum stops.
- Per-frame CPU is tiny (0.13 ms mean on macOS), shaped text and layouts are cached, and `El::cache()` can hold a settled page as one quad.
- The only reference host that implements the idle-stop pattern (Android) shows it works as designed.

Reasons for caution:

1. **We must write and own the iOS host** and make it stop the `CADisplayLink` whenever `animating` is false and re-arm it on touch, `wake_after_secs` and lifecycle events. A host that ticks continuously would draw and present a full frame every vsync (60 or 120 Hz) because the embed path has no unchanged-frame skip. That is the single biggest battery risk, and it is entirely avoidable.
2. **No iOS Low Power Mode, ProMotion or thermal pacing in Rune** (macOS only). We would set `preferredFrameRateRange` ourselves (for example 30-60 Hz for reading, 120 only while a finger drives a page curl).
3. **No partial redraw outside Windows and web**: every page-turn frame is a full-screen redraw. That is fine for roughly 300 ms of animation but matters if we run long continuous animations (auto-scroll, a clock, a progress shimmer).
4. **Nothing is measured on a phone.** The repo has no energy numbers and defers the very measurement that would settle this. Plan an early spike: an iOS test host with a long static chapter plus a page turn, measured with Instruments Energy Log, GPU counters and `cpu_us` from `EmbedFrame`, comparing idle, 10 page turns a minute and a continuous scroll.
5. **Avoid power-heavy features** in the reader UI: backdrop blur, glass materials, `rune-fx` effects, looping spinners that stay mounted, and large live `Pixels` streams.

Net for a reading app: battery behaviour should be comparable to a competent native app **if** the host honours `animating` and we keep the UI free of ambient animation. It is the host's job, not the framework's, and iOS is the least mature platform (section 8).

### 13.7 Open questions for a spike

1. With a correct Swift host that pauses its display link, does an idle `LayerHost` hold zero wakeups and near-zero CPU and GPU on a real iPhone (and not only in the simulator)?
2. What is the energy and thermal cost of a full-screen redraw page-turn on a ProMotion iPhone at 120 Hz compared with 60 Hz?
3. Does `Gpu::try_for_display` (`embed.rs:38-41`) pick a low-power path on iPhone, and does GPU memory get released on backgrounding (`detach_surface`, `Runtime::rest`)?
4. Does the first-launch shader compile on iOS (wgpu default) hurt cold start enough to justify the opt-in native Metal backend (`prewarm_gpu_on(GpuBackend::Metal)`)?
