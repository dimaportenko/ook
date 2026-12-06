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
| Frames over 10 s at rest, chrome shown by the centre tap just before | **20 / 20 / 20** @ `08c9514`, one every 0.5 s: a blinking caret, see below. **0 / 0 / 0** @ `c664db3` after #85 (#84), on text and in the margin: see [the re-measure](#re-measure-after-85-87-and-81) | 0 | Animation Hitches |
| Frames over 10 s at rest, ToC open | 0 / 0 / 0 | 0 | Animation Hitches |
| Display-link ticks at rest | 0 main-thread wakeups with the chrome hidden, with the chrome shown and with the ToC open. 896 run-loop passes in 10 s, and 502 in 5.5 s, while the caret blinks. | 0 | Animation Hitches |
| Frames stop after a turn across a chapter boundary | 46 / 59 / 59 ms after the tap's release (128 / 143 / 143 ms after touch-down), 3–4 frames | ≤ ~800 ms | Animation Hitches |
| Frames stop after a ToC jump | 165 / 173 / 165 ms after the tap's release (246 / 255 / 250 ms after touch-down), 10 frames | ≤ ~800 ms | Animation Hitches |
| ToC button press feedback | Frames for 503 / 500 / 500 ms from touch-down, or 416 ms after the release in each run, 55–57 frames at 120 Hz. They stop when it ends. | ~0.35 s | Animation Hitches |
| Power Profiler, 60 s at rest | The slice 2 traces (same build, spine 3, chrome hidden): 0.0 and 3.0 ms of CPU, CPU and GPU impact 0.0 | ~0 | Power Profiler |
| Background for 10 s after a ToC jump, then foreground | No GPU work while away (three runs). The same page comes back: screenshots before and after are identical below the status bar. | none; same page | Animation Hitches; `devicectl` screenshots |

**A caret blinks after a centre tap.** The centre tap that shows the chrome also focuses the page (`page-0`), and on the device Rune blinks a caret there at its default 500 ms on and 500 ms off. So the app draws two frames a second for as long as the page holds focus. That was 12.6 s in each run, until the ToC opened. The probe tapped the page's top margin, so the caret sat on the "II." heading under the bar, and only a 2 px stub of it shows below the bar (two screenshots 0.25 s apart differ only there). Two things stop it: a turn, which unmounts the focused text, and opening the ToC, which moves focus to the list. **Fixed by #85 (#84):** a press no longer focuses the page, so no caret shows. The re-measure below found 0 frames at rest after a centre tap.

A throwaway headless test (not committed) shows that a centre touch tap focuses `page-0` whether it lands on text or in the margin, so a real finger probably does the same. That isn't confirmed with a finger.

**Synthetic taps aren't a finger.** They skip UIKit's hit-testing and gesture handling, and one held 80 ms isn't a real press.

- A synthetic centre tap on text also left a text selection, which a real tap doesn't (per the user's walk). So the probe's centre taps land in the top margin at (195, 70) pt, and its edge taps in the side margins.
- The ToC button's feedback is timed from a synthetic press held 80 ms.

**Not measured:**

- A rotation and #76's blank page (no way to rotate the phone). The user's walk covered it: no blank page.
- Finger scrolling of the ToC.
- Absolute power. The phone was charging, so Power Profiler gives only impact scores.

### Re-measure after #85, #87 and #81

Measured by an agent on 2026-12-06 for [#67](https://github.com/dimaportenko/ook/issues/67), after #85 (#84: a press never focuses the page), #87 (#86: only the page on screen is focusable) and #81 (#78: macOS only, a no-op on iOS).

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), on USB power
- **Build:** release, `main` @ `c664db3`, Xcode 27.2, installed with `xcrun devicectl`
- **Rune pin:** `2e4cf2cc26541ddd9a0d7895a20beae3adc338db`

**Method.** The same as slice 2 and the run above: Animation Hitches plus Points of Interest, the same temporary probe (`OOK_SPINE=3`, synthetic `UITouch` taps into RuneView held 80 ms), and the same frame definition. Two changes:

