# PROTOTYPE: Rune book-view spike (throwaway)

Answers [Spike a paginated, selectable chapter in Rune](https://github.com/dimaportenko/ook/issues/7),
judged against [Define the fit criteria Rune must pass](https://github.com/dimaportenko/ook/issues/6).
This branch is never merged. Rune is pinned to `dev` at `e9233e3881e2`, and the toolchain to 1.99.1 (Rune's).

## What it is

Chapter II of *The Adventures of Sherlock Holmes* ("The Red-Headed League", 48.8k chars) shown as
paginated pages, with page turns and text selection, on macOS and in the iOS simulator.

- `ook-layout-spike/`: **Rune-free**, standing in for `ook-layout`. It parses the XHTML into blocks
  (headings, paragraphs, italic and bold spans) with roxmltree. It lays each block out with
  parley 0.12, using our own book face (Source Serif 4), justified text and first-line indents. It
  splits the lines into pages. For each page it emits owned glyph runs, the page text and one
  `[x, y, w, h]` box per char, plus a map from page text back to (block, offset).
- `book-view/`: the Rune app. Each page has two layers:
  - a `rune::Pixels` image of glyphs **our code rasterized** with swash on a background thread;
  - a glyph-less `rune::positioned_text` layer for selection, copy and hit-testing.

  Rune never shapes or lays out the book text. Pages slide on an `offset` spring. You turn them
  with the arrow keys, Space, or a tap or click in a side margin.
- `book-ios/` + `ios/`: a C ABI over `rune::embed::LayerHost`, and our own Swift host built with
  `swiftc` (no Xcode project). The `CADisplayLink` runs only while Rune reports `animating`, and
  restarts on touches, Rune wakes and `wake_after` timers. A tap is sent as a touch. A long press
  followed by a drag is sent as pointer events, so it selects.

## Run

```sh
cargo run --release -p book-view                 # macOS window
OOK_LOG=1 cargo run --release -p book-view       # turn pages yourself, Cmd+Q prints frame stats
OOK_AUTOTURN=12 cargo run --release -p book-view # 12 scripted turns, frame stats, exits
cargo test --release -p ook-layout-spike -p book-view -- --nocapture --test-threads=1
ios/build.sh [-autotest]                          # build, install and launch on the booted simulator
```

## Results (2026-11-29, M-series MacBook Pro 120 Hz XDR, iOS 27 simulator on iPhone 17)

| Must-have | Result | Evidence |
|---|---|---|
| 1. Rune draws text our code laid out; selection and hit-testing work over it | **Pass** | Raster plus `positioned_text`, which is Rune's documented PDF-page pattern. No fork, no hidden API. On iOS the selection highlight sits exactly on our glyphs at 3x (`assets/screenshot-ios-selection.png`). |
| 2. iOS simulator through our Swift host: renders, turns, selects | **Pass, with workarounds in our code** | Autotest: 3 turns, then a drag selection across three paragraphs. Touch selection needs our own host logic: Rune's touch model treats a drag as a pan and a long press as a secondary click, and native handles exist only on Android. The iOS 27 SDK requires the UIScene lifecycle. |
| 3. No frames on a still page | **Pass** | macOS: **0** frames drawn from 0.9 s to 1.5 s after each of 12 turns. Headless: `animating == false` for 120 frames after a turn settles. iOS: **0** display-link ticks in 3 s; the link paused itself. |
| 4. Selection within a page across paragraphs, string readable | **Pass** | A headless test drags across 4 paragraphs. Our read-back equals the source text byte for byte, with anchor (block 1, byte 255). With `uncopied` on soft-wrap newlines, Rune's own Cmd+C string matches too. |
| 5a. Lay out and paginate one story in under 200 ms (release) | **Pass** | 25 to 70 ms on macOS (37 pages at 600×860) and 41 ms in the simulator (48 pages at 402×874). |
| 5b. Page turns drop no frames at 120 Hz | **Not met as measured; same as Rune's own baseline** | Scripted turns: present interval p50 8.33 ms, p95 16.67 ms, **~10% of intervals over 1.5 refresh periods**. Rune's own `pacing` example on the same Mac: **6.5%** (15 of 230). Raster uploads are not the cause: pre-rastering every page gives the same rate. Runtime CPU is 0.39 ms per frame headless and 0.6 ms mean in the simulator. To confirm with real input, run `OOK_LOG=1` and turn pages by hand. |

Other findings:

- **Rasters.** 7 to 33 ms per page at 2x on macOS and 11 to 14 ms at 3x in the simulator, done on a
  worker thread. A page image is 8 to 12 MB. The view keeps 5 pages mounted (current ±2).
- **Spring tail.** With `Spring::new(0.32, 0)` the page reaches its final pixel at 483 ms, but
  `animating` stays true until 783 ms. A stiffer spring or snap threshold would let the display link stop sooner.
- **Commits with no input animate only on request.** Rune lands at once any commit that no input
  caused (`poll`, a timer) unless the handler calls `tx.animated()`. Turns driven by TTS or other
  automation need this.
- **Startup.** The font database takes 35 to 455 ms because it enumerates system fonts; a
  bundled-only database would cut that. iOS `LayerHost` creation takes about 2.5 s in the
  simulator (GPU init and WGSL compile on the default wgpu backend). Rune's opt-in native Metal
  backend (`prewarm_gpu_on(GpuBackend::Metal)`) is the thing to try.
- **Typography gaps** (not Rune's: we own layout now). There is no hyphenation, so justified lines
  get rivers. Widows and orphans are not handled. The drop cap is ignored.

Assets: Source Serif 4 (SIL OFL 1.1, `assets/fonts/LICENSE-SourceSerif4.md`); chapter text from
Project Gutenberg (public domain).
