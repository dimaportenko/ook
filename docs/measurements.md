# Measurements

Each slice's device and timing numbers go here ([Slices to parity](slices-to-parity.md), "Done means"). Each slice gets its own section, and later slices add theirs at the end. Every section records the machine or device, the build (commit, and release or debug), the Rune pin, and the numbers with their units and budgets. Later slices compare against these numbers, so copy them exactly as measured and don't round them.

## Slice 1. Walking skeleton: one chapter on macOS

Source: the automated sign-off comment on [#32](https://github.com/dimaportenko/ook/issues/32).

- **Machine:** Apple M1 Pro
- **Build:** release, `main` @ `2454522`
- **Rune pin:** `2e4cf2cc26541ddd9a0d7895a20beae3adc338db`

### `just perf`

Chapter: The Red-Headed League (`fixtures/red-headed-league.xhtml`), 23 pages.

| Measurement | Value | Budget |
|---|---|---|
| Font setup | 0.46 ms | — |
| Layout, first run | 18.4 ms | 200 ms |
| Layout, next runs | 18.0 / 17.7 / 16.3 / 15.3 ms | 200 ms |
| Raster per page @2x | 6.0–11.3 ms, about 9.8 ms median over 23 pages | — |

Raster per page @2x, all 23 pages, in ms:

```text
9.6 10.5 10.0 9.9 9.4 10.8 11.3 9.0 10.3 9.4 9.9 8.7 10.1 9.4 9.3 10.5 10.1 9.8 9.7 9.7 10.2 9.9 6.0
```

### `just corpus`

```text
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 54.9 s on 10 threads: 0 failures
```

Result: no panics, 0 failures. The run took 1:02 wall time, with the corpus already cached.

### Frames at rest

These counts come from **Rune's frame stats, not Instruments**.

| Measurement | Value | Budget |
|---|---|---|
| At-rest frames, page 1 of The Red-Headed League (`--snap … --settle … --spine 3`) | 0 | 0 |
| Animating frames, same run | 0 (cpu p50 0.000 ms, p95 0.000 ms) | — |
| At-rest frames, default chapter (no `--spine`) | 0 | 0 |

Rune's line for the `--spine 3` run:

```text
rune: animating frames 0 (cpu p50 0.000 p95 0.000 ms), at-rest frames 0 (the window draws none; …), layout nodes 53, glyphs 5
```

## Slice 2. The skeleton on iPhone

Measured by an agent on 2026-12-06 for [#46](https://github.com/dimaportenko/ook/issues/46). The user's own walk on the iPhone passed with nothing failing but took no measurements. The budgets and their fallbacks come from [#40](https://github.com/dimaportenko/ook/issues/40), [#20](https://github.com/dimaportenko/ook/issues/20) and [#24](https://github.com/dimaportenko/ook/issues/24).

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), ProMotion: yes (frames present 8.3 ms apart while animating). On USB power and charging, brightness 56 %.
- **Build:** release, `main` @ `08c9514`, Xcode 27.2, installed with `xcrun devicectl`
- **Rune pin:** `2e4cf2cc26541ddd9a0d7895a20beae3adc338db`

**Method.** `xcrun xctrace record` on the device with the App Launch, Animation Hitches (plus Points of Interest) and Power Profiler templates. The numbers come from `xctrace export`. The launch traces ran a clean build. The others ran a build with temporary, uncommitted probe code that does nothing unless its environment variables are set:

- `OOK_SPINE=n` opens the book at spine n.
- `OOK_PROBE` fires synthetic one-finger taps at set times after the view appears. Each tap goes straight into RuneView's `touchesBegan`/`touchesEnded` as a `UITouch` subclass that reports the point, phase and timestamp, the only things Rune reads. It is held 80 ms and marked with a Points of Interest signpost.

A **frame** is one of Ook's own Metal command buffers that presents (`metal-command-buffer-frame-assignment`, filtered to Ook's pid). The display server's frames are counted apart, because other processes cause them. A **display-link tick** shows up as a wakeup of Ook's main thread (a context switch or a run-loop pass). Each measurement has three runs unless noted.

