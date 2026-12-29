# Slices to parity

The hand-off spec for the native rewrite of `ook-reader`. It orders the work into vertical slices, specifies the first slice in full, and lists what is cut. It doesn't restate decisions. Each decision lives in its ticket on the [wayfinder map](https://github.com/dimaportenko/ook/issues/1) ("Decisions so far"), in `GLOSSARY.md` and in `docs/adr/`. Read those before starting a slice. Decided in [Order the slices to parity](https://github.com/dimaportenko/ook/issues/22).

## Rules for every slice

- **Vertical.** Each slice ends in something you can run and use on its platforms, from `ook-core` up to the screen. No slice is "just the crate".
- **Done means:** the slice's named tests exist and pass in `just check` and in CI (both jobs), and its **by-hand checklist** has been walked, with any device numbers written into [`docs/measurements.md`](measurements.md) (created in slice 2). Test kinds, recipes and CI jobs are the ones in [Define the test strategy](https://github.com/dimaportenko/ook/issues/21).
- **Ported tests move with their module**, in the slice that ports the module. They keep their name and what they assert, except where a decision changed the behaviour on purpose. The commit says why.
- **Platforms.** macOS comes first in every slice. From slice 2 on, every slice also runs on iOS and is checked on a physical iPhone, unless its platform line says macOS only. The iOS by-hand items always include frames at rest (0 frames and 0 display-link ticks over 10 s on a still screen). From slice 9 on, they also include a VoiceOver-by-ear pass over what the slice added.
- **Input.** A slice spec that adds input on the page lists every existing input it overlaps (taps, edge zones, drag selection, the window move, keys while a surface is open) and the ADR-0005 rule that decides each, before tickets are cut. Slice 3 found its overlaps one bug at a time (#78, the margin-drag turn).
- **By-hand split.** The walk ticket leaves the user only what needs a person (a finger, rotation, a real window drag, judging by eye). Device numbers are an agent's ticket (`docs/agents/measuring-on-device.md`).
- **Rune.** Slice 1 pins Rune `dev` at its latest commit, which must be `74dbc7f9f` or later and not older than `4f71f79` (the revision [Revisit the iOS host now that Rune ships RuneView](https://github.com/dimaportenko/ook/issues/24) read). Any later bump must pass `just check` and a manual run in the iOS simulator. After a bump, rerun the iOS by-hand checks of every finished slice that touch frames at rest, text input and VoiceOver (ADR-0004).
- **Fog is execution.** Tuning by eye (spring constants, colours, accent values), choosing among equivalent crates for a helper, and naming are left to whoever builds the slice. Anything that would change a decision on the map goes back to the map as a new ticket.
- **No new crates beyond the plan**, except `crates/ook-testkit` (slice 1). `ook-ai` is created in slice 10, when it gets code.

## The order

| # | Slice | Platforms | Depends on |
|---|---|---|---|
| 1 | Walking skeleton: one chapter on macOS | macOS (+ iOS-sim cargo build) | — |
| 2 | The skeleton on iPhone | iOS | 1 |
| 3 | The whole book: page strip, ToC, chrome | macOS, iOS | 1, 2 |
| 4 | Library and reading position | macOS, iOS | 3 |
| 5 | Page-turn animation and gestures | macOS, iOS | 3 |
| 6 | Book styling: author styles and the full block model | macOS, iOS | 3 |
| 7 | Links, images and embedded fonts | macOS, iOS | 4, 6 |
| 8 | Themes and reading settings | macOS, iOS | 4, 6 |
| 9 | Selection and VoiceOver | macOS, iOS | 5 |
| 10 | AI keys, models and prompt templates | macOS, iOS | 4, 8 |
| 11 | Chat | macOS, iOS | 9, 10 |
| 12 | Parity sign-off (**done**, 2026-12-16) | macOS, iOS | 1–11 |
| 13 | Paper & Glass: Ook's UI and design system (post-parity) | macOS, iOS | 11 |
| 14 | Book-wide pages and the scrubber (post-parity) | macOS, iOS | 13 |
| 15 | Page numbers in the table of contents (post-parity) | macOS, iOS | 14 |
| 16 | Read the selection aloud (post-parity) | macOS, iOS | 9 |

Why this order:
- Slices 1 and 2 build the riskiest part first: our own layout drawn through Rune and kept still at rest, on both platforms, with the device numbers measured before anything is built on top.
- Slices 3–8 are reading. After slice 4 you can read your own books with the position kept. After 6–8 they look right.
- Selection (9) follows the gestures (5), because a tap, a drag and a selection compete for the same input.
- AI comes last: settings and keys (10), then chat (11).
- The parity sign-off (12) comes last. The one-time import of ook-reader's data was planned for slice 12 too, because it fills tables from slices 4, 8 and 10. The user doesn't need it for now, so it's on the cut list as a candidate after parity ([#300](https://github.com/dimaportenko/ook/issues/300), "Deferred: the import"; the design is [#11](https://github.com/dimaportenko/ook/issues/11)).
- Slices 5 and 6 depend only on 3 and may run in parallel, as may 7 and 8.
- Paper & Glass (13) restyles what slices 1–11 built and is the first slice after parity. It needs only slice 11's code, so the user started it before slice 12's walk (#304) was signed (see slice 13).
- Book-wide pages (14) take "book-wide progress and book-wide page counts" off the cut list, on slice 13's glass.
- ToC page numbers (15) come from slice 14's count, so they wait for it.
- Read aloud (16) adds one item to slice 9's selection menu. It needs nothing from slices 13–15.

---

## Slice 1. Walking skeleton: one chapter on macOS

**Goal.** `cargo run -p ook-macos -- fixtures/pg1661.epub` opens a window showing one chapter of The Adventures of Sherlock Holmes, laid out and paginated by `ook-layout`, drawn as `Pixels` pages with per-block `positioned_text` layers. Keys and edge clicks turn pages (no animation yet). The mouse selects text across paragraphs. A resize re-paginates and keeps the reading position. The whole test harness is in place and CI is green.

**Starting material** (throwaway branches, never merged; copy code, not history):
- [`prototype/voiceover-page`](https://github.com/dimaportenko/ook/tree/prototype/voiceover-page/spike), the newer spike: `spike/ook-layout-spike/src/lib.rs` (parse, `Typesetter`, `Page`, `raster`), `spike/book-view/src/lib.rs` (page element with per-block `positioned_text` in a caret-browsing `selection_group`, `a11y_hidden` raster), `spike/book-view/tests/criteria.rs` and `tests/a11y_dump.rs`, `spike/book-ios/src/lib.rs`, `spike/Cargo.toml` (the Rune pin and its `[patch.crates-io]` block), `spike/rust-toolchain.toml`.
- `ook-reader` (read-only reference): `src/epub.rs` (the pure parts and their tests), `book/pg1661-adventures-of-sherlock-holmes.epub`, `tests/webkit/giant-paragraph.xhtml`.

### Scope

**Workspace** ([Decide the workspace and crate layout](https://github.com/dimaportenko/ook/issues/10))
```
Cargo.toml            workspace; [workspace.dependencies] pins rune (git rev) and parley/swash/roxmltree/simplecss;
                      carries Rune's [patch.crates-io] block from that same rev
rust-toolchain.toml   same channel as the pinned Rune; targets aarch64-apple-ios, aarch64-apple-ios-sim
justfile              check, perf, soak, corpus, bless (see Harness)
.github/workflows/ci.yml
fixtures/             pg1661.epub, giant-paragraph.xhtml, red-headed-league.xhtml
crates/ook-core       Publication, TextAnchor, Position, page_label
crates/ook-layout     BookEngine, Page, FontLibrary, parse → blocks → typeset → paginate → raster, anchor mapping
crates/ook-ui         app(services), book view module
crates/ook-testkit    dev-only: fixture paths, PNG and JSON golden compare with OOK_BLESS=1
apps/macos            the ~20-line bin (crate ook-macos)
apps/ios/ook-ios      staticlib: ook_ios_new_view() → rune::ios::view_app(ook_ui::app(..)); no Swift yet
```
parley follows the version the pinned Rune uses (0.12 with the spike's pin). `ook-layout` builds its parley collection with system fonts turned off.

**`ook-core`**
- `Publication` over rbook: open, metadata, spine hrefs, content-document bytes, resource lookup by href. Port `epub.rs`'s pure parts with their tests: `read_metadata`, `spine_hrefs`, `open_with_spine`, `link_target`/`resolve_internal_link`, `extension_for`/`content_type_for`.
- `TextAnchor` (`4/2/57:153`) with parse and serialize, and `Position { spine_index, anchor }` (ADR-0003).
- `page_label` from `ui/reader.rs`, with its tests.

**`ook-layout`**
- `BookEngine` trait and the reader-owned engine (ADR-0001). Input: a content document, a resource resolver and `ReadingSettings`. Output: `Vec<Page>`.
- XHTML: roxmltree with `allow_dtd: true` behind the entity pre-pass ([Check real EPUBs against strict XHTML parsing and simplecss](https://github.com/dimaportenko/ook/issues/14)).
- Styles: the bundled **RS defaults** stylesheet, parsed by simplecss behind our own parser trait, and cascaded. Author styles wait for slice 6. A `ReadingSettings` value with the ook-reader defaults is applied post-cascade (ADR-0002), so the override path exists from the start.
- Block model: container and text blocks. Replaced blocks are dropped with a debug log until slice 7.
- Fonts: `FontLibrary` with **Literata** (regular, italic, bold, bold italic, OFL, with licence file) compiled in with `include_bytes!`. Literata is also the fallback face whenever the font setting is Publisher and the book embeds no usable font.
- Pagination: greedy fill to the content height. Only text blocks split, between lines. A vertical margin at the top of a page is dropped. Orphans, widows and break properties wait for slice 6.
- `Page` exactly as ADR-0001: positioned glyph runs, plain text, one rect per char, soft-break markers, anchor segments. Every run keeps its source element path and source-text range.
- Mapping: `anchor_of(page)` and `page_of(anchor)`, with the non-rendered, past-the-end and unresolvable rules of [Define pagination and the text-anchor format](https://github.com/dimaportenko/ook/issues/13). Fragment `#id` resolution waits for slice 3.
- Raster: `Page` + scale + colours → RGBA through swash. Day colours only.

**`ook-ui`**
- `app(services) -> impl View` with a `Services` struct. In slice 1 it holds only the publication to open. It grows one field per slice, each with a test fake in `ook_ui::testing`.
- Book view: the chapter is laid out on a worker thread, which hands the pages back through a channel and Rune's `Waker`. Five pages stay mounted (current ±2) and are rasterized lazily on the worker.
- Each page element has the final shape from [Spike VoiceOver reading of a paginated page](https://github.com/dimaportenko/ook/issues/23): the raster as `Pixels` (`a11y_hidden`), then one `positioned_text` per block (role heading with level, or paragraph), with soft breaks `uncopied`, inside a `selection_group` with `caret_browsing`. The current page is `role("document")`, labelled "Page n of m". Custom actions, announcements and labels on the turn zones wait for slice 9.
- Turns: ←/→, Space/Shift+Space and PageDown/PageUp, plus clicks in the outer ~20% edge zones. They snap with no animation. At the chapter's first and last page they do nothing.
- A small "N of M" label (`page_label`).
- Resize: re-paginate once resizing has paused for ~150 ms, keep the old page visible until then, and land on `page_of(anchor)`. The anchor is held in memory only. Only navigation sets it.
- `AppSpec::scenes` registers the book scene, so `--snap --scene book` works.

**`apps/macos`**: `ook-macos <path.epub> [--spine N]`. Without `--spine`, it opens the first spine document whose body has text.

**`apps/ios/ook-ios`**: compiles for `aarch64-apple-ios-sim` and exposes `ook_ios_new_view`. It's unused until slice 2. It's here so `just check` guards the iOS build from day one.

### Harness (set up in this slice, per [Define the test strategy](https://github.com/dimaportenko/ook/issues/21))
- `just check`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace`, `cargo build -p ook-ios --target aarch64-apple-ios-sim`.
- `just perf`: `#[ignore]`d release tests that print layout and raster timings. `just soak`: `PROPTEST_CASES=4096` on the property tests. `just corpus`: downloads the 56-EPUB `corpus.txt` from the [corpus research branch](https://github.com/dimaportenko/ook/blob/research/epub-parse-corpus/research/epub-parse-corpus.md) into a gitignored directory and runs the `#[ignore]`d sweep (every content document parses, cascades and lays out at two viewports without a panic, and the invariants hold). `just bless`: `OOK_BLESS=1 cargo test`.
- `ook-testkit`: `fixture(name)`, PNG golden compare (per-channel tolerance plus a maximum differing-pixel fraction, diff image to `target/`), JSON golden compare, both re-blessed by `OOK_BLESS=1`.
- `.github/workflows/ci.yml` on push and PR:
  - `linux`: fmt, clippy, `cargo test -p ook-core -p ook-layout`
  - `macos`: `cargo test --workspace`, then `cargo build -p ook-ios --target aarch64-apple-ios-sim`

  If the PNG goldens differ across operating systems beyond tolerance, mark them macOS-only. If headless frames don't run on the hosted macOS runner, run the `ook-ui` tests locally only. Both fallbacks come from the test-strategy ticket.

### Tests (named; all must pass)
- `ook-core`: the ported `epub` tests. Plus `text_anchor_round_trips` and `text_anchor_rejects_malformed`, and the ported `page_label` tests.
- `ook-layout`:
  - insta snapshots: `block_tree__red_headed_league` and `block_tree__giant_paragraph` (blocks with computed styles), and `pages__red_headed_league` and `pages__giant_paragraph` (line text per page with anchor segments).
  - proptest, over the fixtures and generated viewports 320–1600 × 480–1200 pt at scale 1, 2 and 3, with font size, line height and margins varied:
    - `page_of_anchor_of_is_identity`
    - `anchor_survives_relayout`
    - `pages_tile_the_chapter`
    - `anchor_serialization_round_trips`
  - examples: `anchor_in_non_rendered_content_resolves_forward`, `anchor_past_end_is_last_page`, `unresolvable_anchor_is_chapter_start`, `top_margin_dropped_at_page_top`, `entities_decode_before_parse`, `doctype_is_accepted`.
  - golden PNGs at scale 2: `golden/red_headed_league_p1_day.png` and `golden/giant_paragraph_p3_day.png`.
  - perf, `#[ignore]`: `layout_red_headed_league_under_200ms` (release), with raster time per page printed.
- `ook-ui` (headless runtime): `key_turns_forward_and_back`, `edge_click_turns`, `centre_click_does_not_turn`, `no_turn_past_chapter_ends` (superseded by #12: renamed `no_turn_past_book_ends`), `not_animating_after_turn`, `not_animating_on_still_page` (frames over a virtual 10 s), `resize_keeps_anchor`, `drag_selection_across_blocks_reads_source_text` (ported from the spike's `criteria.rs`), and the a11y JSON golden `a11y/book_page.json`.

### By hand (macOS)
- `cargo run -p ook-macos -- fixtures/pg1661.epub`: the chapter reads correctly, keys and edge clicks turn pages, and a mouse drag across paragraphs selects text that Cmd-C copies without soft-wrap newlines.
- A still page draws 0 frames (Instruments Core Animation track, or Rune's frame stats).
- Run `just perf` and keep its numbers for [`docs/measurements.md`](measurements.md) (created in slice 2). Layout must be under 200 ms.
- Run `just corpus` once: no panics.

### Done when
`just check` passes locally, both CI jobs are green on `main`, and the by-hand list is walked.

---

## Slice 2. The skeleton on iPhone

**Platforms:** iOS (device and simulator). **Depends on:** 1.

**Scope**
- `apps/ios` per ADR-0004 (as amended for RuneView):
  - XcodeGen `project.yml` (the generated `.xcodeproj` is gitignored), with a build phase that runs `cargo build` for `aarch64-apple-ios` or `aarch64-apple-ios-sim`
  - bundle id `com.dimaportenko.ook`, team `F2MP7G7FM5`, automatic signing, iOS 17 minimum
  - universal, every orientation, one scene
  - `Info.plist` with `CADisableMinimumFrameDurationOnPhone`, and a launch screen in the Day background
  - a Swift SceneDelegate plus one view controller that adds the `RuneView` from `ook_ios_new_view()`, with a hand-written C header
- `ook-ios` sets `App::gpu_backend(Metal)`.
- Until slice 4, a `dev-fixture` cargo feature compiles `pg1661.epub` into the app with `include_bytes!`, because the app has no library yet.
- Touch: a tap in an edge zone turns (snap). Rotation and size changes go through the resize path, and the anchor holds.
- The `on_memory_warning` hook drops `ook-layout`'s raster cache except the mounted pages.
- `just check-ios`: `xcodegen` plus an `xcodebuild` simulator build (local only).
- Create `docs/measurements.md` and record slice 1's `just perf` numbers in it.

**Tests:**
- `ook-ios` Rust unit tests for the FFI functions that need no view: argument and lifecycle-order handling (per [Define the test strategy](https://github.com/dimaportenko/ook/issues/21)).
- Headless: `rotation_keeps_anchor`, `memory_warning_keeps_mounted_pages`.

**By hand on a physical iPhone** (record numbers in `docs/measurements.md`). These are the device measurements deferred by [Decide the iOS host and packaging](https://github.com/dimaportenko/ook/issues/20) and [Revisit the iOS host now that Rune ships RuneView](https://github.com/dimaportenko/ook/issues/24):
- **First frame under 1 s** from a cold launch to the first page drawn, with no prewarm. If it fails, file a Rune issue asking for a `RuneView` prewarm.
- **Frames at rest:** a still page draws 0 frames and ticks the display link 0 times over 10 s, at about 0% CPU. Use the Instruments Power Profiler plus the Core Animation / Animation Hitches track.
- Frames stop within about 800 ms of a tap turn.
- **Battery baseline:** record a Power Profiler figure for 60 s of reading with a tap turn every 10 s.
- **Rune chrome font setup** costs no more than ~150 ms on the launch path. Otherwise apply the fallback from #20: `set_system_fonts(false)` plus a bundled fallback face.
- Background, then foreground: no GPU work while in the background, and the page redraws on return. Rotation re-paginates onto the same text.
- In the simulator: the 60 Hz watchdog doesn't break the at-rest check on the device.

---

## Slice 3. The whole book: page strip, ToC, chrome

**Platforms:** macOS, iOS. **Depends on:** 1, 2.

**Scope**
- `ook-core`: port `toc.rs` (flattened, depth-tagged, current entry), `nav.rs` (lifted out of the Dioxus `Store` into a plain struct and reshaped for the page strip), and `chapter_label`, each with their tests.
- `ook-layout`:
  - fragment `#id` → element path `:0` → `page_of`
  - a chapter cache keyed by `(spine index, layout key)` that keeps only the current chapter and its two neighbours; the neighbours are laid out in the background after the current one
- `ook-ui`: **one page strip across chapters** ([Map page turns and gestures onto Rune](https://github.com/dimaportenko/ook/issues/12)):
  - a turn across a chapter boundary is an ordinary page turn
  - a turn into a neighbour that isn't laid out yet is accepted and lands once its page exists
  - book start and end do nothing
- Chrome: a centre tap or click toggles it (superseded by #198: the chrome is always shown, above the page, and a centre tap does nothing). It shows the chapter label (the ToC label, else "Chapter N of M"), "N of M", and buttons for ToC and close. Close quits for now and goes to the library in slice 4.
- A ToC popover: the current entry is marked, and picking an entry jumps to it, fragment included.

**Tests:**
- Ported: `toc`, `nav`, `chapter_label`.
- `ook-layout`: `fragment_resolves_to_element_page`, `missing_fragment_goes_to_document_start`, `neighbours_cached_and_evicted`, and the property tests extended to every chapter of `pg1661`.
- Headless:
  - `turn_forward_across_chapter_lands_on_first_page`
  - `turn_back_across_chapter_lands_on_last_page`
  - `turn_into_unlaid_neighbour_completes`
  - `toc_jump_with_fragment`
  - `centre_tap_toggles_chrome` (superseded by #198: `centre_tap_does_nothing_and_the_chrome_stays`)
  - `chapter_label_follows_toc`
  - a11y golden `a11y/book_chrome.json` (superseded by #198: the chrome is in `book_page.json`)

**By hand:**
- macOS: read across several chapter boundaries.
- iOS device: the ToC is usable by touch, the safe areas are respected, frames at rest hold with the chrome shown (always, since #198; it was shown and hidden), and cross-chapter turns cause no visible wait.

---

## Slice 4. Library and reading position

**Platforms:** macOS, iOS. **Depends on:** 3.

**Scope**
- `ook-core`:
  - port `config` (data dir `com.dimaportenko.ook`) and `clock`
  - `db` on rusqlite with versioned migrations, starting with `books`, `positions` and a `meta` table; later slices add theirs. The legacy-shape tolerance is dropped.
  - port `library` + `files`: import copies to `<uuid>.epub` and writes covers; re-importing the same source upserts; remove cascades and tolerates missing files; sort is `COALESCE(last_opened_at, added_at) DESC, title`; `touch_opened`
  - save the position on each settled navigation and on close; restore it on open
- `ook-layout`: the image decoder (`image` for JPEG/PNG/GIF/WebP, resvg for SVG), downsampled to the drawn size. Covers use it now, and book images reuse it in slice 7.
- `ook-ui`, library screen:
  - a cover grid, with a placeholder cover showing title and author
  - multi-file import with a batch status line ("Imported N books[, M failed]")
  - an edit mode with per-book delete and a confirm dialog
  - open a book; close goes back to the library
- `Platform`: document picking through Rune's file dialog on both platforms. On iOS that's `org.idpf.epub-container` with a security-scoped copy while the scope is open. On macOS, if Rune's dialog can't filter by `.epub`, fall back to `NSOpenPanel` as in #20. Tests use the scripted dialog.
- macOS: window frame autosave `"ook-main"`, and `just bundle-macos` (Info.plist, icns, local Apple Development signing).
- Remove slice 2's `dev-fixture` feature.

**Tests:**
- Ported: `library`, `db/*` (moved to migrations; legacy-shape tests dropped, with the reason in the commit), `config`, `files`.
- New: `migrations_apply_from_empty`.
- Headless (tempfile database, scripted picker):
  - `import_shows_book_in_grid`
  - `batch_import_reports_failures`
  - `delete_requires_confirm`
  - `reopen_restores_page`
  - `position_survives_restart`
  - `opening_floats_book_to_top`
  - a11y golden `a11y/library.json`

**By hand:**
- macOS: import several EPUBs, quit and relaunch to the same page, the window frame is remembered, and the `just bundle-macos` app launches.
- iOS device: the picker imports a book from Files, killing and relaunching restores the page, and the library screen draws 0 frames at rest.

---

## Slice 5. Page-turn animation and gestures

**Platforms:** macOS, iOS. **Depends on:** 3.

**Scope**: all of [Map page turns and gestures onto Rune](https://github.com/dimaportenko/ook/issues/12), as rows in the gesture arbiter (ADR-0005), the Rune-free module in `ook-ui` that decides what page input means, with Rune handlers that only translate input.
- Touch drag on `on_drag`. A turn commits when the drag is mostly horizontal and goes at least 40 pt or ends in a flick. It cancels when the finger is moving back at release. Release velocity comes from `VelocityTracker` and goes into the spring.
- A vertical drag does nothing. At the book's first and last page, a drag rubber-bands.
- One spring for every settle, starting from `Spring::new(0.3, 0)` and tuned to ~300 ms. `animating` must go false within 1–2 frames of the last visible pixel, so snap to rest within half a device pixel if Rune's rest threshold can't be tuned. "The last visible pixel" is the last frame drawn ≥ 0.5 device px **from rest**, not the last frame that moved ≥ 0.5 device px since the frame before (decided in #147: frames closer than that to rest draw the same pixels; a per-frame-motion reading would cut the slide short and make it jump).
- A turn accepted mid-flight retargets. The position commits when the turn is accepted.
- Trackpad: live drag while the phase is Began or Moved, the commit rule on Ended, and momentum ignored.
- Mouse wheel: horizontal deltas add up to 40 pt for one turn, with 160 ms of quiet before the next. A vertical wheel does nothing.
- Reduced motion: the drag follows the finger, and everything else snaps. A turn that no input caused uses `tx.animated()`. (Superseded by #135: an awaited landing slides the strip's `Live` offset like any turn, and its commit stays instant.)
- In this slice taps fire at once. Slice 9 adds the double-tap deferral.

**Tests:**
- `Turn::of_swipe` and ook-reader's gesture tests, rewritten for the new rules.
- Unit tests: `commit_on_40pt`, `commit_on_flick`, `cancel_when_reversing`, `vertical_drag_ignored`, `rubber_band_at_book_ends`, `retarget_mid_flight`, `wheel_accumulates_and_debounces`, `trackpad_momentum_ignored`.
- Headless: `drag_turn_settles_and_stops_animating`, `reduced_motion_snaps_but_drag_follows`, `selection_vetoes_swipe`, `position_commits_on_accept`.

**By hand:**
- macOS: trackpad swipes feel right and show no visible hitches at 120 Hz on ProMotion.
- iOS device:
  - finger drag, flick and cancel all behave
  - frames stop within ~800 ms of the touch ending
  - Instruments Animation Hitches over 20 turns, with numbers recorded
  - the Power Profiler figure from slice 2's routine, recorded again
  - turning on Reduce Motion snaps the turns

---

## Slice 6. Book styling: author styles and the full block model

**Platforms:** macOS, iOS. **Depends on:** 3.

**Scope**: all of [Define the block model and the book-CSS allowlist](https://github.com/dimaportenko/ook/issues/9) and the page-break rules of [Define pagination and the text-anchor format](https://github.com/dimaportenko/ook/issues/13). Spec: [#155](https://github.com/dimaportenko/ook/issues/155), which also folds in #129 (a dead layout worker shows the book as failed) and #130 ("Opening…" after ~300 ms).
- Author styles: `<link>`, `<style>`, one level of `@import`, and `style` attributes. Author `!important` beats only other author rules.
- The simplecss pre-passes from #14: unwrap `@media screen|all`, handle simple `@supports`, and lowercase property and type names.
- The full allowlist, with the reader-owned properties overridden after the cascade.
- Container edges carry across page breaks. Borders are drawn solid. List numbering covers disc, circle, square, decimal, alpha and roman.
- Tables are linearized. `float` is ignored (normal flow); a floated image becoming a centred block moves to slice 7 with images (#155). `display: none` is honoured. `pre` and `code` keep whitespace, set in bundled **IBM Plex Mono**: the generic `monospace` is the one `font-family` the reading font doesn't replace (#155, an ADR-0002 addendum).
- Inline features: small caps, `font-variant-*`, `letter-spacing` and `word-spacing`, `vertical-align` sub and super, `text-decoration`, `text-transform`, and RTL through `direction`. Small caps are synthesized in a face without `smcp`. `direction` sets each text block's base direction; inline `direction` and `unicode-bidi` are dropped. No bundled face has Hebrew or Arabic glyphs, so RTL scripts render once slice 7 loads a book's embedded fonts (#155, decision 1).
- Hyphenation with hypher, honouring `hyphens` and its aliases, with `manual` as the RS default (WebKit's default in ook-reader). parley 0.12 breaks at a soft hyphen but draws no hyphen, so `ook-layout` draws it, hanging into the margin; it's never page text (#155).
- Pagination: orphans and widows (2 by default), `break-*` with `avoid`, `h1`–`h6 { break-after: avoid }`, empty pages skipped, and vertical margins clamped.

**Fixtures added:** one CC0 Standard Ebooks title (*The Time Machine*), plus one hand-written case per feature: breaks, widows and orphans, lists and blockquote, the table linearization, `@media` and `@supports`, inline features, and a sloppy, entity-heavy EPUB 2 file. Fixtures are CC0 or public domain only (Standard Ebooks, Project Gutenberg), never the user's own books.

**Tests:**
- insta block-tree and page snapshots for every new fixture.
- The property tests over all fixtures.
- Examples: `author_important_loses_to_reading_settings`, `widows_and_orphans_respected`, `break_after_avoid_on_headings`, `container_edges_reopen_after_break`, `hyphenation_only_when_enabled`.
- Golden PNGs: `golden/standard_ebooks_justified_hyphenated.png`, `golden/lists_and_blockquote.png`.
- `just corpus` passes before the slice closes.

**By hand:** compare five corpus books against ook-reader side by side on macOS, and note any big gap as a follow-up within the allowlist. On an iOS device, an agent records layout time on the longest chapter: `ReaderEngine::paginate`'s wall time on the worker, Release, iPhone 13 Pro at 3×, for the corpus's largest content document (`se-t-s-eliot-poetry`'s `poetry.xhtml`) and its largest prose one (`pg-3207`), before and after the slice; over 500 ms gets a follow-up. Rule 13 after #152's bump to Rune `dc94252`: frames at rest were re-measured in #154; the walk reruns the iOS selection (text input) and VoiceOver checks, and on macOS checks that an edge click turns, a centre click toggles the chrome and a click outside the ToC closes it (Rune now hit-tests the presented frame).

---

## Slice 7. Links, images and embedded fonts

**Platforms:** macOS, iOS. **Depends on:** 4, 6.

**Scope**: all of [Decide what link taps, footnotes and images do in the book view](https://github.com/dimaportenko/ook/issues/17). Spec: [#180](https://github.com/dimaportenko/ook/issues/180), which also folds in #175 (the `↩︎` back-link draws as a box: the fallback chain) and #133 (the iPhone memory trace), and decides #131 (closed, not built: slice 7 adds no job or update kind to the worker).
- **Link regions** on `Page`, added to the gesture arbiter's tap order (ADR-0005). A tap on a link beats the edge zones (and, until #198, the chrome toggle). A finger swipe that starts on a link still turns the page; a mouse drag that starts on one selects, as anywhere on the page (rule 3). A long press on a link selects, with no link menu. A tap on a link while a selection exists clears the selection: the link row reads the selection at the press (as the swipe veto does); edge and centre taps wait for slice 9's deferral, as before (#180).
- Rune hit-tests the links: each text layer carries Rune's link spans (`El::link`, `on_link`), and `on_link` only feeds the arbiter. Links aren't Tab stops yet (Space stays a turn key, and a press never focuses a layer); keyboard and VoiceOver activation is slice 9's (#180).
- Internal links and noterefs jump through `resolve_internal_link` (a landing, as a ToC jump), with no back stack.
- `http(s):` and `mailto:` open through Rune's `Tx::open_url`; headless tests read `Runtime::take_url_requests` (no `Platform` service). Other schemes are ignored. A target outside the spine, or a missing fragment, logs a warning.
- A pressed highlight is Rune's link-span pressed paint (`LinkPaint::pressed`), drawn over the layer, not in the raster. macOS shows Rune's pointing-hand cursor over link spans.
- Replaced blocks: `img` and SVG (both files and inline `<svg>`) are decoded on the raster worker, inside the page's raster, with no separate image cache. An image alone in its block is a replaced block placed by its parent's `text-align`; one inside a line of text is a parley inline box; a floated one is a centred block (moved here from slice 6). The book's `width`, `height`, `max-width` and `max-height` on images (and the `width`/`height` attributes) are kept, within the column and the page (allowlist growth, ADR-0002). One that doesn't fit moves to the next page, and one taller than a page is scaled to fit. An SVG (inline or a file) wrapping one `<image>` (the cover idiom) draws that image; SVG text draws nothing (resvg is built as Rune builds it). An `img` inside an `a` is a link region. An image's `alt` is its accessibility label. Each image decode is caught on its own, so a bad image leaves an empty box and never fails the book. Video and audio show nothing (#180).
- Embedded fonts: `@font-face` with TTF, OTF, WOFF and WOFF2, plus IDPF and Adobe de-obfuscation, used under the Publisher font choice (the default). Every manifest stylesheet's faces register at open, in the book's own engine, so a chapter never lays out differently for which chapter was read first; a document's own `<style>` faces count for that document only. The book's `font-family` list becomes a per-character fallback stack in its own order: its embedded families keep their places, `serif` and `sans-serif` become the reading font at theirs, `monospace` Plex Mono (so a Hebrew book listing an embedded DejaVu after `serif` gets its Hebrew from DejaVu). A failure drops that family from the stack (#180).
- **The fallback chain (#175):** every stack ends with Literata, then IBM Plex Mono, so a char no family of the book's has comes from them; a char none of them has (a **missing glyph**) draws a placeholder, `�`, never a blank box, and debug builds log a chapter's missing code points once; invisible formatting chars (variation selectors, joiners) draw nothing. `just corpus` counts each book's missing glyphs per code point against a committed baseline, as a ratchet: a rise fails, a fall asks for a re-bless (#180, the slice-6 retro).

**Fixtures:** a links-and-noterefs case, an images case (JPEG, PNG, SVG file, inline SVG, the SVG cover idiom, one oversized, one inline, one floated), and a hand-built EPUB with an obfuscated WOFF2 font. Books CC0 or public domain; the font OFL with no Reserved Font Name, its licence beside it; images made for the fixture or public domain.

**Tests:**
- Page snapshots with link regions.
- Examples: `oversized_image_scaled_to_page`, `image_that_does_not_fit_moves`, `obfuscated_font_loads`, `failed_font_falls_back`.
- Headless:
  - `link_tap_beats_edge_zone`
  - `drag_from_link_still_turns`
  - `tap_on_link_with_selection_clears_selection`
  - `noteref_jumps_to_target_page`
  - `external_link_opens_via_platform` (reads Rune's `take_url_requests`)
- Golden PNGs: `golden/image_page.png`, `golden/embedded_font_page.png`.
- `just corpus`: the missing-glyph baseline. `just perf`: the worker's whole first open (`first_open_*`).

**By hand:** on macOS, the cursor changes over links and a noteref jump lands correctly. On an iOS device, an external link opens in Safari and an image-heavy book turns pages with no wait for rasters. An agent measures the **whole first open**, end to end (from `Book::open` to the first frame drawing the page: opening, the fonts, layout, that page's images, and the waits between; not one call inside it, #174), on the iPhone, under 300 ms ("Opening…", #130), for a plain, a long, an illustrated and two font-embedding books, before and after the slice; raster waits over 20 turns of an illustrated chapter (0); frames at rest after link jumps, on an image page and after returning from Safari; and the memory breakdown #133 asks for. No Rune bump is planned, so rule 13 owes nothing (#176's bump was walked in #162).

---

## Slice 8. Themes and reading settings

**Platforms:** macOS, iOS. **Depends on:** 4, 6.

**Scope**: all of [Decide how themes and reading settings reach the native app](https://github.com/dimaportenko/ook/issues/18). Spec: [#201](https://github.com/dimaportenko/ook/issues/201), which starts with the Rune bump slice 7 owed (#202: anomalyco/rune#6463 and #6665 are fixed upstream; rule 13's re-checks go to #207 and #208) and folds in #170 (Acknowledgements and third-party notices).
- `ook-core`: port `settings` (steppers, clamps, defaults and slugs; the CSS-generation code is dropped), plus a `settings` table migration (one row, ook-reader's slugs; each field falls back to its default on its own). Settings are global and saved on every change, in memory only for a loose book with no data folder.
- Bundled faces: Literata, plus Charter (Bitstream's licence, #201 decision 10), Source Sans 3 and Fira Sans, each in four styles, with their licences. Under Publisher the generic `sans-serif` is Source Sans 3 (#201 decision 3). A chosen face leads every non-monospace run, with the book's embedded families after it as per-character fallback only, then Literata and Plex Mono; `monospace` stays Plex Mono. Line length is in `ch` of the body's face (ADR-0002 addendum, #205).
- `Theme` gains an `accent`. The rune-kit `Kit` is built with `Kit::from_palette` and rebuilt when the theme changes, and every screen follows it. On macOS the window's colour scheme follows the theme, and on iOS the status bar. Images draw as they are on Night, and links stay in the ink (#201 decisions 4 and 5).
- A Settings screen, from a gear in the library's header, with "Reader theme" and "Acknowledgements" sections, laid out as ook-reader's (the AI section comes in slice 10). An in-reader **reading settings panel**: a popover from an "Aa" button in the book's header, beside the ToC button, never open with the ToC (#201 decisions 1 and 2), with `Select` and our own −/+ stepper (rune-kit's `NumberField` is an editable text field).
- Live apply, two costs:
  - a theme change only re-rasters, and the page, header and panel switch together in the frame the current page's new raster lands; the layout key leaves the theme out
  - a typography change or a resize re-applies `ReadingSettings` over the cached cascade (the cascade is settings-free, and the worker keeps each window chapter's styled blocks, so a change never re-parses) and re-lays out off the UI thread; the latest change wins, the old page stays until the new one is ready, and the new page snaps in
  - the position holds throughout

**Tests:**
- Ported: the `settings` stepper, clamp, slug and table tests.
- Examples: `theme_change_does_not_relayout`, `typography_change_reuses_cascade`, and the property `restyled_layout_equals_fresh_layout`.
- Headless: `font_size_change_keeps_anchor`, `rapid_changes_latest_wins`, `settings_persist_across_restart`, `chrome_follows_theme`, `theme_change_swaps_page_and_chrome_in_one_frame`, and the panel's input rows (#201, "Input overlaps").
- Golden PNGs: `golden/p1_night_literata.png`, `golden/p1_sepia_fira.png`, `golden/p1_day_charter_large.png`.
- a11y goldens `a11y/settings.json` and `a11y/reading_settings_panel.json`.
- `notices_cover_every_locked_crate` (since #260 `notices_cover_every_shipped_crate`): the generated notices (`just notices`, cargo-about) name every crate, font and hyphenation pattern shipped.

**By hand:** step every control on macOS and on an iOS device. An agent measures on the iPhone (#207), each from the control's release to the first frame drawing the result: a theme change under 100 ms; a typography change under 250 ms on the longest chapter (Eliot's `poetry.xhtml`); five quick steps under 400 ms from the last; 0 raster waits in 5 turns after a change; the panel (also after a typography change lands), its open listbox, the Settings screen and the library under Night at 0 frames at rest, and frames stopping within about 800 ms after the panel opens or closes; the first open under non-default settings under 300 ms; the settings save p99 under 2 ms. Rule 13 after #202's bump: frames at rest and the #133 footprint are re-measured in #207, and the walk (#208) reruns the iOS selection and VoiceOver spot checks.

---

## Slice 9. Selection and VoiceOver

**Platforms:** macOS, iOS. **Depends on:** 5.

**Scope**: Spec: [#216](https://github.com/dimaportenko/ook/issues/216), which starts on Rune `4007e61` with **no bump first** (slice 8's #207 and #208 judge that pin, and the phone is theirs until both close; a bump comes once, before the measurements, and only if the selection-menu feature or rune#6618 landed). Folds in #167, #179, and the slice-7 and slice-8 leftovers #180, #184 and #186. The tickets are #217–#224, in order #217 → #219 ∥ #220 → #218 → #221 → #222 → #223 → #224; #221 (the bump) closes unbuilt if nothing landed.
- **Selection**, per [Decide the selection → chat flow](https://github.com/dimaportenko/ook/issues/19) as amended by #24:
  - macOS: drag to select, double-click for a word, Cmd-C to copy with soft breaks left out.
  - iOS: long-press selects a word, and Rune's native handles and edit menu work on our `selection_group`.
  - On both: double-tap selects a word. A single tap in an edge zone waits for the double-tap window before it turns; this replaces slice 5's immediate tap. **The window is Rune's, not ~300 ms:** Rune counts a double press with the system double-click interval (0.5 s by default, on iOS too) and selects a word on the second press, so a shorter wait would turn the page and select a word. Mouse clicks wait too. A tap on a link still follows at once, and a centre tap does nothing at once. The wait sits behind one switch, so the fallback (double tap selects only in the page's centre, edge taps turn at once) is a small change if the walk finds the wait too slow (#217).
  - A selection stays on one page. A tap anywhere on the page clears it and does nothing else; a turn by key, wheel or VoiceOver clears it too.
  - The selection maps to a `TextAnchor` range through `ook-layout` (`Book::selection_range`, end exclusive; ADR-0003 addendum), read on demand (#219). Also #167: the justified line's trailing-space box.
  - Long press, double tap and the selection veto are rows in the gesture arbiter (ADR-0005). A selection gesture never becomes a tap or a swipe. No `Input::LongPress`: Rune's long press owns its sequence. The double tap reaches the arbiter as a second `Down` within the window and slop of the waiting tap.
  - Feed the arbiter's `Scene::selection` together with the edge-tap deferral (ADR-0005 rule 4 (a), #79), which it now can (#217).
  - **The selection menu (#179):** Copy, Look Up and Search Web. At the pin Rune's iOS edit menu drops UIKit's suggested actions, and nothing adds items to selectable text's menu or looks a selection up. It needs one Rune feature (an `El::selection_menu` and `Tx::look_up`), **posted as anomalyco/rune#6823**, which Rune shipped in anomalyco/rune#6830. Slice 9's second bump (#237, Rune `54226f6`) picks it up: the page sets the menu to Copy, Look Up and Search Web on both platforms, and #179 closes. Search Web is `tx.open_url` with a search URL, Google provisionally (#222).
- **Accessibility**, per #23:
  - VoiceOver/AX activation of a link, text or image, follows it, as `Input::Activate`, not a fake pointer tap (#180, #184; #218).
  - An image on its paragraph's first line (a drop cap) is read before that paragraph; any other inline image after it (#186; #218).
  - An image link with no `alt` gets a fallback label: the web host for `http(s)`, the address for `mailto`, the target chapter's title for an internal link (#184; #218).
  - "Next page" and "Previous page" custom actions on the document, and on each paragraph for iOS as the simulator walk of the tree decides (#220).
  - Two accessibility-only "Previous page" and "Next page" buttons (**turn buttons**), "Previous page" before the page's text and "Next page" after it, taking no presses, so a tap or click still reaches the arbiter (#220).
  - `tx.announce("Page n of m")` on a turn (with the chapter's label first when the turn crosses a chapter), with focus moving to the new page after an assistive turn (#220).
  - only the current page in the tree
  - every chrome icon button labelled, including close-book
- **Rune gaps** (follow `delegating.md`): the selection menu's feature is needed; possible: no public double-click interval reader (#217), the iOS document's actions or press-transparent buttons (#220).

**Tests:**
- Headless: `double_click_selects_word`, `double_tap_defers_single_tap`, `selection_maps_to_anchor_range`, `copy_omits_soft_breaks`, `selection_does_not_cross_page`, `next_page_action_turns_and_announces`, plus the spec's per-ticket sets (the arbiter's wait and drops, `turn_clears_selection`, `turn_buttons_do_not_take_taps`, `voiceover_activates_link`, `image_link_without_alt_is_labelled_by_target`, `drop_cap_reads_before_its_paragraph`, `selection_menu_offers_copy`).
- `ook-layout`: `offset_maps_to_anchor_through_segments`, `range_skips_soft_breaks_and_drawn_hyphens`, property `selection_range_round_trips`, `justified_line_trailing_space_stays_in_column`.
- a11y goldens: `a11y/book_page.json` (updated), `a11y/book_page_after_turn.json`, `a11y/image_page.json` (updated).

**By hand.** An agent measures on the iPhone (#223, after #207 and #208 close), against the spec's budgets: an edge tap turns no later than the double-tap window plus two frames (516.7 ms from release to the first frame with the strip moved; one frame was the first budget, and #241 changed it: the wake is anchored to the frame clock of the poll that heard the release, and Rune's iOS host restarted a paused display link late, rune#6966, fixed at Rune `c329937` by rune#6972: #265's re-measure has every view run within 516.7 ms and 57 of 60 presents within, so the budget stays at two frames), with 0 frames drawn during the wait; the double tap (recorded, flagged over 100 ms) and a VoiceOver turn (within 2 frames); frames stopping within ~800 ms of a turn's accept; hitches with VoiceOver on against off (flagged over 2× the VoiceOver-off ratio, or over #147's reading); 0 frames at rest with a selection shown, after a double tap, after a VoiceOver turn and after an edge tap's turn; the accessibility tree after a turn on the Mac (flagged over 4 ms). The user's walk (#224) is the VoiceOver and selection checks deferred by #23 and #24, plus the wait's feel:
- macOS selection: a right-click on the selection offers Copy, Look Up and Search Web (#237); Look Up by Force Click and ⌃⌘D works on a word.
- macOS VoiceOver, by ear (paused, see `docs/agents/delegating.md`):
  - the page reads
  - the Headings rotor works
  - line, word and character navigation work
  - Next page works from the Actions rotor
  - Open question 1: is the page read twice (the value and then its children)? If so, drop the document's value.
  - Open question 2: what does VO+A do inside the caret-browsing document? Write down the behaviour.
- iOS VoiceOver, by ear (paused, see `docs/agents/delegating.md`): the word, character and line rotors work, the turn buttons and a paragraph's actions turn, the announcement is heard, a link activates, a drop cap reads first, and slice 8's panel and Settings screen read by ear.
- iOS selection on a device:
  - native handles appear on page text, and a double tap selects a word
  - the edit menu on read-only text shows Copy, Look Up and Search Web (#237); write down what it shows
  - three quick taps in an edge zone leave one word selected and then cleared, with no turn
  - dragging a handle to the edge never turns the page
  - frames at rest hold with a selection shown
- The feel of the edge tap's wait on both platforms (the user judges it; #217's switch is the fallback).
- Rule 13's rerun (selection, link tint) if #221 bumped Rune. (VoiceOver through a page is paused; see `docs/agents/delegating.md`.)

The provisional decisions on #216's comment (the wait, mouse clicks, a turn clearing the selection, Google as the engine, the turn buttons' order, the announcement, links not Tab stops, the drop cap's order, and comparing against ook-reader in the walk) were taken while the user was away; the walk's sign-off asks for each.

---

## Slice 10. AI keys, models and prompt templates

**Platforms:** macOS, iOS. **Depends on:** 4, 8.

**Scope.** Spec: [#244](https://github.com/dimaportenko/ook/issues/244). Its decisions were accepted by the user. Its tickets are #245–#250, #252 and #253, in this order:
- #245 first;
- then #246;
- then #247 and #248 in parallel;
- then #249, #250 and #252, in sequence.

#253 (Gemini) comes last and blocks nothing: slice 11 doesn't wait for it.

- **Rune bump first (#245):** to `dev`, which picks up rune#6618, #6905 and #6664 (all fixed upstream on 2026-12-13) and the public double-click interval (rune#6859). It drops the #239 workaround and un-ignores the fixed `rune_gap_*` tests. Rule 13's re-checks go to #250 and #252.
- **The OpenAI-compatible provider first, and the default.** In ook-reader that means OpenAI's own endpoint (`https://api.openai.com/v1/chat/completions`), streaming SSE, a Bearer key, `reasoning_effort: "none"`, and one hard-coded model, `gpt-6-luna`. There's no `/v1/models` call. The OpenCode Zen provider, the one other "compatible" endpoint, was removed from ook-reader on 2026-10-18. The default chat model is Luna (ook-reader's was Gemini Flash Lite). A saved pick the catalogue no longer offers falls back to it. **Gemini is ported last (#253).** The catalogue is then Luna, Gemini Flash Lite, Gemini Flash.
- **`ook-ai` (#247):**
  - ports `ai/*` (completions, prompt, sse; gemini in #253), `ai_client` and `chat` (`Conversation`), with their tests, replayed from recorded transcripts;
  - async (reqwest + tokio) and Rune-free;
  - **`chat/markdown` isn't ported:** `rune_kit::Markdown` renders replies (#16), and its `safe_href` rule moves to slice 11;
  - `ook-ui` doesn't depend on `ook-ai` until slice 11, so the apps don't grow in this slice.
- **`ook-core`:**
  - `ai`: `Provider`, `ChatModel`, the catalogue, the default, and the Ukrainian default template word for word;
  - `secrets` (#246): the `SecretStore` trait, `Memory`, the `api_key` entries `openai-api-key` and `gemini-api-key`;
  - migration 3 (#248): `chat_model`, `global_prompt_template`, and `book_prompt_templates` (with `ON DELETE CASCADE`);
  - the template fallback book → global → default, where a blank or inherited text means "follow".
- **The keychain goes through Rune's `rune::credentials`**, not #20's `keyring-core` + `apple-native-keyring-store` (ADR-0007, #246). It keeps the same service (`com.dimaportenko.ook`), accounts and keychains: the login keychain on macOS, and the data-protection keychain on iOS with the `keychain-access-groups` entitlement. Calls run off the UI thread, and the keychain is never read at launch. Headless runs use Rune's memory store. A live `#[ignore]` round trip is the gate, and ook-reader's crates are the fallback.
- **`ook-ui`:**
  - Settings › AI, between Reader theme and Acknowledgements: the OpenAI group (key status *Key set* / *Not set* / *Secret store unavailable*, a secure field, Save, Forget, and the 30-day retention note), then Gemini (#253), then the global template with **Reset to default** (#248);
  - the reading-settings panel's **This book** group: *Following global* / *Custom template*, **Use global** (#249);
  - templates save 0.5 s after typing stops, on blur and on close;
  - a focused field in the panel takes the turn keys and Escape-while-composing (an ADR-0005 addendum).

**Tests:**
- Ported: `ai/*`, `ai_client`, `chat`, `secrets/*`, the chat-model and library template tests. `chat/markdown`'s are dropped, with the reason in the commit.
- Provider tests replay recorded transcripts and never touch the network. Each provider gets an `#[ignore]` live smoke test that reads its key from the environment (`OPENAI_API_KEY`, `GEMINI_API_KEY`), run by `just smoke`, never in CI.
- Headless (`Memory` and a failing store): `save_and_forget_key`, `key_status_unavailable_disables_save_and_forget`, `launch_never_reads_the_keychain`, `global_template_reset`, `book_template_follows_global_until_edited`, `use_global_clears_override`, `book_template_keys_never_turn_the_page`, plus the spec's per-ticket sets. a11y goldens: `a11y/settings_ai.json` (new), plus `settings.json` and `reading_settings_panel.json` (updated).

**By hand.**

An agent (#250) measures on the iPhone, against the spec's budgets:
- saving a key and showing the key status, each under 250 ms;
- the template save's p99 under 2 ms;
- a template keystroke, recorded and flagged over 2 frames;
- 0 frames at rest on Settings › AI and the panel;
- a cold launch under 1 s with 0 keychain calls, and no growth in the app binary's size (`ook-ai` isn't linked);
- rule 13's frames at rest.

The agent also:
- checks the iOS accessibility tree in the simulator;
- runs a keychain round trip in the simulator (save, relaunch, *Key set*, Forget);
- runs `live_keychain_round_trip` on the Mac;
- makes the `--snap` PNGs for the walk (Settings › AI wide and narrow, the panel in each theme).

The user walks (#252):
- macOS:
  - the keychain item shows under the new service, and the key survives a relaunch;
  - Always Allow on a rebuilt dev binary's prompt;
  - both templates edited, with Reset to default and Use global;
  - typing in the panel's editor never turns the page;
  - VoiceOver by ear over Settings › AI and the panel (on the Mac only, not the phone) (paused, see `docs/agents/delegating.md`);
- iOS device:
  - **secure entry** in the key field: no preedit, the secure keyboard, no autocorrect, and paste works;
  - the key survives a relaunch and an install over the old build;
  - **marked text** (a CJK input method) and dictation in both template editors;
  - the keyboard never covers the panel's editor, and typing there never turns the page;
  - rule 13's iOS selection and text-input re-checks after the Rune bump;
- `just smoke` with their own key;
- Settings › AI and the drawer side by side with ook-reader (decision 11);
- the Gemini key row (Save, Forget, its keychain item) and `GEMINI_API_KEY … just smoke`, which move to the next walk if #253 lands after #252.

---

## Slice 11. Chat

**Platforms:** macOS, iOS. **Depends on:** 9, 10.

**Scope.** Spec: [#264](https://github.com/dimaportenko/ook/issues/264). It covers the rest of [Decide the selection → chat flow](https://github.com/dimaportenko/ook/issues/19), as amended by #24, wired as [Survey async streaming inside Rune's event loop](https://github.com/dimaportenko/ook/issues/16) describes, with #259 folded in. Its tickets are #265, #266, #259, #267–#272:
- #266 (the tracer) and #259 start at once;
- #265 (the Rune bump) starts its code at once, and does its phone step once #250 frees the phone;
- #268 follows #266;
- #267 follows #265, #266 and #259;
- #269 and #270 in parallel after #267;
- then #271 (after #260 too), then #272.

The order is sequential from #267 on. The user accepted the spec's 12 decisions as recommended; each is marked below.

- **Rune bump (#265):** to `dev`, which picks up rune#6972 (the late iOS `wake_at`, rune#6966, #241) and the Markdown fixes rune#6981 and rune#7070. It re-measures #241's edge tap on the phone, and updates the late-wake docs to say "fixed" or "still open", whichever the re-measurement shows. (Done in #281: the wake is fixed; see `docs/measurements.md`, "Slice 11. Rune bump to `c329937`".) It doesn't block the tracer, which draws plain text, but it blocks the first ticket that renders Markdown (#267).
- **The tracer (#266):** a real streamed reply on screen as early as possible.
  - `ook-ui` links `ook-ai`.
  - One current-thread tokio runtime on its own thread, built at the first send, never at launch.
  - One task per reply, aborted by Stop, Reset or closing the panel or the book, with a generation number so late pieces are dropped.
  - The task wakes the app only when the inbox goes from empty to not empty. `poll` drains it at most every 1/30 s on a keyed wake (Rune's frame clock), and returns `true` only on a change. (1/20 s from #289 to #301: on the iPhone, Rune `c329937` kept its display link running for a wake that close, ~115 frames a second, until anomalyco/rune#7951.)
  - The fake is a **scripted provider** (`ook-ai`'s `testing` feature): it replays recorded transcripts through the real `read_stream`, with chunks released by the test.
  - The key is read in the send's task (`provider_for`), never on the UI thread or at launch.
- **Ask AI** in the chrome, trailing, after the ToC button.
  - With a selection, it takes the passage (`TextSelection::text()`, capped at 4,000 chars by `render`), clears the selection, opens the panel and sends.
  - With no selection it opens an empty chat.
  - The panel is modal (decision 3). With it open, Ask AI sends the passage as another message when idle, or puts it in the composer as a draft while a reply streams. #268 found that no input reaches that branch at the pin: Rune hides the chrome from VoiceOver past the modal, refuses a selection on the page under it, and drops the page's selection as the modal mounts. The branch is kept for a non-modal panel (the cut list).
  - On the iPhone the chrome's Ask AI takes the word a long press selected, with the edit menu up. The edit menu shows **Copy | Look Up | Search Web | Ask AI** in one row, with no "›" overflow (#268, in the simulator).
  - **Ask AI is also the selection menu's fourth item** on both platforms (decision 1): Rune's `El::selection_menu`, rune#6830, made it possible (#268). Slice 16 adds Speak as the fifth.
- `render` (`ook_ai::prompt::render`) fills `{title}`, `{author}`, `{chapter}` (the ToC label) and `{selection}` (block-quoted, and appended if the template doesn't use it), from the book's template through the book → global → default fallback.
- **The chat panel** is our own surface on both platforms (decision 2), since `rune_kit::Sheet` has no side presentation (a Rune gap is drafted on the spec):
  - macOS: a right-edge panel `min(42rem, window)` wide over a dimmed scrim;
  - iOS (and narrow windows): full width inside the safe area, a swipe right closes it, and the composer sits above `Cx::keyboard_inset()`.

  Close, Escape (unless composing) and the scrim close it.
- **Streaming:**
  - a static "Thinking…", then `rune_kit::Markdown` (the `markdown` feature only: plain monospace code, decision 5; streaming and selectable; no reveal fade and no spinner, decision 4; images as alt text, never fetched);
  - the panel follows the end unless you've scrolled up (decision 9);
  - **Stop** keeps the partial reply, and so does an error after text (#259, decision 6);
  - an error shows as one short inline line, with the provider's own message, never the raw body (decision 7);
  - follow-ups send the full history;
  - **Reset** clears the chat (ook-reader's, decision 11);
  - a 10 s connect timeout and, if reqwest offers it, a 60 s idle-read timeout, with no total-request timeout (decision 8);
  - nothing of a chat (messages, passages, replies, `ChatError`) is ever logged (an ADR-0007 addendum).
- Links in a reply open only through ook-reader's `safe_href` rule (`http`, `https`, `mailto`), moved here from `chat/markdown` (not ported in slice 10, #244 decision 8), including Rune's own Open Link menu item (#270).
- Input: Enter sends, Shift+Enter adds a newline, and Enter during IME composition doesn't send.
- **The model picker** (`Select::grouped`, by provider) is saved. If the saved model is gone, it falls back to the default, Luna (#244 decision 2).
  - With a key missing, the panel says "Add your {provider} key in settings to chat."
  - The key's status is read off the UI thread when the panel opens and when the model changes, never at launch (ADR-0007, #269).
- One chat lives in memory, and closing the panel ends it. Its entries are **messages** (a **page turn** is navigation).

**Tests:**
- Headless, with the scripted provider:
  - `ask_ai_takes_and_clears_passage`, `ask_ai_without_selection_opens_empty_chat`, `ask_ai_with_open_panel_adds_message`, `selection_menu_offers_ask_ai`;
  - `stream_appends_and_settles`, `stop_keeps_partial`, `error_shows_inline`, `error_after_text_keeps_the_partial`, `follow_up_sends_history`;
  - `enter_shift_enter_and_ime`, `missing_key_message`;
  - `streaming_lets_the_ios_display_link_rest` (#289; `wakes_coalesced_to_30hz` until then), `no_frames_at_rest_after_stream`, `launch_starts_no_chat_runtime`, `late_deltas_after_stop_are_dropped`;
  - `tap_on_scrim_closes_chat_without_turning`, `turn_keys_never_turn_with_chat_open`, `swipe_right_closes_chat`;
  - `an_unsafe_reply_link_opens_nothing`;
  - plus the spec's per-ticket sets.
- `ook-ai`: #259's transcripts (the expected names `openai/error.sse` and `gemini/error.sse`, the latter from #259's comment) and the dropped-connection replay.
- a11y goldens: `a11y/chat_panel.json` (new), `a11y/book_page.json` (updated).
- Ported: the `ask_message`, `sends` and `safe_href` tests.

**By hand.**

An agent (#271) measures on the iPhone, against the spec's budgets, with a probe build's scripted replies (never the network, never a key):
- Ask AI to the panel within 2 frames;
- a piece to the present, p95 ≤ 1/30 s + 1 frame (41.7 ms at 120 Hz, 50 ms at 60 Hz; 1/20 s + 1 frame from #289's drain change until #301 put the drain back);
- **≤ 30 fps** while a reply streams;
- the frame's cost on a long Markdown reply (p95 ≤ 8 ms);
- 0 frames at rest with the panel idle, after a reply, after Stop and after an error, and none while waiting for the first piece;
- a cold launch under 1 s with no keychain read and no chat runtime;
- the Power Profiler figure for a 60 s reply;
- the binary's growth, after #260;
- rule 13's frames at rest at the new pin.

The agent also checks the iOS accessibility tree and the panel (swipe, keyboard) in the simulator.

The user walks (#272):
- macOS: a real streamed reply from a passage; a follow-up, Stop, Reset; Ask AI from the right-click menu; Gemini; a wrong key and no network each give one short error line; VoiceOver by ear over the panel (on the Mac only, not the phone; paused, see `docs/agents/delegating.md`);
- iOS device: a real reply from the chrome and from the edit menu; the keyboard never covers the composer; **marked text** (CJK) and dictation; the swipe right; a reply across locking the phone;
- `just smoke` with their own keys, rule 13's re-checks after the bump, and the chat side by side with ook-reader's (decision 12).

---

## Slice 12. Parity sign-off

**Platforms:** macOS, iOS. **Depends on:** 1–11.

**Done, and parity is reached.** The user signed "parity reached, VoiceOver not verified by ear" on [#304](https://github.com/dimaportenko/ook/issues/304) on 2026-12-16, at `450515b` (Rune `47afa67`), after both walks passed (Mac, and the iPhone's 20 items). The retro is on [#300](https://github.com/dimaportenko/ook/issues/300); the table and the accepted after-parity list are in [`parity-signoff.md`](parity-signoff.md). Slice 13 is next.

**Scope.** Spec: [#300](https://github.com/dimaportenko/ook/issues/300). Its tickets are #301–#304: #301 (the Rune bump) first; then #302 (the device round and the measurements audit, agent) and #303 (the sign-off's setup, agent) in parallel; then #304 (the walk, human). The one-time import from ook-reader was taken out of this slice (the user doesn't need it for now). It's on the cut list, and #300's "Deferred: the import" holds its design and three findings against #11.
- **Rune (#301):** one bump comes first, to a rev with `dd9ea02` (anomalyco/rune#7951, which fixes rune#7932, merged 2026-12-15). It puts the chat's drain back to 1/30 s (#289) and re-models `streaming_lets_the_ios_display_link_rest` for Rune's new keep-link rule. The sign-off judges that pin.
- **The parity table:** §1 of the [ook-reader inventory](https://github.com/dimaportenko/ook/blob/research/inventory-ook-reader/research/inventory-ook-reader.md), item by item. Each row is marked the same, changed by a named decision, a gain, or cut, with its evidence (a named test, an a11y golden, a snap, a measurement) filled in by an agent. The import's row is marked cut.
- **VoiceOver by ear is skipped** (paused, `docs/agents/delegating.md`), and parity is signed "VoiceOver not verified by ear". The headless a11y goldens and the simulator's iOS tree still count.
- **After parity, not blockers:** #290, #291, #292, #297 (chat timing), #275, #293 (VoiceOver), #287, #197, #233, and the import.

**Tests:** none new beyond #301's bump (the suite at the new pin, the model re-done for the new rule at 120 Hz and 60 Hz, fixed `rune_gap_*` tests un-ignored). The table's evidence column checks that each named test exists and passes at the pin.

**By hand.**

An agent (#302) measures on the iPhone at the new pin, in one round under `measuring-on-device.md`'s storage rule:
- #296: power over 60 s (a streamed reply, a still page), the cold launch under 1 s, and the caret window;
- #289's device check, with the drain back at 1/30 s: ≤ 30 frames in every 1 s window while a reply streams, against a control run at 1/20 s;
- rule 13 at the final pin: frames at rest on every screen and with a selection, the whole first open, the edge tap, and hitches over 20 turns.

The agent also audits `docs/measurements.md`, so every budget row has a reading or names its open issue. Another agent (#303) fills in `docs/parity-signoff.md`, checks the iOS tree in the simulator, and seeds the walk libraries from public-domain books only.

The user walks (#304):
- **macOS**, in the seeded walk library (`just walk --library`): the grid; Add through the open panel; a kept position across a relaunch; trackpad, wheel and keys; chapter boundaries; every reading setting; selection and the right-click menu; a noteref; the window frame; one real chat question; one launch of Ook.app.
- **The iPhone**, 19 items: the earlier slices' finger and eye items not walked at the new pin (1–15), and the four a Rune bump reopens (16–19), listed in #304 and #300:
  1. a cold launch;
  2. rotation;
  3. background and foreground;
  4. safe areas;
  5. the ToC;
  6. cross-chapter turns;
  7. import from Files;
  8. kill and relaunch;
  9. a delete;
  10. a drag, a flick and a cancel;
  11. Reduce Motion;
  12. Safari and back;
  13. an image-heavy book;
  14. every reading setting;
  15. selection and the edit menu;
  16. secure entry in the key field;
  17. marked text (CJK) and dictation in both template editors and the chat composer;
  18. the keyboard never covers an editor or the composer;
  19. a real chat reply from the chrome and the edit menu, and the swipe right to close.
- **The sign-off box:** "parity reached, VoiceOver not verified by ear".

Parity is reached when the sign-off passes.

---

## Slice 13. Paper & Glass: Ook's UI and design system

**Platforms:** macOS, iOS. **Depends on:** 11 (the code it restyles). It comes after parity, but **the user started it before slice 12's walk (#304) was signed**, and **postponed every phone step and every step that needs a person** (slice 12's #302 and #304 included).

**Scope.** Spec: [#318](https://github.com/dimaportenko/ook/issues/318), reconciled with `main` at `32ed569` in its comment, whose seven decisions the user confirmed. Its tickets are #322–#330. Paper carries content; glass marks controls. It gives one visual language to the library, the book's chrome, the ToC, the reading settings panel, the chat panel and Settings. It adds no new feature, gesture, setting, storage or crate.
- **The palette (#318 §2) replaces #18 and #201's Day and Night colours** (Sepia keeps its three). Confirmed by the user. Saved slugs, the Day default and the whole-app scope stay, and there's no migration.
- **Glass** is Rune's `El::backdrop_blur` (20 pt, 1.55× saturation) with a tint, a rim and soft shadows. **A real blur only over changing content** (the ToC, Aa and the listboxes, the delete dialog, the chat's controls); the chrome, the library's tools and Settings' groups get the flat composite of the same tint, rim and shadows. Under Reduce Transparency it's an opaque fill. **Rune stays at `47afa67`**, the pin slice 12 judges: no bump in this slice. Everything #318 relies on was checked in that rev's source.
- **Accessibility:** focus rings are 2 pt in the accent with a 3 pt gap, shown only once the keys move focus on the Mac and never on iOS (#351, the user's call: Cancel has the focus as the dialog opens, and its ring shows after Tab). VoiceOver by ear is paused (`docs/agents/delegating.md`): the headless a11y goldens and the simulator's iOS tree are the checks.
- **Budgets:** the Release binaries flag growth over 256 KiB per platform and ask the user at 1 MiB. Every PR reports the `ook-ui` `app` test binary's time (#314).

**Tickets, in order:** #322 (the tracer: palette, roles, the delete confirmation; starts once #314's fix is merged), then #323 (library) and #324 (chrome, ToC, Aa and the shared controls; folds in #287) in parallel, then #325 (chat) and #326 (Settings, AI, Acknowledgements), then #327 (reduced transparency, reduced motion, contrast), then #328 (measurements without the phone, and the walk's setup). **Postponed by the user:** #329 (the device round, after #302) and #330 (the walk).

**Tests.** The headless runtime's pixel assertions on regions and the existing a11y goldens, re-blessed with reviewed diffs. No screen-sized PNG goldens: "pixel goldens of the UI chrome" stay on the cut list. The palette re-blesses the Day and Night `ook-layout` goldens (11 of 12; `p1_sepia_fira.png` stays). The test loop's budget applies.

**By hand.** An agent measures what needs no phone (#328): binary sizes, headless frames at rest on every surface, the simulator's iOS trees, and screenshots of the GPU glass from the simulator and from a short run of its own dev-build Mac window on a temp data folder (`docs/agents/running-the-app.md`, "Slice 13's agent-owned Mac window"). Settings › AI and the chat panel come from the simulator with a made-up key, never from that window: they query the login keychain (ADR-0007). These are interim evidence: the simulator doesn't count for iOS. **Postponed by the user**, after #302:
- the iPhone round under `measuring-on-device.md`'s storage rule (#329): frames at rest on every surface, the cold launch, hitches, the stop after a turn or a popover, and the streaming bound;
- the user's visual walk on the Mac and the iPhone, with no VoiceOver (#330).

**Slice 12's sign-off and slice 13 (decided by the user):** parity is signed at `450515b`, the commit #304 names. Slice 13 merges to `main` without waiting, and #303's evidence, snaps and trees and #304's walk aren't reworked. (Had #304 moved to a later commit, #303's table, snaps and trees and #302's frames at rest would have been redone on the new look.)

---

## Slice 14. Book-wide pages and the scrubber

**Platforms:** macOS, iOS. **Depends on:** 13 (its glass and focus rings). Post-parity.

**Scope.** Spec: [#359](https://github.com/dimaportenko/ook/issues/359), with the user's decisions and answers of 2026-12-19 (no question open). It takes "book-wide progress and book-wide page counts" off the cut list.
- **The page count is real screens** (ADR-0008): a second engine on a thread of its own, at utility QoS, lays out every spine item under the window's layout key in the background, a second after the page is drawn, and sends the whole count at once. Kept in memory only, per key; a book is counted again each time it opens.
- **The folio** says `124 of 380 · 9 of 12 in chapter` (at every width; #398), the chapter part alone until the count is in. The page's label and the turn announcement go book-wide with it.
- **The scrubber** floats over the bottom of the page on glass, shown only from the folio (a tap, a click, ⌥⌘G, Return on the focused folio), with no relayout. A tap on its track jumps, on touch too. A press on the page while it's shown only hides it.
- **Rune stays at `47afa67`.** VoiceOver by ear stays paused: the headless a11y goldens and the simulator's iOS tree are the checks.

**Tickets, in order:** #360 (the tracer: the counter and the folio, end to end, with this section and the cut-list moves), then #361 (the count's lifecycle: the 4-key cache, live resize, the memory warning, the debug cross-check) and #362 (the folio button and the floating scrubber) in parallel, then #363 (keys, focus and VoiceOver) and #364 (the bubble and the comfort sweep) in parallel, then #365 (measurements without the phone). **Waiting for the user:** #366 (the device round, when the phone is lent) and #367 (the walk).

**Tests.** The counter is held in every headless test but those that count (`testing::counting`, on `links.epub` or `images.epub`; at most one counts pg1661). Pixel assertions on regions and the a11y goldens, re-blessed with reviewed diffs; no screen-sized PNG goldens. Every PR reports the `app` binary's time with its `deps` counts, and the Release sizes.

---

## Slice 15. Page numbers in the table of contents

**Platforms:** macOS, iOS. **Depends on:** 14 (its page count, cache and folio gate). Post-parity.

**Scope.** Spec: [#374](https://github.com/dimaportenko/ook/issues/374), with the user's decisions and answers of 2026-12-20 (no question open).
- **Exact pages:** each ToC entry shows the book-wide page a tap on it lands on, fragments included. The counter records each ToC target's page in its chapter as it counts, by the navigator's own rule, so the number and the landing agree. In memory only, per layout key (ADR-0008's addendum).
- **Blank until counted:** the numbers' column is reserved (four digits wide; a book over 9,999 pages widens it once when the count lands), so rows don't move, and the numbers fade in together in about 0.2 s when the count lands (at once under Reduce Motion). They follow the folio: a resize, a rotation or an Aa step blanks them until the new key is counted or recalled; a theme change keeps them.
- **The look:** right-aligned, the quiet text role, tabular figures; the current entry keeps its highlight; titles wrap and numbers never do.
- **VoiceOver reads the titles only:** the numbers are hidden from accessibility. VoiceOver by ear stays paused.
- **Rune stays at `47afa67`.**

**Tickets, in order:** #375 (the tracer: the shared resolution, the counter's ToC pages, the reserved column, the numbers in one frame), then #376 (edge cases and lifecycle) and #377 (the fade, contrast and long titles) in parallel, then #378 (measurements without the phone). **Waiting for the user:** #379 (the walk). The two ToC device readings (the open, numbered ToC at rest; frames stopping after the fade) join the phone round #366 if slice 15 has merged by then, otherwise #379's iPhone half takes them.

**Tests.** As slice 14's: the counter gated, counting tests on one small book built in the test; pixel assertions on regions; the a11y goldens unchanged; no screen-sized PNG goldens. The loop is at its limit (#365), so every PR reports the `app` binary's time with its `deps` counts.

---

## Slice 16. Read the selection aloud

**Platforms:** macOS, iOS. **Depends on:** 9 (the selection and its menu). Post-parity.

**Scope.** Spec: [#385](https://github.com/dimaportenko/ook/issues/385), with the user's answers of 2026-12-21 (no question open).
- **Speak** is the selection menu's last item (Copy · Look Up · Search Web · Ask AI · Speak). It reads the selection aloud through Rune's `speech` feature (`AVSpeechSynthesizer`). While it reads, the item is **Stop Speaking**. Reading draws no frames: word boundaries wake nothing, and the app wakes once, when the reading ends.
- **A popup beside the selection** (#407, the user's choice of 2026-12-22, replacing "Stop Speaking is the only control"): one play/stop button that comes with Speak. It stops the reading, then reads the same passage again, any number of times, with the selection kept. It goes with its selection. On iOS it sits clear of the selection's handles and of the edit menu, if that's opened again. The end of a reading redraws the view once, for its icon.
- **A reading belongs to its selection:** a tap, a turn, a new selection, Ask AI or closing the book stops it. On iOS, leaving the app (Home, another app, the lock) stops it too; Control Center or a banner over Ook doesn't. The Mac keeps reading in the background.
- **The voice:** Ook picks it from the installed voices. It follows the innermost `xml:lang` around the whole selection, then the document's, then the book's `dc:language`, skipping private-use tags and languages with no voice; else the system's. Among a language's voices: the tag's region, then the default voice's, then the language's home region (`fr` → `fr-FR`, #405), then quality.
- **iOS audio:** `.playback` with `.spokenAudio`, heard with the Silent switch on, ducking other audio. It's set from Rust in `ook-ios` just before a Speak, and let go when the reading stops or ends, on a worker thread: `setActive` blocks, ~0.58 s to deactivate (#410). The UI thread waits for neither call. The first Speak also waits for the installed voices, which Rune lists on its own thread, ~0.15 s on the iPhone (#411, #440), and reads in the system's default voice if they never come. Rune can own the session since #440's bump (anomalyco/rune#11546), but Ook keeps its own: `ook-ios`'s `session.rs` says why.
- **Rune stays at `47afa67`**, with `speech` turned on (#307: a Rune feature stays off until a ticket needs it). VoiceOver is out of this slice's scope: its interaction with speech is untested and deferred.

**Tickets, in order:** #386 (the tracer: Speak and Stop Speaking end to end), then #387 (the passage's language and the voice), #388 (what ends a reading, and the overlaps) and #389 (the iOS audio session) in parallel, then #390 (measurements without the phone). The device readings join #366. Added after the user tried a prototype: #407 (the popup). **Waiting for the user:** #391 (the walk, on the Mac, the iPhone and the iPad Pro 11", eye and ear only).

**Tests.** `Speech::fake` is the service's fake: the tests check what it was asked to say, in which voice, and when it was stopped. No pixels change but the popup's (#407), and the a11y goldens stay. Every PR reports the `app` binary's time with its `deps` counts, and the Release sizes.

---

## Cut list (not part of parity)

Consolidated from the map's Out of scope section and this ticket. Each is a candidate after parity unless marked never.

**Never (outside this product's direction)**
- Google Drive sync (ook-reader ADR-0005, never built).
- App Store, TestFlight and notarized distribution. Builds are for personal use.

**Reading**
- Scroll reading mode. Reading is paginated only.
- Page-curl or skeuomorphic turn effects.
- Typing a page number to go to (slice 14 goes by the scrubber).
- Saved page counts: a book is counted again each time it opens (slice 14, the user's answer 4 on #359).
- Other ways to show the scrubber: a chrome button, a hover reveal, auto-hide (it shows only from the folio, #359).
- Chapter ticks on the scrubber's track, page thumbnails while scrubbing, and a percent or time-left readout.
- Folio wording by ToC entry instead of content document ("9 of 12 in chapter" counts the file's pages).
- Book-wide progress in the library (#318).
- VoiceOver reading the ToC's page numbers, an estimate in the ToC before the count lands, the current ToC entry by page rather than by content document, and page ranges or chapter lengths in the ToC (slice 15, #374).
- Reading aloud beyond slice 16's Speak (#385): highlighting each word as it's read; reading on past the selection (the page, the chapter, across turns); pause and resume, a slower replay, the popup before a Speak, or a key to speak or stop; voice, rate and pitch settings, and honouring iOS's Spoken Content settings; reading in the background or on the lock screen, with Now Playing controls; detecting a passage's language from its text.
- Real table layout, floats, drop caps (`::first-letter`), `::before`/`::after` content, vertical writing modes, and ruby annotations. Tables linearize, floats become blocks, and ruby shows only its base text.
- Footnote popovers, and back navigation after a link jump or a scrubber jump. Full-screen or zoomable images.
- An auto theme that follows the system's light or dark mode.
- New reading settings: paragraph spacing, justification and hyphenation toggles, per-book settings.
- Search, bookmarks, a spine navigation UI, and hiding the macOS title bar (none of them existed in ook-reader).

**AI**
- Saved chats, chat history, highlights and annotations, chats tied to anchors.
- Copy, retry and regenerate on replies. A prompt-template list or picker.
- A custom OpenAI-compatible endpoint (a base URL and a free-form model id, for OpenRouter or a local server) and fetching a provider's model list. ook-reader's OpenCode Zen provider tried this and was removed (#244, decision 1).
- A non-modal chat panel on the Mac, to keep selecting and asking while a chat is open (#264, decision 3).
- Syntax-coloured code in replies (`rune-kit`'s `syntax` lexers; #264, decision 5).
- Speaking chat replies aloud (slice 16, #385).

**Data**
- The one-time import of ook-reader's data (books, positions, reading settings, chat model, prompt templates and API keys; [#11](https://github.com/dimaportenko/ook/issues/11), with #13's anchor conversion). Taken out of slice 12 because the user doesn't need it for now. Its design, and three findings any future spec must settle, are in #300's "Deferred: the import":
  - agent and walk runs on a fresh `--data-dir` would import real data;
  - #11's file order loses books on a kill;
  - keys land in the real keychain from any run.

**Platforms and accessibility**
- Linux and Android apps. The platform-free crates are tested on Linux in CI; that's all.
- Dynamic Type in the chrome, iPad multi-window, Mac Catalyst.
- Tab-focusing links and keyboard-only link following (Tab to a link, Return). VoiceOver follows links (slice 9); links stay out of the Tab order so Space stays a turn key and no caret blinks (#84).
- Continuous VoiceOver "read all" across page turns (needs a Rune iOS-bridge change or a host wrapper, plus a macOS sentinel).
- Our own iOS selection handles and ook-reader's Copy · Ask AI callout (replaced by Rune's handles and edit menu).
- A thermal 60 Hz cap, an 80 Hz ProMotion floor, and host signposts (dropped by #24).

**Testing**
- XCTest or XCUITest for the Swift host, pixel goldens of the UI chrome, timing or battery gates in CI, live-API tests in CI, and UI test runs on Linux or Android.