- **Strict timers.** Each tap fires from a `.strict` dispatch timer with no leeway. The first attempt used `asyncAfter`, whose leeway made two taps 2 s apart fire together, which made a drag selection. That run is discarded.
- **Tap times.** In these 2-minute traces only the last ~45 s of the probe's signposts survive. The strict timers fire on schedule: the surviving signposts are within 0.5 ms of it. So the earlier taps' times come from the schedule, anchored on the surviving signposts.

One trace per run, three runs. Each rest window starts 1 s after the tap's release (1.5 s for the long press) and lasts 10 s. The probe tapped in this order:

1. A centre tap on text at (195, 422) pt, which shows the chrome. Then another, which hides it.
2. A centre tap in the top margin at (195, 70) pt, which shows the chrome. Then a centre tap that hides it.
3. ← at (20, 422) pt, from the chapter's first page to the last page of spine 2. Then → back.
4. A centre tap that shows the chrome, then the ToC button.
5. A press on the scrim at (12, 400) pt, which closes the ToC.
6. The ToC button, then "VII." in the list, which jumps to spine 8.
7. A long press on text, held 900 ms.

| Measurement | Value | Budget | Tool |
|---|---|---|---|
| Frames over 10 s at rest, chrome hidden | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest after a centre tap on text (chrome shown) | 0 / 0 / 0 (was 20 / 20 / 20) | 0 | Animation Hitches |
| Frames over 10 s at rest after a centre tap in the margin (chrome shown) | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest after an edge tap (a turn across a chapter boundary) | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest, ToC open | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest, ToC opened then closed (chrome shown) | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames over 10 s at rest after a ToC jump | 0 / 0 / 0 | 0 | Animation Hitches |
| Frames at rest after a long press on text, once the edit menu is up | 0 / 0 / 0 from 1.5 s after the release to the end of the trace, about 19 s later. Ook's last frame came 6 / 15 / 7 ms after the release, 3 frames for the press. | 0 | Animation Hitches |
| Display-link ticks at rest | 0 run-loop passes and 0 context switches on Ook's main thread in every window above, in each run. The one exception is the long-press window: 12 run-loop passes in a 10–20 ms burst when `devicectl` took the screenshot, with no frames. | 0 | Animation Hitches |
| Frames stop after a centre tap | 16 / 25 / 27 ms after the tap's release (96 / 105 / 107 ms after touch-down), 2 frames | ≤ ~800 ms | Animation Hitches |
| Frames stop after a turn across a chapter boundary | ←: 59 / 55 / 52 ms after the tap's release (139 / 135 / 132 ms after touch-down). →: 67 / 71 / 68 ms after the release. 4 frames each. | ≤ ~800 ms | Animation Hitches |
| Frames stop after a ToC jump | 232 / 166 / 163 ms after the tap's release (313 / 247 / 244 ms after touch-down), 6 / 10 / 10 frames | ≤ ~800 ms | Animation Hitches |
| ToC button press feedback | Frames end 410 / 408 / 408 ms after the release (490 / 495 / 492 ms after touch-down), 56 / 55 / 55 frames. The second press, in the same runs: 416 / 416 / 416 ms, 56 / 58 / 60 frames. | ~0.35 s | Animation Hitches |

**Long press.** The long press selects the word under it, with native handles and an edit menu (Copy, Select All), and no caret shows. In run 1, the release fired 671 ms late (1571 ms after touch-down rather than 900 ms), so the main thread was busy for about that long during the press. Runs 2 and 3 released on time. The trace doesn't show why.

**Accessibility tree.** VoiceOver stays off: this run doesn't change device settings. Instead, a separate untraced run of the probe build read RuneView's `accessibilityElements`, the flat list VoiceOver reads, at five points:

1. On the first page of spine 3: its 9 text blocks (`text-0-0` to `text-0-8`), nothing else.
2. After a turn: page 2's 5 blocks (`text-1-*`).
3. After the turn across the chapter boundary: spine 2's last page's 1 block (`text-39-0`).
4. With the chrome shown: that block, plus Close book, the chapter label, and Table of contents ("collapsed").
5. With the ToC open: the same, with the ToC button "expanded", plus the 16 ToC entries in the list's view. "XII.", scrolled out of view at the bottom, isn't listed.