| Measurement | Value | Budget | Tool |
|---|---|---|---|
| Cold launch to first frame, no prewarm | 211.1 / 228.6 / 98.3 ms, from process start to the end of UIKit's "Initial Frame Rendering". Ook's last launch frame, after which the page stays drawn, came 191 ms after process start on the clean build, and 235–319 ms over six launches of the probe build. | < 1 s (otherwise file a Rune issue for a `RuneView` prewarm) | App Launch; Animation Hitches |
| Frames over 10 s at rest | 0 / 0 / 0 (spine 3, first page) | 0 | Animation Hitches |
| Display-link ticks over 10 s at rest | 0: no context switches and no run-loop passes on Ook's main thread (one run) | 0 | Animation Hitches |
| CPU at rest | 0.0 ms and 3.0 ms of Ook CPU over 60 s (0 % and 0.005 % of one core), CPU impact 0.0 (two runs) | ~0% | Power Profiler |
| Time for frames to stop after a tap turn | 50 / 47 / 43 ms after the tap's release (133 / 130 / 127 ms after touch-down), 3 frames each, for forward turns inside spine 3 (three turns in one trace) | ≤ ~800 ms | Animation Hitches |
| Power Profiler figure, 60 s of reading with a tap turn every 10 s | Ook's CPU 459 ms over 60 s (0.77 % of one core). Mean impact per second: CPU 0.01, GPU 0.025, display 3.0, networking 0.0. At rest (two runs): CPU 0.0, GPU 0.0, display 3.2 / 3.0, networking 0.0. The system's drain reads 0.0 %/hr because the phone was charging. | baseline, no budget | Power Profiler |
| Rune chrome font setup on the launch path | 1 / 2 / 0 main-thread samples at 5 ms (`rune_text::system::fonts::new_local`, `fontique` scans), so about 5 / 10 / under 5 ms | ≤ ~150 ms (otherwise a follow-up for `set_system_fonts(false)` plus a bundled fallback face) | App Launch (Time Profiler) |
| GPU work in the background | None: 0 Ook command buffers over about 10.4 s in the background. One frame as the app comes back, about 0.4 s before "Foreground - Active", then none. | none | Animation Hitches |

- **Launch:** run 1 was the first launch after install. Runs 2 and 3 followed seconds later with warm file caches, and the phone wasn't rebooted between runs.
- **Turns every 10 s:** the dispatch timers fired at 10.5, 21.0, 31.5, 40.5, 52.5 and 60.1 s, not exactly every 10 s.
- **Background:** Calculator was launched with `devicectl` (an app switch, not a home swipe), and then Ook was launched again with `devicectl`. Ook kept the same pid, so it resumed rather than relaunched.

**Simulator watchdog:** not measured. This run covered the device only. The device's at-rest count is 0 regardless, so simulator frame counts are never used for the at-rest check.

## Slice 3. The whole book: page strip, ToC, chrome

The device numbers were measured by an agent on 2026-12-06 for [#67](https://github.com/dimaportenko/ook/issues/67). The user's walk on macOS and the iPhone passed with nothing failing, and showed no blank page after a resize or rotation ([#76](https://github.com/dimaportenko/ook/issues/76)). The budgets come from [#58](https://github.com/dimaportenko/ook/issues/58) and the walk.

### macOS

Source: the automated part of the walk on [#67](https://github.com/dimaportenko/ook/issues/67#issuecomment-7453861778).

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** release (`just perf`, `just corpus`), debug (`--snap`), `main` @ `6624558`
- **Rune pin:** `2e4cf2cc26541ddd9a0d7895a20beae3adc338db`

`just perf`, The Red-Headed League, 23 pages:

| Measurement | Value | Budget |
|---|---|---|
| Font setup | 734.125 µs | — |
| Layout, first run | 21.916 ms | 200 ms |
| Layout, next runs | 15.576291 / 15.299667 / 15.123625 / 15.171625 ms | 200 ms |
| Raster per page @2x | 6.1–10.7 ms, 10.1 ms median over 23 pages | — |

```text
10.0 10.4 10.4 10.1 9.4 10.1 10.5 8.7 10.7 9.1 9.5 8.6 10.2 9.4 9.5 10.6 10.4 10.3 9.9 10.0 10.2 10.2 6.1
```

`just corpus`: 0 failures, no panics, 1:02 wall time.

```text
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 54.1 s on 10 threads: 0 failures
```

Frames at rest (Rune's frame stats, `--snap … --scene X --settle fixtures/pg1661.epub`, debug): `at-rest frames 0` for the book, book-chrome and book-toc scenes.

### iPhone

The device, build, Rune pin and method are the same as in slice 2 above. The probe opened the book at spine 3 (II. The Red-Headed League) and tapped in this order:

1. ← at 14 s, from the chapter's first page to the last page of spine 2.
2. A centre tap at 17 s, which shows the chrome.
3. The ToC button at 30 s.
4. "VII." in the list at 43 s, which jumps to spine 8.

| Measurement | Value | Budget | Tool |
|---|---|---|---|
| Frames over 10 s at rest, chrome hidden | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest, chrome shown | 0 / 0 / 0 (chrome shown, then an edge turn; see the caret below) | 0 | Animation Hitches |
| Frames over 10 s at rest, chrome shown by the centre tap just before | **20 / 20 / 20**, one every 0.5 s: a blinking caret, see below. Fixed by #85 (#84); device re-measure pending | 0 | Animation Hitches |
| Frames over 10 s at rest, ToC open | 0 / 0 / 0 | 0 | Animation Hitches |
| Display-link ticks at rest | 0 main-thread wakeups with the chrome hidden, with the chrome shown and with the ToC open. 896 run-loop passes in 10 s, and 502 in 5.5 s, while the caret blinks. | 0 | Animation Hitches |
| Frames stop after a turn across a chapter boundary | 46 / 59 / 59 ms after the tap's release (128 / 143 / 143 ms after touch-down), 3–4 frames | ≤ ~800 ms | Animation Hitches |
| Frames stop after a ToC jump | 165 / 173 / 165 ms after the tap's release (246 / 255 / 250 ms after touch-down), 10 frames | ≤ ~800 ms | Animation Hitches |
| ToC button press feedback | Frames for 503 / 500 / 500 ms from touch-down, or 416 ms after the release in each run, 55–57 frames at 120 Hz. They stop when it ends. | ~0.35 s | Animation Hitches |
| Power Profiler, 60 s at rest | The slice 2 traces (same build, spine 3, chrome hidden): 0.0 and 3.0 ms of CPU, CPU and GPU impact 0.0 | ~0 | Power Profiler |
| Background for 10 s after a ToC jump, then foreground | No GPU work while away (three runs). The same page comes back: screenshots before and after are identical below the status bar. | none; same page | Animation Hitches; `devicectl` screenshots |

**A caret blinks after a centre tap.** The centre tap that shows the chrome also focuses the page (`page-0`), and on the device Rune blinks a caret there at its default 500 ms on and 500 ms off. So the app draws two frames a second for as long as the page holds focus. That was 12.6 s in each run, until the ToC opened. The probe tapped the page's top margin, so the caret sat on the "II." heading under the bar, and only a 2 px stub of it shows below the bar (two screenshots 0.25 s apart differ only there). Two things stop it: a turn, which unmounts the focused text, and opening the ToC, which moves focus to the list. **Fixed by #85 (#84):** a press no longer focuses the page, so no caret shows; the device re-measure of this row is pending.

A throwaway headless test (not committed) shows that a centre touch tap focuses `page-0` whether it lands on text or in the margin, so a real finger probably does the same. That isn't confirmed with a finger.

**Synthetic taps aren't a finger.** They skip UIKit's hit-testing and gesture handling, and one held 80 ms isn't a real press.

- A synthetic centre tap on text also left a text selection, which a real tap doesn't (per the user's walk). So the probe's centre taps land in the top margin at (195, 70) pt, and its edge taps in the side margins.
- The ToC button's feedback is timed from a synthetic press held 80 ms.

**Not measured:**

- A rotation and #76's blank page (no way to rotate the phone). The user's walk covered it: no blank page.
- Finger scrolling of the ToC.
- Absolute power. The phone was charging, so Power Profiler gives only impact scores.