No mounted neighbour page shows in the list. Every element's frame lies inside the 390 × 844 pt view, below the 47 pt safe-area top. The page element itself (`role("document")`, "Page N of M") isn't in the list, only its text blocks. Rune flattens the tree. Not checked: VoiceOver focus moving with a turn, and Tab focus. Both need VoiceOver or a keyboard on the device. #87's headless tests cover focus following a turn.

**Not measured:** a real finger. Synthetic taps skip UIKit's hit-testing and gesture handling, as before. This time a synthetic centre tap on text left no selection.


## Rune bump to `abfa9db` (#114)

Measured by an agent on 2026-12-06 for [#114](https://github.com/dimaportenko/ook/issues/114), after the bump removed the host workarounds for rune#3889 (the display-link swizzle) and rune#3890 (the host setting `contentScaleFactor`).

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), on USB power and charging
- **Build:** release, branch `rune-dev-bump` @ `c800ea8` plus the temporary probe, Xcode 27.2, installed with `xcrun devicectl`
- **Rune pin:** `abfa9dbb48d3654453f2eef44dc3a12bb22eae55`

**Method.** The same as slice 3's re-measure: Animation Hitches plus Points of Interest, `OOK_SPINE=3`, synthetic `UITouch` taps held 80 ms from `.strict` timers, the same frame definition. Each trace is 50 s, so every signpost survives. Each rest window starts 1 s after the tap's release and lasts 10 s, or runs to the next tap or the trace's end. The probe also printed the scale `on_layout` gets. The taps, in seconds after the view loads:

1. 6 s: a centre tap in the top margin at (195, 70) pt, which shows the chrome.
2. 18 s: the same tap again, which hides it.
3. 30 s: → at (375, 422) pt, a turn inside spine 3.
4. 42 s: a centre tap, which shows the chrome. 44 s: the ToC button at (369, 69) pt.

| Measurement | Value | Before (slice 2 or 3, pin `2e4cf2c` with the workarounds) | Budget |
|---|---|---|---|
| Scale `on_layout` reports | 3 (viewport 390 × 763 pt), with no host code setting the scale | 3, with the host setting `contentScaleFactor` | 3 |
| Frames over 10 s at rest after a centre tap (chrome shown) | 0 / 0 / 0 | 0 / 0 / 0 | 0 |
| Frames over 10 s at rest after a centre tap (chrome hidden) | 0 / 0 / 0 | 0 / 0 / 0 | 0 |
| Frames over 10 s at rest after a turn | 0 / 0 / 0 | 0 / 0 / 0 | 0 |
| Frames at rest with the ToC open | 0 / 0 / 0 over the ~3.4 s to the trace's end | 0 / 0 / 0 over 10 s | 0 |
| Main-thread run-loop passes in each rest window above | 0 in every window, in each run | 0 | 0 |
| Frames stop after a centre tap | 18 / 10 / 11 ms after the release (99 / 92 / 93 ms after touch-down), 2 frames | 16 / 25 / 27 ms, 2 frames | ≤ ~800 ms |
| Frames stop after a turn | 54 / 47 / 46 ms after the release (134 / 127 / 127 ms after touch-down), 3 frames | 50 / 47 / 43 ms, 3 frames | ≤ ~800 ms |
| ToC button press feedback | Frames end 416 / 417 / 416 ms after the release (502 / 504 / 504 ms after touch-down), 55 / 57 / 56 frames, a median of 8.3 ms apart | 410 / 408 / 408 ms, 56 / 55 / 55 frames | ~0.35 s |

The frames 8.3 ms apart come from the native 120 Hz `CADisplayLink`: Rune's fallback pacer runs at 60 Hz (16.7 ms). Rune's `Pacer` state wasn't read directly.

**Not measured:** launch and power (nothing in the bump targets them), and a real finger.
