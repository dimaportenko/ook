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

## Slice 4. Library and reading position

Measured by an agent on 2026-12-08 for [#111](https://github.com/dimaportenko/ook/issues/111). The budgets come from #111 and [#102](https://github.com/dimaportenko/ook/issues/102). All of it predates the user's walk (#112).

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB power and charging (Power Profiler's charging lane covers the whole trace)
- **Builds:** both release, Xcode 27.2 (27B52), installed with `xcrun devicectl`, each a dev build (`OOK_DEV_BUILD=1`, reading `com.dimaportenko.ook.dev/`) with the tap probe (`OOK_PROBE` compilation condition) and the Rust probe (`docs/agents/probe-rust.patch`, applied for the runs and not committed):
  - **A:** `main` @ `e486461` (before #128). Used for every row unless marked **B**.
  - **B:** `main` @ `0473f66` (#128) plus this PR's tap probe and `synchronous = NORMAL` (`607a993`). Used for launch, power, and the save cost after the change.
- **Rune pin:** `abfa9dbb48d3654453f2eef44dc3a12bb22eae55`

**Method.** The same as slice 3's re-measure: Animation Hitches plus Points of Interest, App Launch and Power Profiler through `xcrun xctrace record --launch`, read back with `xctrace export`, and the same frame definition. A **frame** is one of Ook's Metal command buffers that presents (`metal-command-buffer-frame-assignment`, Ook's pid). The launch frame is the exception: Rune presents it with the layer's transaction, so its buffer reads `has-present 0` (`measuring-on-device.md`, Traps). A **display-link tick** is a run-loop pass on Ook's main thread (`runloop-events`). Three runs per row unless noted. What changed:

- **Taps** come from the committed tap probe (`apps/ios/Ook/TapProbe.swift`, `measuring-on-device.md` step 2), not #83's throwaway one. It does the same thing: `.strict` timers, synthetic `UITouch`es into RuneView held 80 ms, a signpost per step. New steps: a drag (a move every 8 ms), a memory warning (`UIApplication.didReceiveMemoryWarningNotification`), and a footprint reading (`phys_footprint`).
- **Libraries** are seeded on the Mac with the `ook-core` import example and copied to `com.dimaportenko.ook.dev/probe/<name>`. The Rust probe opens the one `OOK_PROBE_DIR` names. The exact selection is in `measuring-on-device.md`, step 2. Of the corpus listed in order without pg-1661 and the idpf books, `n20` holds the first 18 plus the coverless `idpf-hefty-water` and pg1661, imported last so that it's first. `n45` holds the first 40, the first 4 again under other names, and pg1661. The batch is entries 31–40 (`pgimg-1342` … `se-mary-shelley-frankenstein`, 30 MB; `pgimg-1342` is 23.7 MB). `n1` holds pg1661 only. `b1`–`b4` start empty. No book that #125 affects was opened.
- **Timings** come from the Rust probe's `eprintln!`s, read with `devicectl … --console` (an `xctrace` trace doesn't keep the app's stderr). It times `Library::save_position` around the call, each cover decode on the worker, each staged import, and when art lands. Times are counted from the view's creation (`ook_ios_new_view`).
- **Seeded import:** with `OOK_PROBE_IMPORT` set, a tap on Add imports the 10 EPUBs in `probe/batch-src` (30 MB, one of them 23.7 MB) through the same `picked` path the Files picker answers. The picker itself isn't on screen.
- **Rest windows** last 10 s. Each starts at least 1 s after the last frame of the tap before it, and no probe step falls inside one.

The traces, in ms from the view's load:

- **A** (`n20`, three traces of 58 s; the first was 52 s): launch, then Edit at 13000, the first cover's delete badge at 24500, Cancel at 36000, Done at 37000, and at 38000 a drag from (195, 700) to (195, 250) pt over 300 ms, a scroll.
- **B** (`n20`, three traces of 60–62 s): the first cover (Sherlock) at 2000, a centre tap in the top margin at 13500 (the chrome), and Close at 15000. Then Calculator was launched with `devicectl` at about 31–34 s, and Ook about 11 s later. B2 and B3 took a screenshot before and after.
- **C** (`b1`–`b3`, three traces of 45 s): the empty library, then Add at 12500 (the seeded batch).

| Measurement | Value | Budget | Tool |
|---|---|---|---|
| Frames and run-loop passes over 10 s at rest, empty library | frames 0 / 0 / 0, passes 0 / 0 / 0. At launch it draws only the transaction-presented launch frame | 0 / 0 | Animation Hitches (C) |
| … the grid with every cover on screen decoded (`n20`) | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (A) |
| … the grid after a synthetic scroll | 0 / 0 / 0, passes 1 / 0 / 0 (A1's one pass was the probe's own footprint step, taken out of A2 and A3; A1's window ran 9.5 s to the trace's end) | 0 / 0 | Animation Hitches (A) |
| … edit mode | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (A) |
| … the delete dialog open | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (A) |
| … the status line shown after a seeded 10-book batch | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (C) |
| … the library after Close from a book | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (B) |
| … a reopened book on its restored page | 0 / 0 / 0, passes 0 / 0 / 0 | 0 / 0 | Animation Hitches (B) |
| CPU at rest on the library (`n20`, 60 s from 5 s after launch) | 3.0 ms of Ook CPU over 60 s (0.005 % of one core). Mean impact per second: CPU 0.00, GPU 0.00, display 1.97. One run (build **B**): the phone time was spent on the rows above | ~0 % | Power Profiler |
| Cold launch to the library's first frame, 0 books | 129.4 / 104.6 / 106.8 ms, from the first launch period to the end of UIKit's "Initial Frame Rendering". Run 1 was the first launch on a fresh folder, which created the database (build **B**) | < 1 s | App Launch |
| … 20 books | 106.5 / 109.7 / 110.6 ms (build **B**) | < 1 s | App Launch |
| Time to decode and show the covers of a 20-book grid after launch | Ook's last launch frame came 371 / 377 / 386 ms after the view loaded (11 / 11 / 10 frames, A). On the console, the last cover's art landed 398 / 362 / 346 ms after the view was created: 11 decodes, the 6 covers on screen plus the near ones below. With 45 books: 453 / 435 / 441 ms, 12 decodes | record | Animation Hitches; `--console` |
| Cover decode time at 3× (513 × 770 px) on the worker | Launch of `n20`: median 29.8 / 30.1 / 29.5 ms, max 46.5 / 45.0 / 46.5 ms (11 each). Scrolling `n45` end to end and back: median 39.7 / 39.0 / 39.3 ms, max 102.2 / 100.2 / 100.2 ms (97 decodes a run). The Mac's `just perf` is 11.9–12.6 ms for pg1661's cover | record | `--console` |
| Time from a cover tap's release to the restored page drawn (its last frame), which is also when frames stop after the tap opens the book | 177 / 100 / 93 ms, 7 / 8 / 7 frames | record, flag over ~500 ms; frames stop ≤ ~800 ms | Animation Hitches (B) |
| Frames stop after Close | 34 / 27 / 40 ms after the release, 7 / 9 / 11 frames | ≤ ~800 ms | Animation Hitches (B) |
| Frames stop after the other library taps | Edit: 735 / 733 / 737 ms after the release (94 / 91 / 93 frames). Delete badge, which opens the dialog: 710 / 734 / 738 ms (76 / 76 / 78). Cancel: 303 / 301 / 297 ms (40 / 38 / 39). Done: 553 / 551 / 555 ms (75 / 75 / 76). Centre tap in a book: 15 / 9 / 11 ms (2) | ≤ ~800 ms | Animation Hitches (A, B) |
| Frames stop after a synthetic scroll | 3641 / 3707 / 3694 ms after the finger lifts, 445 / 451 / 448 frames: the grid coasts after a 1500 pt/s fling | record | Animation Hitches (A) |
| Import of a seeded 10-book batch | On the worker, 182 ms from Add to the run's end (one run): 123 ms staging the 23.7 MB EPUB, 4–9 ms each for the rest. The 10 covers decoded in 26–42 ms each, the last art 560 ms after Add. Frames during it: 61 / 69 / 60, from the press until 576 / 877 / 557 ms after the release, never more than 42 / 50 / 42 ms apart, so the UI stays live. Then none | record | `--console`; Animation Hitches (C) |
| Background on the library, then foreground | Away for 11.4 / 10.7 / 10.8 s with 0 frames. One frame 19 / 21 / 16 ms after the background period ends, as in slice 2. Same screen: in B2 and B3, the screenshots before and after match below 110 pt to within 3 levels per channel (the art is redrawn) | none; same | Animation Hitches; `devicectl` screenshots |
| Position save on the UI thread (`Library::save_position`, one upsert), `synchronous = FULL` (build **A**, `n1`, 130 edge turns a run, 250 ms apart) | median 1434 / 1694 / 1642 µs, p95 1795 / 1778 / 1788 µs, p99 2515 / 1812 / 1833 µs, max 8734 / 1830 / 2239 µs. Pooled (391 saves): median 1648, p95 1785, p99 1860, max 8734 µs | record; decides `synchronous` | `--console` |
| … `synchronous = NORMAL` (build **B**; `n1` until its last page, then `n20` and `n45`) | 95 / 130 / 130 saves: median 700 / 673 / 669 µs, p95 754 / 738 / 739 µs, p99 766 / 752 / 773 µs, max 807 / 754 / 817 µs. Pooled (355): median 673, p95 745, p99 755, max 817 µs | record | `--console` |
| Memory, 45 books at 3× (`n45`, `phys_footprint`) | 0.5 s after load: 184.0 / 183.9 / 183.8 MB. With the grid filled (3 s): 158.5 / 176.1 / 176.0 MB. Highest while scrolling the grid end to end and back: 193.7 / 183.9 / 183.8 MB. At rest at the bottom: 163.5 / 159.4 / 130.2 MB | record (64 MiB of decoded covers, #126) | tap probe `m@` |
| … after a memory warning on the library | 161.6 / 133.3 / 107.9 MB 2 s later (−1.9 / −26.1 / −22.3 MB) | record | tap probe `w@`, `m@` |
| … after a memory warning while reading | 143.7 / 152.7 / 126.9 MB 2 s later, from 169.7 / 168.5 / 143.0 MB (−26.0 / −15.8 / −16.1 MB). After Close, with the covers decoded again: 171.7 / 183.8 / 154.1 MB | record | tap probe `w@`, `m@` |

**The `synchronous` decision: `NORMAL`, done in this PR.** Under SQLite's default `FULL` the save costs a median of 1.65 ms on the iPhone, against 65–89 µs on the Mac (#123). #111's rule is a p99 over about 2 ms. The pooled p99, 1.86 ms, is just under it, and only one run of three was over (2.5 ms). What tipped it: the max of 8.7 ms, a whole 120 Hz frame, and the spread from run to run. Almost all of the cost is the fsync. With `NORMAL` the median is 0.67 ms, the p99 0.76 ms and the max 0.82 ms. On the Mac (`just perf`, below) the median went from 65–89 µs to 14 µs. In WAL mode `NORMAL` still survives a kill, which is what #102 needs. A power loss can lose the last commits but can't corrupt the database. It applies to the whole library database (imports and deletes too), and `migrations_apply_from_empty` pins it.

**Memory.** The footprint is mostly not the decoded covers. An empty library uses 31 MB. The library with the 10 imported covers uses 152 MB, while those covers' rasters are 16 MB (1.6 MB each). The rest is presumably Rune's textures and drawables. That wasn't broken down: no Allocations or VM Tracker trace. The bound holds: scrolling 45 books end to end and back never went past 194 MB, and a memory warning frees 16–26 MB while reading. No budget was set, so nothing is over one. Tracing it is [#133](https://github.com/dimaportenko/ook/issues/133).

**#125 on the device.** Build **B** opened a user's own EPUB once from the `.dev` library: a book whose first text is at spine 2 and which had never landed. It now has a stored position at spine 2, and a position is written only when the page lands, so it no longer stays white. There's no screenshot: it's the user's book.

**Synthetic taps aren't a finger**, as before. In particular the scroll is a straight 300 ms drag, and Edit's 0.73 s of frames is timed from a press held 80 ms.

**Not measured:**
- Frames while the Files picker is up, and a real import through it: Add needs a finger. The seeded import runs the same `picked` path. The walk judges the picker.
- A finger's scroll on the grid.
- Rotation (see `measuring-on-device.md`, Traps).
- Power Profiler's second and third runs, and an import of a batch from the console in three runs (one each).
- Absolute power: the phone was charging.

The seeded library from #124 stays in `com.dimaportenko.ook.dev/` on the phone (pg1661, plus books of the user's own). The `probe/` libraries were removed, and `main` @ `0473f66` (release) was installed over the probe build.

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** this PR's branch @ `607a993` (`main` @ `0473f66`, the tap probe and `synchronous = NORMAL`): release for `just perf` and `just corpus`, debug for `--snap`
- **Rune pin:** `abfa9dbb48d3654453f2eef44dc3a12bb22eae55`

Frames at rest (Rune's frame stats, `--snap OUT --scene X --settle --data-dir <n20>`, the same 20-book library as the phone's, 900 × 1100 pt at 2×): `at-rest frames 0` for `library`, `library-empty`, `library-edit` and `library-delete`. One run each: the headless clock is virtual, so a run repeats exactly.

A reopened library book: `--snap OUT --script open.json --settle --at 3 --data-dir <n20>`, where `open.json` sends Escape and clicks `cover-20` (Sherlock), after an earlier run had stored its position. Three runs gave `animating frames 0 … at-rest frames 180 (the window draws none; forced …)`: the 180 are the frames the tool forces to play the script's 3 s, and Rune reports that a window would draw none. A real window (`--window-script`, debug) used 0.06 / 0.01 / 0.12 / 0.21 s of CPU over the 10 s after the book opened, at a machine load of 10–30 from other agents' builds. That's not clean enough to count.

`just perf` (the load average was 10–76 from other agents' builds while it compiled):

| Measurement | Value | Slice 3 | Budget |
|---|---|---|---|
| Position save (`save_position_timing`, 500 saves, `NORMAL`) | median 14 µs, p95 15 µs, p99 17 µs, max 23 µs | #123, `FULL`: median 65–89 µs, p99 609 µs–3.46 ms | — |
| pg1661 cover decode at 2× (321 × 482 px) | 10.8 / 9.9 / 9.5 / 9.5 / 9.7 ms | #126: 9.3–11.3 ms | — |
| pg1661 cover decode at 3× (513 × 770 px) | 12.6 / 12.3 / 11.9 / 12.1 / 12.0 ms | #126: 11.7–12.7 ms | — |
| Font setup | 641.542 µs | 734.125 µs | — |
| Layout, first run | 17.051833 ms | 21.916 ms | 200 ms |
| Layout, next runs | 15.738208 / 15.626042 / 15.495667 / 15.435708 ms | 15.576291 / 15.299667 / 15.123625 / 15.171625 ms | 200 ms |
| Raster per page @2x | 5.7–15.4 ms, 9.6 ms median over 23 pages | 6.1–10.7 ms, 10.1 ms median | — |

```text
9.3 10.1 9.6 9.6 8.9 10.3 10.7 8.6 10.0 8.9 15.4 8.2 9.6 8.9 9.0 10.1 9.7 9.4 9.6 9.7 9.8 9.9 5.7
```

The one 15.4 ms page is load noise: slice 3's same page was 9.5 ms.

`just corpus`: 0 failures, no panics.

```text
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 49.4 s on 10 threads: 0 failures
corpus covers: 69 books, 6 without a cover, 126 decodes, 0 errors, 0 panics or oversize, the slowest 57.0 ms, in 2.7 s
```

## Slice 5. Page-turn animation and gestures

Measured by an agent on 2026-12-09 for [#139](https://github.com/dimaportenko/ook/issues/139). The budgets come from #139 and [#135](https://github.com/dimaportenko/ook/issues/135). All of it predates the user's walk (#140).

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB power and charging (Power Profiler's charging lane covers every trace)
- **Build:** release, `main` @ `69d1ee3` (every slice-5 ticket merged: #141, #143, #142, #145), Xcode 27.2 (27B52), installed with `xcrun devicectl`. A dev build (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE` compilation condition), the Rust probe (`docs/agents/probe-rust.patch`) and three throwaway `[PROBE]` lines in `strip.rs` (each slide's start offset, velocity and rest time, and each landing), none of it committed.
- **Rune pin:** `abfa9dbb48d3654453f2eef44dc3a12bb22eae55`. [#146](https://github.com/dimaportenko/ook/issues/146) will replace the rest snap (`rest_at` + `wake_at` + `snap`) with Rune's `rest_within`. The tail row below is the baseline it gets compared against.

**Method.** The same as slice 4: Animation Hitches plus Points of Interest and Power Profiler through `xcrun xctrace record --launch`, read back with `xctrace export`, and the same frame definition. A **frame** is one of Ook's Metal command buffers that presents (`metal-command-buffer-frame-assignment`, Ook's pid). A **display-link tick** is a run-loop pass on Ook's main thread (`runloop-events`). A **hitch** is a row of Animation Hitches' `hitches` table. What changed:

- **Libraries:** each trace opened its own one-book library (`probe/<name>`, pg1661 only) with a stored position at spine 3's start (`:0`), so every run started on the same page, the first of II. The Red-Headed League ("Positions carry over", `measuring-on-device.md`). The probe tapped the cover at 1.5 s to open it.
- **Swipes** are the tap probe's drags: forward `d@…,300,422,80,422,150` (220 pt over 150 ms, a move every 8 ms) and back `d@…,80,422,300,422,150`. The cancelled drag is `d@…,300,422,270,422,600` (30 pt over 600 ms). The strip released the swipes from ±182 pt at 1465–1526 pt/s (console), and the cancelled drag at −53.5 pt/s with no turn. Tap turns are `t@…,375,422`.
- **Times** are from the input's release: a tap's touch-up (80 ms after touch-down) or a drag's last move, which is also its lift (the probe moves every 8 ms, so a 150 ms drag lifts at 144 ms).
- **Rest windows** last 10 s and start 1 s after the release, with no probe step inside one.
- **The tail** isn't read from pixels. Each frame's offset is the slide's spring (`Spring::new(0.3, 0)`, critically damped) evaluated at that frame's timestamp, from the slide's first frame, with the start offset and velocity the console showed (a tap: 390 pt at 0 pt/s; a swipe: ±182.22 pt at ∓1500 pt/s). The last frame is the rest snap. The model's rest time agrees with the frames: the console's `rest_in_ms` was 485.7 ms for a tap turn and 423–424 ms for a swipe, and frames stopped 493–501 ms after a tap's release and 430–441 ms after a swipe's lift: the rest time, counted from the slide's first frame, plus the frame the snap lands on.

The traces, in ms from the view's load:

- **Swipes** (`sw1`–`sw3`, 58 s each): a back swipe at 4000, from spine 3's first page across the chapter boundary to spine 2's last; a rest window; 20 forward swipes every 1500 ms from 16000 (the first crosses back into spine 3); a rest window.
- **Taps** (`tp1`–`tp3`, 60 s each): the cancelled drag at 4000; a rest window; 20 tap turns every 1500 ms from 16000; three quick taps at 47000, 47200 and 47400; a rest window.
- **Power** (`ps1`–`ps3` and `pt1`–`pt3`, 65 s each): a swipe (`ps`) or a tap turn (`pt`) every 10 s from 10000 to 60000, six turns. Slice 2's routine with a swipe in place of the tap. The figures are over the trace's 5–65 s, which holds all six turns and leaves out the launch and the book opening.

| Measurement | Value | Budget | Compare with | Tool |
|---|---|---|---|---|
| Animation Hitches over 21 swipe turns (the boundary back swipe and 20 forward) | 0 / 0 / 0 hitches (`sw1`–`sw3`), so the hitch time ratio is 0 ms/s and there's no longest hitch. Ook's own frames do skip: in each turn one to three gaps of 19–29 ms between presents (one or two missed 120 Hz refreshes), one in the drag's first frames and one about 350 ms after the lift, with the page a few points from rest. Instruments counts none of them as a hitch. | record; flag any hitch | — | Animation Hitches |
| … over 20 tap turns | 0 / 0 / 0 hitches in the turns (`tp1`–`tp3`). `tp2` has one 25 ms hitch at 1.36 s, during launch, before the book opened. Gaps of 23–28 ms, two or three per turn: at touch-down, about 25 ms after the release (the turn's remount) and about 425 ms after it. | record; flag any hitch | — | Animation Hitches |
| Frames stop after a swipe's finger lifts | 432.2–440.7 / 429.8–440.9 / 436.1–439.1 ms after the lift over 21 swipes a run (the boundary back swipe and 20 forward; `sw1`–`sw3`), 63–68 frames from touch-down, about 50 of them after the lift. The slide springs to within half a device pixel of rest 423–424 ms after the lift (console), not the ~300 ms the spec names | ≤ ~800 ms | slice 2: 50 / 47 / 43 ms after a tap turn (a snap) | Animation Hitches |
| Frames stop after a tap turn | 492.7–501.3 / 496.3–498.5 / 493.3–501.3 ms after the release over 20 turns a run (`tp1`–`tp3`), 57–59 frames | ≤ ~800 ms | slice 2: 50 / 47 / 43 ms; #114: 54 / 47 / 46 ms | Animation Hitches |
| Frames stop after a cancelled (slow, short) drag | 353.8 / 349.4 / 352.8 ms after the lift, 110 / 108 / 109 frames from touch-down (`tp1`–`tp3`). No turn: the console shows a release from −21.6 pt at −53.5 pt/s and a landing back on the same page (`c1`), and no position save. **No folio screenshot** (below) | ≤ ~800 ms; no turn | — | Animation Hitches; `--console` |
| Frames stop after three quick tap turns, 200 ms apart | 486.4 / 490.6 / 485.6 ms after the last release, 101 / 101 / 100 frames from the first touch-down (`tp1`–`tp3`). On the console (`c1`) each tap turned (three `slide pages 1`, three saves), each from the clamp at 390 pt, carrying −448 and −568 pt/s into the second and third; one landing 475 ms after the last slide began. **No folio screenshot** | ≤ ~800 ms after the last; folio +3 | — | Animation Hitches; `--console` |
| Frames and run-loop passes over 10 s at rest after a swipe turn | 0 / 0 in each run (`sw1`–`sw3`) | 0 / 0 | slice 2: 0 / 0 | Animation Hitches |
| … after a swipe across a chapter boundary | 0 / 0 in each run (`sw1`–`sw3`) | 0 / 0 | slice 3: 0 / 0 | Animation Hitches |
| … after the cancelled drag, and after the three quick taps | 0 / 0 and 0 / 0 in each run (`tp1`–`tp3`) | 0 / 0 | — | Animation Hitches |
| The tail: from the last frame whose page moved ≥ 0.5 device px to the last frame | Two readings, from the frame timestamps and the spring curve (Method). **A**, moved ≥ 0.5 px since the frame before: swipes 47–60 ms, 6–7 frames (7 in 54 of 63); taps 55–66 ms, 7–8 frames. **B**, drawn ≥ 0.5 px from rest (what `Slide::rest_at` aims for): swipes 16–25 ms, 2–3 frames (3 in 49 of 63: 17 / 11 / 21 a run, all 21 in `sw3`); taps 16–17 ms, 2 frames in all 60. Over 63 swipe turns (`sw1`–`sw3`, the boundary swipes included) and 60 tap turns (`tp1`–`tp3`). **Over budget under A, and by one frame in most swipes under B (49 of 63): [#147](https://github.com/dimaportenko/ook/issues/147); the planned fix is [#146](https://github.com/dimaportenko/ook/issues/146)** | ≤ 2 frames | — | Animation Hitches; spring model |
| Power Profiler, 60 s with a swipe every 10 s | Ook's CPU 1097 / 1106 / 1112 ms over 60 s (1.8 % of one core). Mean impact per second: CPU 0.0117 / 0.0117 / 0.0117, GPU 1.413 / 1.419 / 1.380, display 3.36 / 3.56 / 3.20, networking 0.0. GPU impact is 13–15 in the second of each turn and 0 in every other second | record | slice 2: CPU 459 ms / 60 s, impact CPU 0.01, GPU 0.025, display 3.0 | Power Profiler |
| … with a tap turn every 10 s | Ook's CPU 992 / 961 / 983 ms over 60 s. Mean impact per second: CPU 0.0116 / 0.0100 / 0.0100, GPU 1.290 / 1.268 / 1.265, display 3.56 / 3.29 / 3.22, networking 0.0. GPU impact is 13 in the second of each turn and 0 otherwise | record | slice 2, as above | Power Profiler |
| Reduce Motion on: frames after a tap turn | **Not measured**: Reduce Motion is a system setting, and `devicectl` has no accessibility switch. Moved to the walk (#140) | the turn lands in ≤ 3 frames | — | — |

**Power, against slice 2.** A turn now draws about 50–60 frames where slice 2's snap drew 3. GPU impact is about 55 times slice 2's (1.27–1.42 against 0.025) and Ook's CPU 2.1–2.4 times (961–1112 ms against 459 ms over 60 s). It all falls in the second of each turn: at rest it's 0. There's no budget, so nothing is over one. The phone was charging, so there's no absolute drain.

**The phone ran out of storage** partway through. After six Power Profiler and three Animation Hitches traces of about a minute each, the next 60 s Animation Hitches traces stopped saving ("Recording failed with errors", or a save that never finished). Then Ook's library read "file error: No space left on device (os error 28)", and an install failed with `NSPOSIXErrorDomain` code 28. Ook's own container held a few MB. The user freed storage, and `sw3`, `tp1` and `tp2` were recorded again on fresh libraries with the same build (`measuring-on-device.md`, Traps). The storage loss also cost the folio screenshots after the cancelled drag and the quick taps: the run that took them opened an empty library, and they weren't retaken within the phone budget.

**Synthetic touches aren't a finger**, as before: they skip UIKit's gesture handling. Every swipe number here depends on that: the drags are straight lines at a constant speed, a move every 8 ms, with the last move and the lift at the same instant.

**Not measured:**
- Reduce Motion (above): in the walk.
- The folio screenshots: the phone's storage, then the phone budget. The console's `[PROBE]` lines stand in for them: no turn on the cancelled drag, three turns on the quick taps.
- A real finger's swipe, flick speed and catch-mid-slide: in the walk.
- Absolute power: the phone was charging.

The seeded library from #124 stays in `com.dimaportenko.ook.dev/` on the phone. The `probe/` libraries were removed, and `main` @ `69d1ee3` (release) was installed over the probe build, with Ook not running.

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** `main` @ `69d1ee3`: debug for `--snap` and `--window-script`, release for `just perf`
- **Rune pin:** `abfa9dbb48d3654453f2eef44dc3a12bb22eae55`

Frames at rest (Rune's frame stats, `--snap OUT --scene X --settle fixtures/pg1661.epub`): `at-rest frames 0` for `book`, `book-chrome` and `book-toc`. One run each: the headless clock is virtual, so a run repeats exactly.

**Ten turns in a real window.** A `--window-script` of Escape at 0.5 s, then → ten times 100 ms apart from 1.0 s, then marks at 2.9 s and 12.9 s, with pg1661 and a temp `--data-dir`. A real window prints no stats line, so the frames come from Rune's `--native --trace OUT.jsonl`, one line per submitted frame on the wall clock (the script's clock, from the first drawn frame):

| Run | Frames during the turns (1.0–2.9 s) | Last frame after the last key | Longest gap | Frames at rest (2.9–12.9 s) |
|---|---|---|---|---|
| 1 | 156 | 510 ms | 19.6 ms | 0 |
| 2 | 155 | 514 ms | 34.3 ms | 1, at 4.1 s, with no commit and `animating` false; the cause wasn't investigated |
| 3 | discarded | | | |
| 4 | 154 | 503 ms | 30.1 ms | 0 |

Run 3 was disturbed: the window stopped drawing at 1.98 s mid-slide, then re-laid out at 11.0 s and 17.5 s (`settle-keep-scroll` commits), which a resize or a change of screen causes and the script doesn't. The machine's load average was 20–45 from other work. The window is at 120 Hz (the trace's header), so 155 frames over the 1.4 s from the first key to the last frame is about every refresh.

The same script headless (`--snap OUT --script turns.json --settle --at 12.9`), Rune's full line: `rune: animating frames 84 (cpu p50 0.195 p95 1.370 ms), at-rest frames 690 (the window draws none; forced cpu p50 0.288 p95 1.624 ms), layout nodes 87, glyphs 6`. The 84 are the frames the turns animate, at the headless 60 fps. The 690 are frames the headless tool forces to play the script's 12.9 s; Rune reports that a real window draws none of them, so the animating frames are the ones to count, and at rest the window draws none.

`just perf` (the load average was 45 when it started):

| Measurement | Value | Slice 4 | Budget |
|---|---|---|---|
| Position save (`save_position_timing`, 500 saves) | median 15 µs, p95 22 µs, p99 44 µs, max 2542 µs | median 14 µs, p95 15 µs, p99 17 µs, max 23 µs | — |
| pg1661 cover decode at 2× (321 × 482 px) | 10.9 / 9.3 / 9.8 / 9.7 / 9.4 ms | 10.8 / 9.9 / 9.5 / 9.5 / 9.7 ms | — |
| pg1661 cover decode at 3× (513 × 770 px) | 12.8 / 12.0 / 12.3 / 12.2 / 11.8 ms | 12.6 / 12.3 / 11.9 / 12.1 / 12.0 ms | — |
| Font setup | 81.542 µs | 641.542 µs | — |
| Layout, first run | 16.244208 ms | 17.051833 ms | 200 ms |
| Layout, next runs | 15.784333 / 15.227875 / 15.59675 / 15.225125 ms | 15.738208 / 15.626042 / 15.495667 / 15.435708 ms | 200 ms |
| Raster per page @2x | 5.7–10.3 ms, 9.4 ms median over 23 pages | 5.7–15.4 ms, 9.6 ms median | — |

```text
9.3 10.1 9.6 9.8 8.9 9.7 10.1 8.7 10.0 8.8 9.0 8.0 9.4 8.9 8.9 10.3 9.6 9.8 9.2 9.4 9.8 9.6 5.7
```

Layout and raster are unchanged, as expected: nothing in slice 5 touches them. The save's max of 2.5 ms and p99 of 44 µs are one outlier under a load average of 45; the median is unchanged. The font setup's drop to 82 µs (slice 4: 641.542 µs) is unexplained, and not investigated. Nothing here needs a ticket.

## Re-measure at Rune `dc94252` (#147)

Measured by an agent on 2026-12-10 for [#147](https://github.com/dimaportenko/ook/issues/147), after the bump to Rune `dc94252` (#152). This re-runs slice 5's swipe and tap traces to check the slide's tail against the decided budget: **reading B**, `animating` false within 2 frames (120 Hz) of the last frame drawn ≥ 0.5 device px **from rest** (`docs/slices-to-parity.md`). Reading A is reported only to compare with slice 5.

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB
- **Build:** release, `main` @ `33657d0`, Xcode 27.2 (27B52), the same probe build as slice 5: `OOK_DEV_BUILD=1`, the tap probe (`OOK_PROBE`), `docs/agents/probe-rust.patch`, and three throwaway `[PROBE]` lines in `strip.rs` (each release and slide with its start offset, velocity, clock and rest time, and each landing). None of it is committed. The strip still lands at the computed rest (`rest_at` + `wake_at` + `snap`). Rune's `rest_within` waits on [anomalyco/rune#5483](https://github.com/anomalyco/rune/issues/5483).
- **Rune pin:** `dc94252`. Its iOS link set adds AVFoundation and AudioToolbox (#152). The probe build launched on the phone with no dyld error.

**Method.** The slice 5 method (above): the same plans, times, rest windows, frame definition and spring model. Each trace opened its own fresh one-book library (pg1661, stored at spine 3's start); the six traces were Animation Hitches plus Points of Interest: `sw1`–`sw3` (58 s) and `tp1`–`tp3` (60 s). The start values come from two console runs (`csw`, `ctp`) with the same plans: swipes released from ±207.78 pt at 1467–1548 pt/s, then `slide pages ±1 from ∓182.22` with `rest_in_ms` 422.4–424.1; tap turns slid from 390 pt at 0 pt/s, `rest_in_ms` 485.7. The model uses ±182.22 pt at ∓1500 pt/s for every swipe, as slice 5 did.

**Everything that differs from slice 5's method:**
- **First-frame convention (`RUNE_STEP`).** The model draws the slide's first presented frame after the release one Rune step (1/120 s) into the spring (`strip.rs`'s `RUNE_STEP`), and every later frame at its command buffer's timestamp after that. Slice 5's text doesn't say where its model put the first frame. This convention reproduces slice 5's tap figures (B: 2 frames in every tap; A: 7–8), but it was checked only on taps, and the swipe results below depend on it.
- **Extra `[PROBE]` fields.** The throwaway `[PROBE]` lines in `strip.rs` also log Rune's clock and `rest_in_ms` at each release and slide, and the clock at each landing.
- **Console runs apart from the traces.** The console figures come from separate runs (`csw`, `ctp`, 21 slides each), not from the traced runs.
- **A dropped turn.** One `sw2` swipe is left out (next paragraph).
- **Power Profiler wasn't re-run** (Not measured, below).

**A turn lost from the trace.** In `sw2`, the forward swipe at 34000 ms (probe time) has no frames from 99 ms after the lift until the next swipe. In that window the trace holds one frame from any process at all (backboardd's), so the recording dropped data there, not Ook. That turn is left out: `sw2` counts 20 swipes, 62 in all.

| Measurement | Slice 6 (`dc94252`) | Slice 5 (`abfa9db`) | Budget |
|---|---|---|---|
| **Tail, reading B** (drawn ≥ 0.5 px from rest → the last frame) | Swipes: 2–3 frames, 16–33 ms; 3 frames in 34 of 62 (12 / 10 / 12 a run). The boundary back swipe, in `sw1` / `sw2` / `sw3`: 3 / 1 / 3 frames. Taps: 2 frames in all 60, 15.7–21.4 ms | Swipes 2–3 frames, 16–25 ms, 3 in 49 of 63; taps 2 frames in all 60, 16–17 ms | ≤ 2 frames: **swipes over by one frame in 34 of 62; taps pass** |
| Tail, reading A (moved ≥ 0.5 px since the frame before) | Swipes: 5–8 frames, 47–73 ms. In 2 swipes (both in `sw2`) the snap frame itself moved ≥ 0.5 px, which reads as 0. Taps: 6–8 frames, 56–69 ms (7 in 27, 8 in 32) | Swipes 6–7 frames, 47–60 ms; taps 7–8 frames, 55–66 ms | for comparison only |
| Tail, from the app's own clock (console) | The landing came 0.9–2.8 ms after `rest_at` in 21 swipe slides (`csw`) and 0.7–6.8 ms after it in 21 tap slides (`ctp`): always under one 8.3 ms frame. So Rune's frame before the landing ran before `rest_at` and drew the page ≥ 0.5 px from rest, and the tail is **1 frame** in all 42 | — | ≤ 2 frames: **passes (inferred)**: assumes Rune draws once per 8.3 ms tick, and it comes from separate `csw` / `ctp` runs (21 slides each), not the traced ones |
| Frames stop after a swipe's lift | 431.8–447.6 / 430.5–440.8 / 429.5–445.9 ms (`sw1`–`sw3`), 63–68 frames from touch-down, 48–51 after the lift | 429.8–440.9 ms, 63–68 frames | ≤ ~800 ms |
| Frames stop after a tap turn | 494.9–503.6 / 493.4–501.6 / 490.4–501.5 ms (`tp1`–`tp3`), 57–59 frames | 492.7–501.3 ms, 57–59 frames | ≤ ~800 ms |
| … after the cancelled drag | 356.0 / 344.3 / 345.0 ms after the lift, 108 / 107 / 109 frames from touch-down. The console showed a release from −21.60 pt at −50.6 pt/s and no slide | 353.8 / 349.4 / 352.8 ms | ≤ ~800 ms; no turn |
| … after three quick tap turns, 200 ms apart | 486.2 / 486.1 / 486.2 ms after the last release, 98 / 100 / 100 frames from the first touch-down. The console showed three slides, the second and third carrying −513 and −493 pt/s | 486.4 / 490.6 / 485.6 ms | ≤ ~800 ms |
| Frames and main-thread run-loop passes over 10 s at rest | 0 / 0 in every window: after the boundary swipe and the last swipe (`sw1`–`sw3`), and after the cancel and the quick taps (`tp1`–`tp3`) | 0 / 0 | 0 / 0 |
| Animation Hitches | `sw1`: one 8.3 ms hitch, 384 ms after a swipe's lift. `sw2`, `sw3`: none. `tp1`: one 8.3 ms hitch 438 ms after a tap's release, and one 16.7 ms hitch at 15.3 s, inside the rest window after the cancelled drag, which has no Ook frame and no main-thread pass (cause not investigated). `tp2`, `tp3`: none. Ook's frames still skip (gaps of 18–33 ms, about 1–2 a turn) | 0 in the turns (slice 6 has three, one of them in a rest window); one 25 ms hitch at launch in `tp2` | record; flag any hitch |

**Against slice 5.** Stop times, frames per turn, rest times and the tap tail all agree with slice 5 within a few ms, and the strip's rest snap is the same code. The swipe tail's distribution did move: 3 frames in 34 of 62 turns (55 %) against 49 of 63 (78 %) in slice 5, and reading A's swipe range is 5–8 frames against 6–7. This may come from the new `RUNE_STEP` first-frame convention (checked only on slice 5's taps) and not from the bump. Slice 5's swipes weren't recomputed under it: its frame timestamps and offsets weren't kept (the traces were deleted, and only the summary figures are in this file), so the convention can't be tested on them. Hitches also differ: slice 5 had none in the turns, this run has three (two in turns, one in a rest window; table above).

**Does B pass?** Open. The trace-and-model method says swipes are over budget (3 frames in 34 of 62) and taps pass. The probe clock says 1 frame in all 42 logged slides, swipes and taps. Taps pass on both. The two methods differ by about one frame, and the likeliest cause (not established) is how they time a frame. The model uses the Metal command buffer's timestamp, and a presented frame lags the draw that made it by about one vsync, so it can place frames later than they were drawn, which would add frames to the tail. The probe clock reads the draw's own time, but it only shows that the landing falls in the first tick at or past `rest_at`, and it errs the other way if Rune draws more than once in a tick. Neither reads the pixels.

**Open:** the cheapest decisive check is a throwaway `[PROBE]` line on each Rune poll during a slide (Rune clock and spring offset), counting the polls with |offset| ≥ 0.5 device px before the landing: one 60 s console run on the iPhone.

**Not measured:** Power Profiler (CPU and GPU impact): it wasn't re-run, since the bump changes neither the frames per turn nor the stop times. Reduce Motion and a real finger stay in the walk, as in slice 5.

The `probe/` libraries were removed (`OOK_PROBE_CLEAN`), the traces were deleted from the Mac, and a clean `main` @ `33657d0` Release was installed over the probe build, with Ook not running. The seeded library from #124 stays in `com.dimaportenko.ook.dev/`.

## Slice 6. Book styling

Measured by an agent on 2026-12-11 for [#161](https://github.com/dimaportenko/ook/issues/161). The budgets come from [#155](https://github.com/dimaportenko/ook/issues/155) ("Testing Decisions"). All of it predates the user's walk ([#162](https://github.com/dimaportenko/ook/issues/162)).

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), on USB. Charging state, Low Power Mode and thermal state weren't read; not material to a same-day before/after on the same phone (no Power Profiler trace this round, and `devicectl` doesn't report them).
- **Builds:** both release, Xcode 27.2 (27B52), installed with `xcrun devicectl`, each a dev build (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE` compilation condition), the Rust probe (`docs/agents/probe-rust.patch`) and two throwaway additions, none of it committed:
  - **After:** `main` @ `3b73927` (every slice-6 ticket merged: #156–#160, #129, #130).
  - **Before:** `main` @ `cba51df` (the slice-5 main at Rune `dc94252`, before any slice-6 ticket), as #155 names.
  - A `[PROBE] paginate <href> spine <n> pages <n> ms <x>` line in `book.rs`'s `lay_out`, with `Instant` around `ReaderEngine::paginate` only (parse, cascade, typeset, paginate; not unzip, not raster). It also printed the time of the `ReaderEngine::blocks` call just before it, which `lay_out` makes once per chapter for the heading levels (below).
  - A tap-probe step `a@ms` that prints RuneView's `accessibilityElements` (identifier, label, value, traits, frame).
- **Rune pin:** `dc94252c8f76d06cf9c423197b37de0ac76ba184`

**Method.** Slice 5's (above), with the same frame definition: a **frame** is one of Ook's Metal command buffers that presents (`metal-command-buffer-frame-assignment`, Ook's pid), and a **display-link tick** is a run-loop pass on Ook's main thread (`runloop-events`, `individual_iteration` rows). Times are from a tap's release (touch-up, 80 ms after touch-down). Rest windows last 10 s and start 1 s after the last frame of the input before them, with no probe step inside one. What changed:

- **Libraries:** one book each, seeded on the Mac with the `ook-core` import example plus a stored position at the chapter's start (`INSERT INTO positions … (<id>, <spine>, ':0', 0)`), so a cover tap at 1.5 s after a cold launch opens that chapter and its first layout is the one timed. A fresh library per run and per build (`measuring-on-device.md`, step 2).
- **Layout times** come from the `[PROBE]` line on the console (`devicectl … --console`), one cold launch per run, `t@1500,101,237;m@7000`. The viewport the worker got was 390 × 763 pt (the probe printed it), at 3×, default reading settings.

| Row | After (`3b73927`) | Before (`cba51df`) | Budget |
|---|---|---|---|
| Layout, `se-t-s-eliot-poetry.epub` `epub/text/poetry.xhtml` (spine 2, 170 KB) | **54.5 / 54.3 / 53.7 ms**, 125 pages | 54.0 / 51.9 / 50.8 ms, 93 pages | record; > 500 ms → ticket: **passes** |
| Layout, `pg-3207.epub` `OEBPS/8656065740308977467_3207-h-2.htm.html` (spine 3, 111 KB) | **28.1 / 29.6 / 28.9 ms**, 35 pages | 27.2 / 27.3 / 27.3 ms, 34 pages | as above: **passes** |
| Layout, `pg1661` spine 3 (`…1661-h-2.htm.xhtml`, II. The Red-Headed League) | **39.7 / 39.0 / 39.6 ms**, 42 pages | 39.7 / 42.7 / 39.7 ms, 41 pages | record |
| Layout, `se-william-shakespeare-hamlet.epub` `epub/text/act-1.xhtml` (spine 4, 132 KB; #164's cascade cost) | 37.6 / 37.4 / 37.6 ms, 47 pages | 34.7 / 34.7 / 33.5 ms, 42 pages | record (not in #161's list) |
| The heading-level pass (`ReaderEngine::blocks`) on the same first open, just before `paginate`, not inside the budget's span | Eliot 45.7 / 43.7 / 42.8 ms; pg-3207 13.4 / 15.0 / 14.1; pg1661 8.7 / 8.4 / 8.4; Hamlet 29.4 / 30.9 / 31.4 | Eliot 11.8 / 14.4 / 14.1 ms; pg-3207 7.4 / 7.7 / 7.5; pg1661 4.0 / 4.0 / 3.8; Hamlet 10.4 / 9.8 / 10.1 | — |
| Memory with the chapter open (`phys_footprint`, `m@7000`; #168's bundled Plex Mono) | Eliot 181.2 / 181.2 / 180.5 MB; pg-3207 157.5 / 177.8 / 177.5; pg1661 174.8 / 167.2 / 179.1; Hamlet 163.0 / 169.5 / 162.5 | Eliot 163.9 / 179.4 / 168.5 MB; pg-3207 164.5 / 165.6 / 169.6; pg1661 176.4 / 171.9 / 169.3; Hamlet 175.9 / 148.0 / 175.8 | record |
| Frames and main-thread run-loop passes over 10 s at rest after opening the Eliot chapter | 0 / 0 in each run (`h1`–`h3`) | — | 0 / 0 |
| … after a tap turn in it | 0 / 0 in each run | — (#154: 0 / 0) | 0 / 0 |
| Frames stop after a tap turn in the Eliot chapter | 497.1 / 495.8 / 496.4 ms after the release, 55 / 58 / 58 frames from touch-down (55 is just outside #154's 57–59) | #154: 490.4–503.6 ms, 57–59 frames | ≤ ~800 ms |
| RuneView's `accessibilityElements` at slice 3's five points | Same shape as slice 3's (below), in all three runs | slice 3's re-measure | same shape |

**Layout.** Every chapter lays out far under 500 ms on the phone, so no ticket. Eliot's `poetry.xhtml`, now hyphenated (#160) and under Standard Ebooks' CSS (#156–#159), takes the same 51–55 ms as before the slice, with 125 pages against 93: the verse's own indents and spacing make the pages longer. Hamlet's act 1 is about 9 % slower (37.5 ms mean against 34.3), pg-3207's prose about 6 % (28.9 against 27.3), and pg1661 the same. What grew is the separate `blocks` pass that `lay_out` runs first, once per chapter, to find the heading levels: it parses and cascades the document again, now with the book's stylesheets, at 43–46 ms for Eliot (from 12–14 ms) and 29–31 ms for Hamlet (from 10). From cover tap to the chapter laid out, Eliot's first open costs about 100 ms of worker time (before: about 65 ms), still under #130's 300 ms "Opening…" delay. No budget covers that pass, so it's ticketed apart: [#174](https://github.com/dimaportenko/ook/issues/174) (the heading-level pass parses each chapter a second time); it's the first thing to share with `paginate` if opening a long chapter ever becomes slow.

**Memory (#168).** The footprint with a chapter open varies by up to about 30 MB from run to run on the same build (148–179 MB before, 157–181 MB after), so this reading can't resolve a font of a few hundred KB. Nothing points to Plex Mono adding dirty memory (`include_bytes!` keeps it in the binary's read-only data, clean and file-backed), but that's not shown by this number. The library's footprint was broken down in neither build ([#133](https://github.com/dimaportenko/ook/issues/133)).

**A missing glyph, found while choosing the walk's chapters:** in Eliot's endnotes (spine 3) the back-link arrow `↩︎` draws as an empty box in a headless Mac snapshot: [#175](https://github.com/dimaportenko/ook/issues/175).

**Frames (`h1`–`h3`, Animation Hitches plus Points of Interest, 30 s each).** Plan `t@1500,101,237;t@15000,375,422`: open the Eliot chapter from the library, then a tap turn. Opening drew 10 frames, the last 195 / 203 / 195 ms after the cover tap's release. The longest gap in a turn (80–90 ms) is the probe's 80 ms hold, between the touch-down's frame and the release that starts the slide. Each trace was 104 MB on the Mac.

**Accessibility tree (rule 13).** VoiceOver stays off, as in slice 3. Three untraced runs of the after build (fresh libraries `y1`–`y3`, pg1661 stored at spine 3) read RuneView's `accessibilityElements` at slice 3's five points, with the plan `t@1500,101,237;a@4000;t@5000,375,422;a@7500;t@8500,20,422;t@10000,20,422;a@12500;t@13500,195,70;a@15500;t@16500,369,69;a@19000`. All three runs gave the same list:

1. The first page of spine 3: its 9 text blocks (`text-0-0` to `text-0-8`), nothing else. The heading "II." carries the header trait (65536); the rest are static text (64).
2. After a turn: page 2's 5 blocks (`text-1-*`).
3. After two back turns, the second across the chapter boundary: spine 2's last page's 2 blocks (`text-40-0`, `text-40-1`). Slice 3 had 1 block there (`text-39-0`): this slice's styles lay the chapters out differently (spine 3 is now 42 pages, from 41).
4. With the chrome shown: those blocks, plus Close book (button), the chapter label "I. A SCANDAL IN BOHEMIA", the build stamp ("3b73927-dirty", static text; the stamp shows in dev builds, #89) and Table of contents (button, "collapsed").
5. With the ToC open: the same, with the ToC button "expanded", plus 16 ToC entries (`toc-0` to `toc-15`; the current chapter's entry also carries the selected trait). The entries below the list's view aren't listed.

No neighbour page is in the list. Every element's frame (`accessibilityFrameInContainerSpace`) lies inside the 390 × 844 pt view, from the 47 pt safe-area top down to 810 pt. `accessibilityFrame` itself read `{0, 0, 0, 0}` for every element with VoiceOver off (Rune sets the container-space frame, and UIKit converts it only for an assistive technology, presumably), so a probe has to read the container-space frame (`measuring-on-device.md`, Traps). Same shape as slice 3: page blocks on screen only, chrome labelled, no neighbour page. The build stamp is new since slice 3 (#89) and isn't in a Release build for distribution.

**Not measured:**
- A real finger: the synthetic taps skip UIKit's gesture handling, as before.
- Power, launch and the slide's tail: nothing in slice 6 touches them, and #161 doesn't ask.
- VoiceOver by ear, and the text-input check (a long-press selection): in the walk (#162, steps 8–11).

**The phone afterwards.** The `probe/` libraries were removed (`OOK_PROBE_CLEAN`) and the traces deleted from the Mac. The walk's five books (listed in #162: The Time Machine, Eliot's Poetry and Hamlet from Standard Ebooks, Moby-Dick and Pride and Prejudice from Project Gutenberg) were imported into the dev library, `com.dimaportenko.ook.dev/`, through a probe-build launch with `OOK_PROBE_IMPORT` pointed at a probe folder of them and no `OOK_PROBE_DIR`, so it stays there with the seed from #124. Then a clean **Debug** build of `main` @ `3b73927` was installed over the probe build (it prints `ook: 3b73927`), with Ook not running. That replaces #161's "clean `main` Release build": #162's walk needs a Debug build with the commit stamp.

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** `main` @ `3b73927`: release for `just perf` and `just corpus`, debug for `--snap`
- **Rune pin:** `dc94252c8f76d06cf9c423197b37de0ac76ba184`

`just perf`, three runs. The load average was 18–59 from other work on the Mac throughout, so the spread here is load:

| Measurement | Value | Slice 5 | Budget |
|---|---|---|---|
| Red-Headed League, layout first run | 28.8 / 19.1 / 18.4 ms | 16.2 ms | 200 ms |
| … next runs | 18.2–26.9 / 21.9–25.3 / 17.0–23.5 ms | 15.2–15.8 ms | 200 ms |
| The Time Machine `chapter-5.xhtml` (new, #155), layout first run | 21.0 / 21.5 / 15.6 ms | — (#164: 11.8 ms) | 200 ms |
| … next runs | 14.6–23.9 / 14.9–17.3 / 14.1–15.5 ms | — (#164: 11.0–11.4 ms) | 200 ms |
| Raster per page @2x, Red-Headed League | median 9.6 / 9.5 / 9.6 ms over 23 pages, 7.7–29.8 ms | median 9.4 ms, 5.7–10.3 ms | — |

```text
9.2 10.3 9.5 9.5 8.6 9.9 10.1 8.5 9.9 9.4 8.8 7.7 9.7 8.7 9.6 9.7 9.5 9.8 9.4 9.3 9.2 10.2 7.8
```

(the second run's raster line). Both layouts are about a tenth of the budget. They're 10–40 % over slice 5's and #164's figures, which were taken at a load of 45 and lower. The third run's Time Machine (14.1–15.6 ms) is the least loaded reading. Not a regression to chase at this load; nothing needs a ticket.

Frames at rest (Rune's frame stats, `--snap OUT --scene X --settle --data-dir <tmp> corpus/se-h-g-wells-the-time-machine.epub --spine 2`, chapter 1): `at-rest frames 0` for `book`, `book-chrome` and `book-toc`. One run each: the headless clock is virtual, so a run repeats exactly.

`just corpus`: 0 failures, no panics. The two Standard Ebooks titles that never downloaded are the same two as in every earlier run (`corpus.txt` lists 71; 69 are on disk).

```text
corpus covers: 69 books, 6 without a cover, 126 decodes, 0 errors, 0 panics or oversize, the slowest 108.7 ms, in 4.2 s
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 55.4 s on 10 threads: 0 failures
```

**#152's window scripts in a real window: not run.** They need a real window on the Mac, and the user was at it. They move to the walk (#162).

**The walk's Mac library.** The five books were imported into `ook-walk-data` (beside the main checkout) with the `ook-core` import example, as books 4–8. Its earlier books were left alone.

## #176 Rune bump re-measure: Rune `f178aae`, `rest_within`

Measured by an agent on 2026-12-11 for [#176](https://github.com/dimaportenko/ook/issues/176) (PR #177). The strip's binding now settles on Rune's `rest_within(0.5 / scale)` (position-only since [anomalyco/rune#5483](https://github.com/anomalyco/rune/issues/5483)), and the rest wake is gone. The model still lands the strip at its own rest. This re-runs [#147](#re-measure-at-rune-dc94252-147)'s swipe and tap traces against the same budget: **reading B**, `animating` false within 2 frames (120 Hz) of the last frame drawn ≥ 0.5 device px from rest.

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB
- **Build:** release, PR #177 @ `d004a08` (stamp `d004a08-dirty`: the probe, uncommitted), Xcode 27.2. The same probe build as #147: `OOK_DEV_BUILD=1`, the tap probe (`OOK_PROBE`), `docs/agents/probe-rust.patch`, and throwaway `[PROBE]` lines in `strip.rs` (each release and slide with its start offset, velocity and `rest_in_ms`, and each landing). New: a throwaway `[PROBE] poll` line on every poll while the strip springs (Rune's clock and the model's offset in device px), behind its own `OOK_PROBE_POLL` variable, set only in the console runs. None of it is committed.
- **Rune pin:** `f178aaec3722c77d6d75fb6ad02a2e789c9ab7ff`

**Method.** #147's, unchanged: the same plans, times, rest windows, frame definition, spring model (±182.22 pt at ∓1500 pt/s for every swipe, 390 pt at 0 pt/s for a tap) and `RUNE_STEP` first-frame convention. Six Animation Hitches plus Points of Interest traces, `sw1`–`sw3` (58 s) and `tp1`–`tp3` (60 s), each on its own fresh one-book library (pg1661 at spine 3's start). Two console runs, `csw` and `ctp`, with the same plans, on libraries of their own. With the console's own release speeds (1469–1654 pt/s) instead of 1500, the swipe counts below move by one turn (35 or 36 of 63 at 3 frames).

**Changes to #147's method:**
- **The per-poll check #147 named** ("Open", above) was run: in `csw` and `ctp`, the polls in each slide whose offset is ≥ 0.5 device px from rest, counted back from the landing poll.
- **Two traces were recorded again.** The first `tp2` and `tp3` recordings ended after 2.0–2.6 s ("Error encountered", "Target app exited") with no frames and no probe steps. A console run on a spare library showed Ook running normally, and both were recorded again on fresh libraries.
- **A turn lost from the trace.** In the second `tp2`, one tap turn (at 32.5 s) has no command buffer from any process in the first 315 ms after the release, while Ook's main thread ran 144 passes there. The recording dropped data, as in #147's `sw2`. That turn is left out: `tp2` counts 19 taps, 59 in all. Its run's per-turn ranges below were recorded with that turn in and the frame exports were deleted after, so `tp2`'s upper stop time isn't known (its other 19 stops were 497.7 ms or more).

| Measurement | #176 (`f178aae`, `rest_within`) | #147 (`dc94252`, computed snap) | Budget |
|---|---|---|---|
| **Tail, reading B, app's own clock** (`[PROBE] poll`: polls ≥ 0.5 px from rest → the landing poll) | **1 frame in all 43 slides**: 21 swipe slides (`csw`), 22 in `ctp` (20 tap turns, the cancelled drag's spring-back, and the three quick taps' last slide). The landing poll is 0.44–0.49 px from rest; the poll before it is ≥ 0.5 px | 1 frame in all 42 (inferred from `rest_at` and the landing clock, not per poll) | ≤ 2 frames: **pass** |
| Tail, reading B, trace and spring model | Swipes: 1–3 frames, 7–27 ms; 3 frames in 36 of 63 (10 / 15 / 11 a run). The boundary back swipe, in `sw1` / `sw2` / `sw3`: 3 / 1 / 2 frames. Taps: 2 frames in all 59, 16–21 ms | Swipes 2–3 frames, 3 in 34 of 62; taps 2 in all 60 | ≤ 2 frames: swipes over by one frame in 36 of 63 on this method; taps pass |
| Tail, reading A (moved ≥ 0.5 px since the frame before) | Swipes 4–8 frames; taps 5–8 | Swipes 5–8; taps 6–8 | for comparison only |
| Frames stop after a swipe's lift | 426.7–437.2 / 427.0–438.2 / 431.3–440.8 ms (`sw1`–`sw3`), 62–68 frames from touch-down. Console: released from ±207.78 pt at 1469–1654 pt/s, slides from ∓182.22 pt, `rest_in_ms` 419.4–423.1 | 429.5–447.6 ms, 63–68 frames | ≤ ~800 ms |
| Frames stop after a tap turn | 493.2–497.5 / from 497.7 / 493.5–501.6 ms (`tp1`–`tp3`), 56–59 frames. Console: slides from 390 pt, `rest_in_ms` 484.7 | 490.4–503.6 ms, 57–59 frames | ≤ ~800 ms |
| … after the cancelled drag | 356.4 / 358.4 / 353.8 ms after the lift, 109 / 107 / 108 frames from touch-down. Console: a release from −21.60 pt at −50.4 pt/s, no slide, one landing | 344.3–356.0 ms, 107–109 frames | ≤ ~800 ms; no turn |
| … after three quick tap turns, 200 ms apart | 494.8 / 492.1 / 486.4 ms after the last release, 100 / 99 / 99 frames from the first touch-down. Console: three slides, one landing | 486.1–486.2 ms, 98–100 frames | ≤ ~800 ms |
| Frames and main-thread run-loop passes over 10 s at rest | 0 / 0 in every window: after the boundary swipe and the last swipe (`sw1`–`sw3`), after the cancel and the quick taps (`tp1`–`tp3`). No wake fires at rest | 0 / 0 | 0 / 0 |
| Animation Hitches | `sw1`: one 16.7 ms hitch and `sw3` one 41.7 ms hitch, both during launch, before the book opens. `tp3`: one 25.0 ms hitch 427 ms after a tap's release, as its slide ends. `sw2`, `tp1`, `tp2`: none. Ook's frames still skip (gaps up to 25–39 ms in a turn) | three: two in turns, one in a rest window | record; flag any hitch |

**Does B pass?** Yes, on the decisive check #147 named: every poll Rune ran in a slide, read on the app's own clock, puts the landing one frame after the last poll drawn ≥ 0.5 px from rest, in all 43 slides. The trace-and-model method still reads swipes one frame over in about half the turns (36 of 63, against 34 of 62 at `dc94252`). It times a frame by its Metal command buffer, about a vsync after the draw (#147's note), and it says the same with the computed snap. Taps pass on both. Stop times, frames per turn and the rest windows match #147 within a few ms.

**Not measured:** Power Profiler (the frames per turn and stop times didn't change); Reduce Motion and a real finger stay in the walk.

The `probe/` libraries were removed (`OOK_PROBE_CLEAN`), the traces and seeds were deleted from the Mac, and a clean Debug build of `main` @ `a10e493` (stamp `ook: a10e493`) was installed over the probe build for the walk (#162), with Ook not running. The dev library in `com.dimaportenko.ook.dev/` (the #124 seed and the walk's books) was left as it was.

## Slice 7. Links, images and embedded fonts

Measured by an agent on 2026-12-12 for [#186](https://github.com/dimaportenko/ook/issues/186), against the budgets in [#180](https://github.com/dimaportenko/ook/issues/180) ("Budgets, each with its reading"). It also answers [#133](https://github.com/dimaportenko/ook/issues/133) (below, "Memory"). All of it predates the user's walk ([#187](https://github.com/dimaportenko/ook/issues/187)). **Nothing is over a budget**, so no follow-up ticket was needed.

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), on USB and charging (the status bar's charging bolt in a `devicectl` screenshot). Free space couldn't be read (`devicectl` gives only the capacity) and the user wasn't asked, so traces were kept short, one on disk at a time, and each was deleted once read (`measuring-on-device.md`, Traps).
- **Builds:** both Release, Xcode 27.2 (27B52), dev builds (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE`), `docs/agents/probe-rust.patch`, and this round's `docs/agents/probe-slice7.patch` (new, below). None of it is committed.
  - **After:** `main` @ `afc2afe` (every slice-7 ticket merged: #181–#185; stamp `afc2afe-dirty`: the probe).
  - **Before:** `main` @ `41574ef` (#174, the last commit before slice 7), as #186 names. It has no first-open hook, so the probe adds the same instants by hand, at the same places (no fonts step: that's #183's).
- **Rune pin:** `f178aaec3722c77d6d75fb6ad02a2e789c9ab7ff`
- **Viewport:** portrait 390 × 763 pt at 3× (the probe printed 1170 × 2289 px rasters), default settings.

**Method.** Slice 6's (above): one-book libraries seeded on the Mac with a stored position, a cover tap at 1.5 s after a cold launch, one library per run and per build. Frames and rest windows are slice 2's definition (a frame is one of Ook's presenting Metal command buffers; a pass is a main-thread run-loop iteration; rest windows last 10 s from 1 s after the last frame of the input before them). New this round:

- **The first-open span (#180, #182's hook).** The probe un-gates #182's `FirstOpen` hook from the `testing` feature and prints it once, at the first view run that puts the landed page's pixels on the page (`Book::drew_page`). Every instant is on one monotonic clock, in ms from `Book::open`. The **total** runs to that view run. The GPU presents it at the next vsync (≤ 8.3 ms at 120 Hz), which the console runs don't time. The sub-spans: the worker opens the publication; registers its fonts; waits for `Job::Layout` (always ≤ 0.5 ms: the view sends it before it takes `Opened` in); paginates (parse, cascade, typeset and paginate, one parse since #174); builds the layers and sends `Laid`; waits for the view to take `Laid` in and land ("Opening…" clears there, #130), then for the `Job::Raster` the landing asks for; rasters the page with its images; and the view takes `Drawn` in and draws.
- **`[PROBE] turn`** prints, for each `Book::turn`, whether the landed page's raster was there when the turn was accepted; **`[PROBE] raster`** prints each raster's worker time and image count.

| Row (3 runs) | After (`afc2afe`): total, ms | "Opening…" clears (landed) | Before (`41574ef`): total | landed | Budget |
|---|---|---|---|---|---|
| `pg1661` spine 3 | **98.0 / 101.2 / 98.1** | 72.2 / 74.8 / 64.7 | 98.0 / 92.0 / 97.8 | 71.5 / 62.9 / 71.5 | < 300 ms: **pass** |
| `se-t-s-eliot-poetry` `poetry.xhtml` (spine 2) | **131.1 / 133.8 / 126.1** | 105.5 / 121.6 / 113.7 | 121.9 / 117.2 / 121.7 | 113.8 / 100.6 / 113.5 | **pass** |
| `pgimg-1342` spine 2, stored at the illustration `i_034.jpg`'s own anchor `27/0:0` (lands on page 5 of the chapter: the plate "Mr. & Mrs. Bennet" and its caption) | **112.9 / 134.8 / 121.4** | 71.4 / 76.5 / 58.4 | 107.0 / 97.0 / 92.7 (no images; lands on page 4) | 69.6 / 47.2 / 63.7 | **pass** |
| `idpf-wasteland-otf-obf` spine 0 (its one document) | **67.5 / 80.2 / 92.2** | 49.9 / 51.1 / 63.2 | 76.9 / 86.1 / 85.6 | 47.6 / 57.0 / 56.4 | **pass** |
| `idpf-moby-dick` spine 6 (`chapter_001.xhtml`) | **84.2 / 59.6 / 71.9** | 42.4 / 33.3 / 42.6 | 76.8 / 56.7 / 71.8 | 39.4 / 27.5 / 42.7 | **pass** |
| `pgimg-1342` freshly imported, no stored position (opens on its cover, decision 6) | **146.5 / 150.8 / 146.9** | 27.1 / 22.3 / 26.8 | — | — | record |

Sub-spans, after (ms, three runs):

| Row | Publication | Fonts | Paginate | Layers + `Laid` | Wait: view lands | Wait: `Job::Raster` (from `Laid`, so it includes the column before) | Raster (with images) | Wait: view takes `Drawn` |
|---|---|---|---|---|---|---|---|---|
| pg1661 sp 3 | 12.6 / 16.8 / 5.5 | 0.9 / 0.9 / 0.9 | 45.9 / 43.1 / 51.2 | 1.8 / 1.7 / 1.6 | 11.0 / 12.0 / 5.4 | 20.2 / 19.0 / 20.1 | 10.7 / 10.2 / 10.7 | 5.9 / 9.2 / 7.9 |
| Eliot | 7.0 / 10.3 / 7.5 | 1.2 / 1.1 / 1.5 | 91.4 / 88.9 / 91.7 | 1.8 | 3.6 / 19.4 / 11.2 | 6.3 / 19.4 / 11.2 | 8.6 / 8.1 / 8.5 | 14.2 / 4.1 / 3.9 |
| pgimg page 5 | 11.1 / 16.4 / 12.4 | 1.1 / 2.3 / 1.0 | 42.5 / 45.9 / 43.5 | 1.1 | 15.6 / 10.9 / 0.3 | 30.1 / 33.4 / 30.7 | 25.0 / 25.2 / 24.6 (1 image) | 2.0 / 10.5 / 8.0 |
| Wasteland | 6.1 / 5.2 / 5.7 | **15.7 / 15.0 / 14.0** (3 obfuscated OTFs) | 26.7 / 27.7 / 27.9 | 1.1 | 0.3 / 2.1 / 14.4 | 0.3 / 2.1 / 14.5 | 15.1 / 15.5 / 16.2 | 2.5 / 13.6 / 12.7 |
| Moby-Dick ch. 1 | 9.9 / 8.8 / 8.6 | **8.8 / 9.7 / 9.7** (STIX) | 11.8 / 11.5 / 11.7 | 0.7 | 11.2 / 2.6 / 12.0 | 24.2 / 6.4 / 25.3 | 15.7 / 19.8 / 15.6 | 13.0 / 2.6 / 0.3 |
| pgimg fresh (cover) | 11.2 / 11.0 / 11.2 | 0.9 / 1.0 / 0.8 | 2.6 / 2.1 / 3.1 | 0.0 | 12.4 / 8.1 / 11.7 | 36.5 / 37.6 / 38.7 | **81.7 / 80.7 / 81.4** (the cover) | 13.6 / 18.3 / 5.9 |

**First open.** Every book opens with its pixels in 60–151 ms, at most about half the budget (the fresh cover's 147–151 ms is just over it), so "Opening…" (#130's 300 ms) never shows. Slice 7 costs little on the plain books: pg1661 and Moby-Dick are within run-to-run noise of before. Eliot is about 10 ms slower on average (130 against 120 ms), 3 ms of it in `paginate` (88.9–91.7 against 86.3–88.1) and the rest in the waits. Its time is still mostly `paginate`'s. The Wasteland is no slower: registering its three de-obfuscated faces costs 14–16 ms, and its `paginate` is 7–13 ms faster than before (26.7–27.9 against 34.7–39.9 ms), probably because the page is set in Old Standard (the cause isn't isolated). The illustrated page costs its image: its raster is 25 ms against 8–9 ms for a text page. The slowest row is the fresh `pgimg-1342`, which now opens on its cover (decision 6): it lays out in 3 ms, then decodes and scales the 257 KB cover JPEG in about 81 ms of raster. The waits on the view (to land and ask for the raster, then to take the pixels in) add 3–57 ms to a row, one to three view frames.

| Row | Reading | Budget |
|---|---|---|
| Raster waits: 20 tap turns 1 s apart in `pgimg-1342`'s spine 2 from a fresh open at its start (`ar1`–`ar3`) | **0 of 20** turns in each run landed on a page without its raster (`[PROBE] turn … drawn true` for all 60) | 0 of 20: **pass** |
| … each image page's raster (worker, decodes included) | page 1 of spine 2 (`i_031`, "He came down to see the place", at the open) 32.6–32.9 ms; then while turning: 5 (`i_034`) 64.7–70.4; 6 (2 images) 72.5–79.9; 10: 67.9–75.1; 12 (2): 67.6–73.5; 15: 69.0–75.3; 19: 67.6–71.4; 23 (2): 63.5–69.7. Spine 1's page 33 (1 image) 28.5–29.5 ms (prefetched at the open). Text pages took 19–40 ms while turning, against 8–10 ms at rest: the slide's frames share the CPU | record |
| Frames and passes over 10 s at rest after a same-chapter link jump (`links.epub` chapter 1, "the second part" → `#second-part`, `j1`–`j3`) | 0 / 0 in each run | 0 / 0: **pass** |
| … after a noteref jump that waited for its chapter (`links.epub` noteref "1" → `endnotes.xhtml#note-1`, spine 3, outside the window of spine 1; `n1`–`n3`) | 0 / 0 in each run | 0 / 0: **pass** |
| … on an image page (`pgimg-1342` spine 2 page 5, opened from the library; `i1`–`i3`) | 0 / 0 in each run | 0 / 0: **pass** |
| … after an external link opened Safari and Ook came back (`links.epub` "Project Gutenberg" → Safari; back by `devicectl … process launch` without `--terminate-existing`; `s1`–`s3`) | 0 / 0 in each run. Ook was away 2.3 / 8.1 / 9.4 s (`s1` came back early: a leftover process threw the script's timing off) and drew one frame on its return. It resumes rather than relaunching (below) | 0 / 0: **pass** |
| Frames stop after a link jump (from the tap's release) | same chapter: 89.9 / 88.5 / 87.8 ms, 6 frames; noteref to another chapter: 108.5 / 105.7 / 106.6 ms, 5–6 frames | ≤ ~800 ms: **pass** |

**Does Ook resume from Safari?** Yes. A plain `xcrun devicectl device process launch --device <udid> com.dimaportenko.ook` (no `--terminate-existing`) brought back the same process: pid 52826 before the link tap, in Safari, and after. A `devicectl` screenshot before the tap and one after the return were byte-identical below 110 pt; above it, the status bar showed "◀ Safari". The trace's life-cycle table shows the same: Background, then Foreground - Active, with one process. So the return is measured here, not left to #187.

**Traces.** Twelve Animation Hitches plus Points of Interest traces, 15–30 s each, 64–166 MB each on the Mac, about 1.2 GB in all, each deleted after export. One Allocations + VM Tracker + Metal Resource Events trace (15 s, 32 MB) was taken for #133.

### Memory (#133)

Sizes in this section are in MiB (1,048,576 bytes) as the probes print them, written "MB": a 1170 × 2289 RGBA page is 10.2 of them (10.7 decimal MB), five are 51.1 (53.5 decimal MB). `phys_footprint` from the tap probe's `m@` (three runs, except where noted), and a breakdown from the probe's in-process VM-tag walk (`vmtags`, dirty pages per region tag), a counting Rust allocator, a `malloc_logger` hook (every malloc ≥ 1 MB, any language) and Instruments' Metal Resource Events. Instruments' Allocations and VM Tracker tables don't come out of `xctrace export` (Traps), so the probe stands in for them.

| State | Footprint (MB) | After a memory warning (`w@`) | Slice 4 / 6 |
|---|---|---|---|
| Library, empty | 43.3–43.4 at 1 s, 37.9–38.1 at 3 s | 37.0–37.2 | slice 4: 31 |
| Library, `n20` (20 books) | 203.3–204.9 at 1 s, 195.7–197.3 at 3 s | 150.5–153.1 | — |
| Library, `n45` (45 books) | 184.6–185.3 at 1 s, 177.0–177.7 at 3 s | 137.2–140.8 | slice 4: 184 at 0.5 s, 158–176 filled |
| A text book open (pg1661 spine 3) | 165.0 / 165.1 / 153.1 | 154.6 / 158.0 / 149.0 | slice 6: 167–179 |
| `idpf-moby-dick` open (STIX faces) | 156.8 / 156.8 / 149.0 | 150.7 / 150.3 / 142.8 | — |
| `pgimg-1342` on an illustrated page (spine 2 page 1, 2.8 s after the open) | 173.0 / 191.9 / 182.1 | 151.8 / 185.6 / 166.3 | — |
| … after 20 turns | 160.9 / 169.3 / 160.2 | 156.0 / 160.3 / 155.4 | — |

`n20` reads 20 MB above `n45` in every run. That's allocator timing in the first second (how much freed cover-decode memory is still unreclaimed, below), not the book count: both libraries decode the covers on screen.

What the footprint is made of (one run each, MB):

| Part | Library `n20` at 1 s (≈ 205) | A text book open (≈ 159) | Whose |
|---|---|---|---|
| `MALLOC_LARGE`, live (`malloc_logger`: every malloc ≥ 1 MB is Rust's) | 19.3: Ook's decoded covers, 11 × 1.5 (16.3), and a 3 MB buffer behind a `LazyLock`, grown by `fmt::write` | 51.1: Ook's five mounted page rasters, 5 × 10.2 (1170 × 2289 RGBA) = 51.1 | **Ook** |
| `MALLOC_LARGE`, freed and not yet reclaimed | **≈ 83** (102 dirty − 19 live) | ≈ 1–15 | the allocator, after **Ook's** churn (below) |
| Metal resources (tag 100, IOAccelerator) | 30.5: cover textures, glyph and image atlases | 38–42: the pages again as textures (Instruments, on `pgimg-1342`: four page textures, 36.1 MB), a 4 MB glyph atlas | **Rune** |
| Drawables (tag 88, IOSurface) | 35.3: three 1170 × 2532 BGRA drawables (`CAMetalLayer`'s default `maximumDrawableCount`), held at rest too | 35.3 | **Rune** |
| `MALLOC_SMALL` and tiny | 27–29 | 16–24 | both (Rust live total: 17.8 in the library, 63.6 with the book) |
| Other regions (tags 0, 1, 7, 21, 30, 35, …: stacks, IOKit, page tables) | ≈ 5 | ≈ 5 | — |
| **Residual** (footprint − the rows above) | ≈ 9 (205 − 196) | −13 to +13: the rows' ranges sum to 141–167 against ≈ 159 | not attributed |

**Do the drawables count in `phys_footprint`?** The recorded data says yes, but weakly. The dirty pages of the VM regions at 1 s in the `n20` library, tag 88 included, sum to about 202 MB against a footprint of 203.6; without tag 88 they'd sum to about 167. The drawables aren't held in an empty library, though: its footprint is 38 MB at 3 s (graphics ledger 2.4, internal 13.0), with room for no 35 MB of them, and no `vmtags` reading was taken there, so when they're allocated (the launch frame only? the first book frame?) is unsettled. Whether they stay at rest was read only with a book open and in the library, and there they did (tag 88 read 35.3 MB at rest in every run without the malloc hook; in the runs with it, which slowed the launch, 23.5 MB, two drawables' worth, so the count isn't fixed either).

- **The library's unexplained 120–170 MB (#133).** About 35 MB is drawables and 30 MB is Rune's Metal resources. 25–30 MB is small heap. The rest, 35–80 MB (and about 9 MB the rows don't attribute), is large allocations that Ook already freed, still counted in the footprint because they haven't been reclaimed. The OS counts that memory as dirty, so jetsam does too: it's real pressure, though not live data. In its first second the library allocates 292 MB in blocks of ≥ 1 MB and frees 272 MB of it. Nearly all of that is the cover decode, which runs for every cover on screen at every launch. The cover file kept at import is the book's full-size cover (701 × 1028 up to 1663 × 2560 px), so each decode does a full-size decode (63 MB over 11 covers), a crop copy (59 MB) and `resize_exact`'s float buffers (149 MB) to make a 513 × 770 cell of 1.5 MB: about 26 MB of large buffers per cover. Freed large blocks stay dirty in `MALLOC_LARGE`. Over five runs it read 78–102 MB at 1 s and 54–102 MB at 3 s, falling on its own, and 19–60 MB after a memory warning. Over the same warning, live large mallocs fell only 9 MB. `malloc_zone_pressure_relief` freed 0 bytes. That's why the footprint swings by 30–45 MB between runs and states, and why slice 4 saw 184 MB at 0.5 s and less once the grid had filled.
- **A book open.** Ook holds the five mounted pages' rasters, 51 MB, as `rune::Pixels`. Rune uploads them to textures (another ≈ 36–40 MB of the same pixels) and keeps reading them for re-uploads, so each page is held twice: once on the CPU, once on the GPU. The worker allocates a fresh 10.2 MB raster for each page it draws (415 MB in ≥ 1 MB blocks over 20 turns of `pgimg-1342`, 361 MB freed). Rust's live heap peaked at 77 MB there.
- **Image decoding.** No decoded image is cached (#182), so an image lives only in its page's raster. A decode's transient is the image at full size plus `resize_exact`'s buffers: in `pgimg-1342`'s decodes the RGBA conversions averaged 3.7 MB (7 of them, 25.6 MB) and the resizes 11.6 MB (2, 23.3 MB). For a 1400 × 2100 plate one RGBA buffer would be 11.8 MB, so a few times that. `MAX_ALLOC` (256 MB, #182's review) bounds one buffer. An image at the 8192 px side limit would fill it (8192² RGBA is 256 MB), and its decode, conversion and resize buffers could take ≈ 0.5–0.7 GB at once on the worker (an estimate from the buffer sizes, not measured; #117 measured about 550 MB for an 11000² PNG); the phone reported ≈ 2.9 GB of `limit_bytes_remaining`, and no corpus image comes near it.
- **A memory warning** frees 37–46 MB in the library: Ook's off-screen covers (Rust 21 → 13 MB) and the reclaim of freed large blocks its frees set off. In a book it frees 4–21 MB. Rune's Metal falls by 2–4 MB (the glyph atlas) and is rebuilt at the next frame (Instruments: 72.9 → 47.5 → 68.9 MB within 30 ms).
- **What could be released.**
  - **Rune:** each page's CPU copy (51 MB with a book open). Rune at the pin has a GPU-only mode for images it decodes (`ImageLimits::with_gpu_only`) but none for app-set RGBA `Pixels`.
  - **Rune:** the drawables at rest (35 MB; 12 MB with two drawables).
  - **Ook:** the cover churn, by keeping a cell-sized cover at import, or decoding JPEGs at a reduced scale.
  - **Ook:** mount fewer page rasters. Five are held (the current page and two each side), 51 MB at 10.2 MB each; three would save 20 MB, at the cost of an earlier raster wait on a quick turn, which the 0-of-20 budget would have to keep.

  Both Rune issues are drafted in the docs PR, for the user's OK (ADR-0004), not posted. Memory has no budget, so the Ook-side levers aren't ticketed.

### Accessibility (rule 13)

No Rune bump in slice 7, so slice 3's five-point list isn't owed (#180). The checks below are #184's, on the device, from the probe's `a@` (RuneView's `accessibilityElements`, VoiceOver off):

- **`links.epub` chapter 1, first page:** the noterefs and links are link nodes (trait 2, link) with their own frames; a link that wraps has one node per line (`has been my partner and helper in many of` / `my most successful cases`). The image link is `image-0-0`, labelled "An ornament" (its `alt`), with the link trait. It comes after the paragraph of links that go nowhere and before "Try the settee…", as in the document. **Pass.**
- **`pgimg-1342` spine 2:** the illustration pages' images have `alt=""` and get no node (page 5: two text blocks only). **Pass.** On page 6 the drop cap `<img alt="M">` is `image-5-0`, labelled "M", with the image trait (4). **Pass.** But it comes *after* its paragraph's text block (`text-5-1`, "R. BENNET was among…"). An image inline in a line of text is ordered after its block, not at its place in the line, so VoiceOver reads the paragraph and then "M". It's in document order between blocks but not within one. Not a budget and not a ticket: it's a line in slice 9's accessibility scope (`docs/slices-to-parity.md`).

### App size

Clean Release builds (no probe), `xcodebuild -configuration Release`: the `Ook` binary is 48,687,424 bytes at `afc2afe` against 48,095,824 at `41574ef`: **+591,600 bytes (+0.56 MiB)**; the `.app` is 47,684 KB against 47,108 KB (+576 KB). That's the WOFF/WOFF2 decoder, SHA-1 and the image and link code together, under #180's ~1 MB flag.

**Not measured:**
- A real finger: the synthetic taps skip UIKit's gesture handling, as before.
- Power, launch and the slide's tail: slice 7 doesn't touch them, and #186 doesn't ask.
- VoiceOver by ear, the touch tint, Safari and Mail by eye: in the walk (#187).

**The phone afterwards.** The `probe/` libraries were removed (`OOK_PROBE_CLEAN`) and every trace deleted from the Mac. The walk's six books that the dev library lacked (`pg-1661`, `pgimg-1342`, `idpf-wasteland-otf-obf`, `idpf-israelsailing`, `idpf-internallinks`, `fixtures/links.epub`) were imported into `com.dimaportenko.ook.dev/` through a probe-build launch with `OOK_PROBE_IMPORT` (`import start 6`, six staged). *Poetry* was already there from slice 6. Then a clean **Debug** build of `main` @ `afc2afe` was installed over the probe build; it prints `ook: afc2afe`, and Ook was left not running. `com.dimaportenko.ook/` was left as it was (its files date from 2026-12-09).

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** `main` @ `afc2afe`, in a clean worktree: release for `just perf` and `just corpus`, debug for `--snap`
- **Rune pin:** `f178aaec3722c77d6d75fb6ad02a2e789c9ab7ff`

`just perf`, three runs (load average 12, 42 and 39 at their starts). Each `first_open_*` row runs three opens itself, so each cell lists 3 × 3:

| Measurement | Value | Slice 6 | Budget |
|---|---|---|---|
| Red-Headed League, layout first run | 30.6 / 19.7 / 18.1 ms | 28.8 / 19.1 / 18.4 ms | 200 ms |
| … next runs | 17.2–19.9 / 17.2–18.1 / 17.1–17.5 ms | 17.0–26.9 ms | 200 ms |
| The Time Machine `chapter-5.xhtml`, layout first run | 26.1 / 16.4 / 15.3 ms | 21.0 / 21.5 / 15.6 ms | 200 ms |
| … next runs | 14.8–18.3 / 14.7–14.9 / 14.6–14.9 ms | 14.1–23.9 ms | 200 ms |
| Raster per page @2x, Red-Headed League | median 9.3 / 9.3 / 9.3 ms over 23 pages, 7.4–10.4 ms | median 9.5–9.6 ms | — |
| `first_open_pg1661_spine_3` (new) | 45.8, 43.4, 43.6 / 42.5, 43.8, 42.8 / 45.1, 43.2, 43.2 ms; "Opening…" clears at 19.9–22.2 ms | — | 300 ms |
| `first_open_pgimg_1342_illustration` (stored at spine 5 `0/0:0`) | 71.1, 69.6, 68.5 / 71.4, 69.4, 68.5 / 71.3, 70.7, 68.6 ms; clears at 21.8–23.1 ms | — | 300 ms |
| `first_open_pgimg_1342_fresh` (the cover) | 91.2, 88.9, 86.3 / 94.4, 87.1, 85.5 / 91.7, 87.9, 85.9 ms; clears at 1.3–1.7 ms | — | 300 ms |
| `first_open_wasteland_otf_obf` | 28.4, 23.7, 22.9 / 25.4, 24.6, 23.3 / 24.7, 24.4, 23.8 ms; fonts registered at 4.2–5.9 ms | — | 300 ms |

Both layouts are a tenth of their budget and match slice 6's. Every first open is a third of its budget or less. Like the phone, the Mac's fresh `pgimg-1342` spends its time on the cover (raster done at 86–91 ms, from 14–15 ms).

Frames at rest (Rune's frame stats, `--snap OUT --scene book --settle --data-dir <tmp> <book> --spine N`, one run each: the headless clock is virtual): `at-rest frames 0` for an image page (`pgimg-1342` spine 2, its full-page illustration), a page with links (`fixtures/links.epub` spine 1) and an embedded-font page (`idpf-wasteland-otf-obf` spine 0).

`just corpus`: 0 failures, no panics; the missing-glyph baseline holds (`corpus_missing_glyphs_within_baseline` passes). The same two Standard Ebooks titles are missing as in every run.

```text
corpus covers: 69 books, 6 without a cover, 126 decodes, 0 errors, 0 panics or oversize, the slowest 100.9 ms, in 3.8 s
missing glyphs: 5508894 placeholders for 2373 code points in 15 of 69 books
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 60.1 s on 10 threads: 0 failures
```

Of the 15 books with placeholders, 12 are IDPF samples (`idpf-mahabharata` alone has 5,468,866). The three others are `pg-2701` (3), `pg-4300` (3) and `se-herman-melville-moby-dick` (2).

**The hand cursor: not run.** The user was at the Mac and real windows were off for this round, so the `--window-script` and `screencapture -l` check wasn't run. It's #187, step 2.

**The walk's Mac library.** `pg-1661`, `pgimg-1342`, `idpf-wasteland-otf-obf`, `idpf-israelsailing`, `idpf-internallinks` and `fixtures/links.epub` were imported into `ook-walk-data` with the `ook-core` import example, as books 11–16. *Poetry* (book 5, slice 6) was there already. Its earlier books were left alone. Book 1 is the fixture's copy of *The Adventures of Sherlock Holmes* and book 11 is `pg-1661`; both have the contents page.

## Slice 8. Themes and reading settings

Measured by an agent on 2026-12-12 and 13 for [#207](https://github.com/dimaportenko/ook/issues/207), against the budgets in [#201](https://github.com/dimaportenko/ook/issues/201) ("Budgets, each with its reading"). It's also rule 13's device re-measure after the Rune bump ([#202](https://github.com/dimaportenko/ook/issues/202), `f178aae` → `4007e61`). All of it predates the user's walk ([#208](https://github.com/dimaportenko/ook/issues/208)). **Nothing is over a budget**, so no follow-up ticket was needed. The round stopped when the phone was unplugged, so the phone's walk setup (below, "The phone afterwards") is still to do.

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), on USB. `devicectl` doesn't report free space or charging, and the user wasn't there to ask. Free space was unknown, so traces were kept short and few: ≈ 560 MB in all (four sized on the Mac: 139, 138, 119 and 27 MB; the other five App Launch traces weren't sized and are assumed like the first), one on the Mac at a time, each deleted after export.
- **Builds:** both Release, Xcode 27.2, built for `generic/platform=iOS`, both dev builds (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE`). None of the probe is committed.
  - **After:** `main` @ `db14359` (every slice-8 ticket merged, #202–#206; stamp `db14359-dirty`). It carries `probe-rust.patch`, the iOS half of `probe-slice7.patch` and the new `docs/agents/probe-slice8.patch`.
  - **Before:** `main` @ `87264d6` (#202's parent: slice 7's code at Rune `f178aae`, the docs commits after `1e87be2` aside). It carries `probe-rust.patch` and `probe-slice7.patch`. It's used for the footprint and cold-launch rows only.
- **Rune pins:** after `4007e6175eea2dcc305841996414ae876c43c5cf`; before `f178aaec3722c77d6d75fb6ad02a2e789c9ab7ff`.
- **Viewport:** portrait 390 × 763 pt at 3×. The worker's layout viewport is 390 × 719 pt (the page less its folio).

**Method.** Slice 7's (above), with one-book libraries seeded on the Mac with a stored position (and, for the first-open row, a `settings` row), a cover tap at 1.5 s after a cold launch, and one library per run. What's new or changed:

- **The spans** are #203's `ThemeChange` and #204's `TypographyChange` hooks, un-gated by `probe-slice8.patch`. Each runs from the control's handler (the tap's release reaches it within one frame) to the view run that draws the result. The GPU presents that at the next vsync, ≤ 8.3 ms later, which the console runs don't time. The sub-spans are the hooks' own steps.
- **The re-parse comparison.** #201 asked for the same steps at #204's parent commit, but that commit has no steppers to tap. So the after build has a switch, `OOK_PROBE_NORESTYLE=1`, that drops the kept styled blocks before every lay-out. Every step then parses and cascades again, on the same binary.
- **Frames at rest are counted in-process, not traced.** The tap probe's new `q@ms,dur` step counts main-thread run-loop wakeups (`afterWaiting`) in a window and prints their times. Rune draws from a display link on the main run loop, so a frame needs a wakeup, and 0 wakeups means 0 frames and 0 passes. "Frames stop" here is the last wakeup after the input. One Animation Hitches trace cross-checked it ("Frames", below). This saved one trace per rest window: by estimate about 15 traces, at the 64–327 MB that earlier rounds' traces took (slice 7's section; `measuring-on-device.md`, Traps).
- **Cold launch** comes from App Launch traces (`life-cycle-period`): process start to Foreground-Active, with the probe inert.
- **The slide's tail with `frame_latency(1)`** uses #176's per-poll method (`OOK_PROBE_POLL`) on the app's clock. Each setting also got one Animation Hitches trace of presented frames, because the per-poll method turned out not to see the difference (below).

**Tap points**, checked against `devicectl` screenshots. They're listed in `measuring-on-device.md`.

#### Theme, typography, saving

| Row (3 runs) | Reading | Budget |
|---|---|---|
| Theme change, pg1661 sp 3 page 1, Day → Night | **41.67 / 41.72 / 41.59 ms**: saved 0.72–0.80, kit 0.75–0.84, `Job::Raster` taken 0.94–0.98, rastered 36.2–37.2, `Drawn` taken 41.4–41.5 | < 100 ms: **pass** |
| … Night → Sepia | **33.30 / 41.66 / 41.64 ms** (rastered 32.8–37.4) | **pass** |
| … the last mounted neighbour's raster lands (5 mounted pages) | +91.3–91.5 ms after the release, both changes | record |
| Theme change, `pgimg-1342` sp 2 page 5 (the plate), Day → Night | **75.01 / 74.90 / 66.87 ms** (rastered 64.7–69.7: the image decode) | **pass** |
| … Night → Sepia | **74.98 / 74.87 / 75.00 ms** | **pass** |
| … the last neighbour lands | +133.0–141.4 ms | record |
| Typography, Eliot `poetry.xhtml` (sp 2) page 10, font size 100 → 125 % | **99.84 / 99.15 / 107.26 ms**: layout taken 0.8–1.5, applied 2.8–3.6, paginated 83.0–84.5, `Laid` sent 85.3–86.8, landed 91.0–92.3, rastered 98.7–99.8. Lands on page 14 of 195 | < 250 ms: **pass** |
| … the same step re-parsing (`OOK_PROBE_NORESTYLE`) | 124.15 / 123.65 / 124.06 ms | — |
| … back to 100 % | restyle 107.50 / 107.52 / 108.26; re-parse 124.87 / 124.89 / 132.28 ms. **Back on page 10 of 137**, as it started | **pass** |
| … line length 70 → 45 (five steps, each timed) | restyle 106.6–108.3 ms a step; re-parse 123.3–132.3 ms. Still 137 pages: at 100 % the 390 pt column is already narrower than 45 ch, so line length changes nothing on the phone | **pass** |
| … font Publisher → Humanist (the face's first use) | restyle **99.98 / 99.79 / 99.91 ms**; re-parse 116.48 / 124.94 / 116.45 ms. 128 pages | **pass** |
| Typography, pg1661 sp 3, font size 100 → 125 % | restyle **91.53 / 90.00 / 91.55 ms**; re-parse 98.16 / 98.19 / 98.18 ms. 45 → 69 pages | **pass** |
| Rapid changes: five + taps 150 ms apart on Eliot page 10 (100 → 225 %) | the 225 % page drawn **58.32 / 58.15 / 58.34 ms** after the last release. **4 intermediate layouts drawn** in each run (all five were): after the first, each restyle took 34–43 ms, so each finished before the next tap. Lands on page 40 of 523 | < 400 ms: **pass** |
| No wait after a change: pg1661 sp 3, three pages from its end, + then (1 s later) 5 tap turns 1 s apart from 3:66 across the end to 4:1 | **0 of 5** turns without a raster, in each run (`[PROBE] turn … drawn true`) | 0 of 5: **pass** |
| First open under Night, Humanist, 150 % (settings row seeded), pg1661 sp 3 | **100.9 / 105.5 / 93.3 ms** (paginate 47.7–51.7; landed at 71.9–89.0) | < 300 ms: **pass** |
| … Eliot `poetry.xhtml` | **125.7 / 126.2 / 122.9 ms** (paginate 86.2–92.5; 248 pages) | **pass** |
| Settings save on the UI thread: 100 steps 250 ms apart (font size + and −, Settings screen › Reader theme, no book open) | median 574 / 545 / 526 µs, p95 730 / 713 / 677, **p99 798 / 899 / 1303 µs**, max 1217 / 2575 / 1707 | p99 < 2 ms: **pass** (slice 4's position save: ≈ 0.7 ms) |
| Panel open: from the "Aa" release to the frame drawing the panel | ≈ 1 frame. The view run that builds the panel is in the same main-thread pass as the press handler, 0.2–0.4 ms after it. The run-loop wakeups put that pass 3–10 ms after the release, and the GPU presents it ≤ 8.3 ms later | record; flag > 100 ms: **not flagged** |

**Eliot, restyle against re-parse, device against Mac.** On the phone the restyle saves about 15 % of the step's layout. For the 100 → 125 % step the layout is 81.5–83.8 ms against 98.3–99.5 ms, and the whole step 99.2–107.3 ms against 123.7–124.2 ms, 16.8–24.5 ms saved. Pooled over all eight steps of the three runs (font size up and back, five line-length steps, Humanist), the layout is 77.7–84.3 ms against 94.5–104.3 ms. That's less than the Mac's 32 % (#212's review: 51.0 → 34.7 ms) and less than #201's estimated 40–50 %. The restyle skips the 47–63 ms parse and cascade as designed. But the first restyled step's typeset takes 68–71 ms on the phone, against 30–33 ms inside a re-parse or at the open, and its paginate 10.9–12.4 ms against 7.9–9.0 ms (pooled over the eight steps). In a quick run of steps, the restyles after the first typeset in 24–31 ms (the rapid-change row). So the likely cause is the CPU clock: a re-parse spends ~50 ms parsing first, which ramps the core up before typeset starts, while a restyle starts typesetting on a core that was idle. That's a hypothesis, not verified. pg1661's chapter shows the same thing: layout restyle 55.5–56.5 ms (typeset 44.9–45.3) against re-parse 57.5–58.7 ms (typeset 31.3–34.2). Every step is under half its budget either way, so decision 7 stands on the Mac's numbers, and the phone's saving is smaller. The equivalence held on the device: both paths gave the same page counts at every step.

#### Frames

| Row (3 runs) | Reading | Budget |
|---|---|---|
| Main-thread wakeups over ≥ 10 s at rest (`q@`; 11–12 s windows from the input) | **0 after the last wake** in every window, each run: on a still page (pg1661, opened from the library), after a tap turn, with the panel open, with the Font listbox open, with the panel open after a typography change landed, after the panel closed, after a same-chapter link jump (`links.epub` "the second part"), on the Settings screen, and in the library under Night (seeded `settings` row) | 0 / 0: **pass** |
| Last wakeup after the panel opens | 567.7 / 564.5 / 580.4 ms | ≤ ~800 ms: **pass** |
| … after it closes ("Aa" again) | 516.3 / 506.8 / 510.2 ms. Continuous ticks end at 151–170 ms, then one isolated wakeup at ≈ 510 ms. Presents (the trace below, one run) stop 74 ms after the press | ≤ ~800 ms: **pass** |
| … after the Font listbox opens | 868.2 / 881.7 / 880.9 ms | record (just over the panel's ~800 ms; the listbox has no budget) |
| … after a typography change (font size +, panel open) | 569.9 / 566.7 / 561.8 ms | record |
| … after a tap turn | 649.4 / 663.1 / 645.5 ms | record (wakeups, not presents; slice 5's ≤ ~800 ms is read by presents) |
| … after a link jump | 516.6 / 523.6 / 518.3 ms | record (as above) |
| … after opening the Settings screen | 167.5 / 167.2 / 157.3 ms | record |
| Rule 13 after the bump: at rest on a still page, after a tap turn, after a link jump | 0 / 0 (rows above) | 0 / 0: **pass** |
| Cross-check, one Animation Hitches trace (33 s): open pg1661, "Aa", the Font listbox, close it, +, "Aa" | presented frames, one burst per input: the panel opening 55 frames over 481.5 ms; the listbox opening 85 over 788.1 ms; the listbox closing (a tap on the Font picker) 34 over 301.4 ms; the + step 55 over 471.6 ms; the panel closing 2 over 74.0 ms. **No presents between bursts**, and 0 hitches | — |

The trace agrees with the counter at rest: nothing presents between bursts, and the counter reads 0 there too. After an input the counter can run longer than the presents. The panel opening, the listbox and the + step present for about as long as their wakeups run. But closing the panel presents 2 frames over 74 ms, while its wakeups tick on to 151–170 ms and come once more at ≈ 0.5 s. Those are display-link ticks and a timer that don't draw; the cause wasn't investigated. So a "last wakeup" row is an upper bound on when frames stop, not a frame count.

#### Memory and the bump

`phys_footprint` from the tap probe's `m@` (MiB, written "MB" as in slice 7). Same plan in both builds: pg1661 sp 3 opened at 1.5 s, `m@` at 8 s, a memory warning (`w@`) at 9 s, `m@` at 11 s.

| State (3 runs) | Footprint | After a memory warning | Drawables (VM tag 88) |
|---|---|---|---|
| Before (`f178aae`), pg1661 open | 143.1 / 151.4 / 150.3 | 141.4 / 142.8 / 142.8 | 35.3 (three) |
| After (`4007e61`), pg1661 open | 150.6 / 165.7 / 162.0 | 145.1 / 143.6 / 152.4 | 35.3 (three) |
| After, the panel open (2.5 s later) | 155.0 / 152.9 / 153.2; 161.2 / 158.4 / 160.7 in the at-rest runs | — | 35.3 |
| After, Eliot open (its window's kept styled blocks, spines 1–3) | 162.5 / 166.4 / 154.7 | 154.9 / 152.8 / 148.7 | 35.3 |
| After, `OOK_PROBE_FL1` (`.frame_latency(1)`), pg1661 open | 145.1 / 133.4 / 134.3 | 135.5 / 131.6 / 130.7 | **23.5 (two)** |

- **The bump changes the drawables only with `.frame_latency(1)`.** At the default (2, three drawables) tag 88 reads 35.3 MB in both builds. After the bump the open book reads 5–15 MB more than before. The difference is in small malloc (tag 2) and in large malloc that's been freed but not reclaimed (tag 3, the churn slice 7 described). Footprints after a warning differ by 2–10 MB. Slice 7's run-to-run swing was 30 MB, so this reading can't pin a cause.
- **The kept styled blocks are small on the phone.** On Eliot a memory warning drops the Rust heap from 63.3 to 60.2 MB in all three runs (10.5 k fewer allocations; `OOK_PROBE_HEAP`). That 3.1 MB covers the kept blocks and the raster glyph cache together. The footprint falls by 7.6 / 13.6 / 6.0 MB. That includes Rune's Metal memory (VM tag 100), which fell 40.6 → 36.6 MB in each run, as in slice 7's warning (its glyph atlas). `just corpus` on the Mac puts Eliot's window at 5.13 MB and the corpus's largest at 8.77 MB (`idpf-epub30-spec` spines 4–6). **Not flagged** (> 10 MB).

#### `frame_latency(1)`: not kept

#207 asked for the footprint and frames at rest at the default first (above), then `.frame_latency(1)` on iOS only, kept only if the slide's tail stays within slice 5's budget at 120 Hz.

| Reading | Default (2) | `frame_latency(1)` |
|---|---|---|
| Drawables (tag 88), pg1661 open | 35.3 MB | **23.5 MB** |
| Footprint, pg1661 open | 150.6–165.7 MB | **133.4–145.1 MB** |
| Main-thread wakeups at rest after a tap turn | 0 (last wake at 645–663 ms) | 0 (last wake at 651–659 ms) |
| Tail, reading B on the app's clock (#176's per-poll method; 21 swipe slides and 21 tap slides each, `csd`/`ctd`, `csf`/`ctf`) | the landing poll 0.41–0.51 px from rest, the poll before it 0.50–0.61 px: **1 frame** in all 42 | the same: **1 frame** in all 42 |
| Polls per slide; rest time from the slide's start | swipes 46–48, 423–433 ms; taps 51–56, 485–493 ms | swipes 46–49, 423–433 ms; taps 53–56, 483–493 ms |
| **Presented frames per swipe** (one Animation Hitches trace each, 10 forward swipes 1.5 s apart, pg1661 sp 3) | **62–67 frames** over 565–574 ms, at 8.3 ms. 1 hitch, 33 ms, at launch | **32–35 frames** over 573–590 ms, at **16.7 ms** (60 Hz). 0 hitch rows |

**Decision: the iOS host keeps the default. It applies #207's rule by its intent, not its method; the user can overrule it.** #207's rule named #176's method for the tail, and that method reads both settings as passing: 1 frame in all 42 slides each. It times Rune's polls, and Rune still polls at 120 Hz with `frame_latency(1)` (`measuring-on-device.md`, Traps). What changes is what reaches the screen. With `frame_latency(1)` the iPhone presents a slide every 16.7 ms, 32–35 frames a swipe, where the default presents 62–67. Slice 5's swipe at 120 Hz drew 63–68 frames from touch-down (its "Frames stop after a swipe's finger lifts" row, above), and slice 5's by-hand check asks for "no visible hitches at 120 Hz" (`slices-to-parity.md`, slice 5, written for the macOS trackpad). Half the presented frames fails that 120 Hz reading, so the saving of one drawable, 11.8 MB, isn't taken. If the user prefers the memory, adding `.frame_latency(1)` in `apps/ios/ook-ios` is a one-line change, already measured here. A Rune issue is drafted in the docs PR (#215), not posted.

One thing both settings share: every slide has one 25–42 ms gap between polls, about 60 ms before rest (swipes at +356–373 ms, taps at +416–425 ms from the slide's start). Rune skips 2–4 polls there while the page is a few pixels from rest. The trace shows it as one 32–46 ms gap in presents. It's not investigated, and it doesn't touch the tail.

#### Cold launch

App Launch traces (the first was 27 MB on the Mac; the others weren't sized), each into a one-book probe library (pg1661, no stored position, so the library opens). Process start → Foreground-Active:

| Build | Runs | `sceneWillConnectTo` | System interface init |
|---|---|---|---|
| Before (`87264d6`, Rune `f178aae`) | **110.9 / 111.1 / 110.0 ms** | 38.1 / 38.9 / 37.3 ms | 21.5–22.0 ms |
| After (`db14359`, Rune `4007e61`) | **125.6 / 118.4 / 114.8 ms** | 41.9 / 46.2 / 41.9 ms | 38.1 / 22.1 / 21.5 ms |

The after build launches 4–8 ms slower, in `sceneWillConnectTo`, where the app is built. The likely cause is the settings load (#203) and the theme's kit; it isn't isolated. The first run's 15 ms more is its system-interface init (38 against 22 ms), which isn't Ook's. "Initial Frame Rendering" is 4.1–4.2 ms in both. The ~4 s blank the simulator showed once (#210's review, listed in #208's walk items) doesn't happen on the device. The Night launch flash (decision 8) is in the walk.

**The iPhone status bar under Night** is light (clock and battery white on the dark header), from a `devicectl` screenshot of a probe library's book.

**Not measured:**
- Absolute power and charging state: not read.
- A real finger and VoiceOver by ear: in the walk (#208).
- The theme rows' presents: timed to the view run, as #201's reading says.

**The phone afterwards: not done yet.** The round stopped when the phone was unplugged. The phone has the after probe build (Release, `db14359-dirty`) installed over the old app, with nothing uninstalled. The probe libraries (`com.dimaportenko.ook.dev/probe`, ≈ 115 MB of seeds) are still on it. Still to do: remove them (an `OOK_PROBE_CLEAN` launch), check the dev library for the walk's books and its settings, install the clean Debug build of the walk's commit, and leave Ook not running.

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2
- **Build:** `main` @ `db14359` in a clean worktree: release for `just perf` and `just corpus`, debug for `--snap`. The load average was 24–34 throughout (Spotlight indexing fresh worktrees' `target/`s).
- **Rune pin:** `4007e6175eea2dcc305841996414ae876c43c5cf`

`just perf`, three runs:

| Measurement | Value | Slice 7 | Budget |
|---|---|---|---|
| Red-Headed League, layout first run | 35.8 / 19.0 / 19.9 ms | 30.6 / 19.7 / 18.1 ms | 200 ms |
| … next runs | 18.4–24.4 / 17.8–18.5 / 18.0–18.5 ms | 17.1–19.9 ms | 200 ms |
| The Time Machine `chapter-5.xhtml`, layout first run | 30.7 / 16.1 / 16.3 ms | 26.1 / 16.4 / 15.3 ms | 200 ms |
| … next runs | 15.6–22.1 / 14.9–15.3 / 14.9–15.4 ms | 14.6–18.3 ms | 200 ms |
| Raster per page @2x, Red-Headed League | median 9.6 / 9.6 / 9.6 ms over 23 pages | median 9.3 ms | — |
| `restyle_time_machine_longest_chapter` (new, medians of 21) | restyle 11.80 / 11.80 / 11.83 ms (apply 0.001, typeset 8.19–8.36, paginate 3.41–3.42) against fresh 14.19 / 14.31 / 14.42: **17 / 18 / 18 % saved** | — | — |
| `restyle_pg1661_spine_3` (new) | restyle 15.48 / 15.52 / 15.46 ms against fresh 17.15 / 17.20 / 17.21: **10 %** | — | — |
| `settings_save_timing` (new, 500 saves) | median 21 / 16 / 16 µs, p95 55 / 22 / 24, **p99 115 / 30 / 30 µs**, max 540 / 47 / 92 | position save: p99 68 / 27 / 35 µs | — |
| `theme_change_timing` (new, pg1661, three changes a run) | → Night 5.6–6.7 ms, → Sepia 5.5–6.0 ms | — | — |
| `typography_change_timing` (new, pg1661, + then −) | up 34.0–46.4 ms, down 34.7–40.0 ms | — | — |
| `first_open_pg1661_spine_3` | 51.4, 48.5, 47.1 / 47.6, 45.8, 45.8 / 49.8, 46.6, 46.2 ms | 42.5–45.8 ms | 300 ms |
| `first_open_pg1661_spine_3_humanist_150` (new) | 49.9, 45.5, 44.5 / 45.4, 44.4, 44.7 / 48.3, 44.1, 44.7 ms | — | 300 ms |
| `first_open_eliot_poetry_humanist_150` (new) | 79.7, 86.2, 73.7 / 79.2, 79.9, 72.5 / 80.1, 80.9, 72.9 ms | — | 300 ms |
| `first_open_pgimg_1342_illustration` | 70.0–78.5 ms | 68.5–71.4 ms | 300 ms |
| `first_open_pgimg_1342_fresh` (the cover) | 88.8–96.8 ms | 85.5–94.4 ms | 300 ms |
| `first_open_wasteland_otf_obf` | 25.2–28.2 ms | 22.9–28.4 ms | 300 ms |

Everything is within a few ms of slice 7, or within the load's noise. The first runs are slower at the higher load.

Frames at rest (`--snap OUT --scene X --settle`, one run each: the headless clock is virtual): `at-rest frames 0` for `book-panel` and `book-night` (pg1661 sp 3), `settings` at 900 × 700 and 390 × 844, `settings-reader-theme`, `settings-acknowledgements` and `library-night` (three books).

`just corpus`: 0 failures, no panics, and the missing-glyph baseline holds. The same two Standard Ebooks titles are missing as in every run.

```text
corpus covers: 69 books, 6 without a cover, 126 decodes, 0 errors, 0 panics or oversize, the slowest 171.9 ms, in 5.5 s
missing glyphs: 5508780 placeholders for 2368 code points in 15 of 69 books
corpus kept blocks (#204): the largest window of three is 8.77 MB: idpf-epub30-spec spine 4–6
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 95.2 s on 10 threads: 0 failures
```

**The title bar in a real window under Day and Night: not run.** Real windows were off for this round, so the `screencapture -l` check stays in the walk (#208, step 3).

**The walk's Mac library.** `ook-walk-data` already holds the six walk books (books 11, 5, 12, 13, 14 and 16, from slices 6 and 7). Its `settings` row was Sepia at 150 % with line height 1.60 from earlier use. No `ook-macos` had it open, so it was reset to the defaults: Day, Publisher, 100 %, 1.40, 1.00, 70.

## Slice 9. Selection and VoiceOver

Measured by an agent on 2026-12-13 for [#223](https://github.com/dimaportenko/ook/issues/223), against the budgets in [#216](https://github.com/dimaportenko/ook/issues/216) ("Budgets, each with its reading"). All of it predates the user's walk ([#224](https://github.com/dimaportenko/ook/issues/224)). **One row is over its budget in the tail: the edge tap's turn.** Measured against the original 508.3 ms (interval + one frame) it was over by 3–37 ms; [#241](https://github.com/dimaportenko/ook/issues/241) changed the budget to interval + two frames, 516.7 ms, and against that the view runs' low end is within but every presented frame in the traces is over (0.6–28.2 ms), pending Rune's fix ([rune#6966](https://github.com/anomalyco/rune/issues/6966)). **Real VoiceOver wasn't on for any device row.** The user kept it off on the phone. So the VoiceOver rows were measured two other ways, each labelled: on the simulator for behaviour, and on the phone with Rune's accessibility host forced on. Real VoiceOver on the device is a by-ear item in #224's walk.

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB (charging state not read: `devicectl` doesn't report it). The user confirmed at least 5 GB free (noted on #223). Unplugged, the CPU clock may ramp differently, so absolute spans could differ.
- **Builds:** Release, Xcode 27.2, built for `generic/platform=iOS`, a dev build (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE`): `main` @ `3bb9d36` (every slice-9 ticket merged, Rune's second bump #237, and #240's launch-stack fix; stamp `3bb9d36-dirty`). It carries `probe-rust.patch`, the iOS half of `probe-slice7.patch`, `probe-slice8.patch`, and this round's new `docs/agents/probe-slice9.patch`. None of the probe is committed. There's no before build: slice 9's rows are new.
- **Rune pin:** `54226f6`.
- **Viewport:** portrait 390 × 763 pt at 3×. The page is 390 × 719 pt below the header, from y 91.

**Method.** One-book libraries seeded on the Mac (pg1661, `fixtures/pg1661.epub`, with a stored position at spine 3), a cover tap at 1.5 s after a cold launch, and one library per run. pg1661's spine 3 is 45 pages on the phone. What's new:

- **No `testing` hook for the held tap.** #216 assumed the arbiter would record a held tap's release and fire instants under `testing`, but `main` has no such hook. So `probe-slice9.patch` prints them as `[PROBE]` lines: each arbiter step, the poll that fires the held turn (with how many polls ran while it was held), the turn's accept, the poll that starts the slide, the selection change, the selection menu being built, the assistive turn and the announcement.
- **One clock across Rust and Swift.** Every new line carries `abs=`, the host's uptime clock in ms (`mach_absolute_time`). That's the clock of the tap probe's `CACurrentMediaTime()`, so a Rust line and a Swift line subtract directly. The tap probe prints `touch-down` / `touch-up abs=` for each tap.
- **"The first frame" is the view run that starts the slide**, plus up to 8.3 ms to present, as in slices 7 and 8. Animation Hitches traces give the presented frames.
- **The VoiceOver action is posted by the probe.** `n@` finds the first element offering "Next page" (the page's first paragraph) and calls the custom action's own target and selector, as UIKit does when VoiceOver runs it. `b@1` calls `accessibilityActivate()` on the "Next page" turn button. Synthetic taps still skip UIKit's gesture handling.
- **Frames at rest** are counted in-process with the tap probe's `q@` (main-thread run-loop wakeups, slice 8's method) over 16 s from the input. That covers #223's ask for a window about 15 s past the last input, which catches Rune's post-idle glyph-atlas reclaim (anomalyco/rune#6695): one burst is a pass, a repeat would be a bug. The wait's frames and the hitch rows come from traces.

**Tap points** (checked against a `devicectl` screenshot and `a@`'s frames): right edge (375, 422); the word "Sherlock" in the edge zone at (335, 243), for the double tap; the word "deep" in the centre at (180, 287), for the long press. The edge zones are 78 pt wide (20 %), the same strips as the turn buttons (`turn-previous` 0–78, `turn-next` 312–390, y 91–810).

| Row | Reading | Budget |
|---|---|---|
| **Edge tap to turn**: release → the first frame with the strip moved (3 launches, 2 taps each) | **511.4 / 515.2 / 518.3 / 511.4 / 528.4 / 521.6 ms** to the view run that starts the slide, then ≤ 8.3 ms to present. In the traces (60 taps): **517.3–544.9 ms** to the first presented slide frame | 0.5 s + two frames = **516.7 ms** (decided in [#241](https://github.com/dimaportenko/ook/issues/241), signed off in [#216](https://github.com/dimaportenko/ook/issues/216): the wake is anchored to the frame clock of the poll that heard the release, 1.3–5.8 ms after touch-up, so even an on-time wake lands at about 510–514 ms). **Over, pending [rune#6966](https://github.com/anomalyco/rune/issues/6966)** (fixed at Rune `c329937`; re-measured in "Slice 11. Rune bump to `c329937`" below: every view run within, 57 of 60 presents within). The budget ends at the first frame with the strip moved, so it is read at the present, not at the view run. Three of the six view runs (511.4, 511.4, 515.2 ms) are within 516.7 ms, but only before the present step of up to 8.3 ms, which can take them to 519.7. The other three (518.3–528.4) are over by up to 11.7 ms before it. Every presented frame in the traces (517.3–544.9 ms) is over, by 0.6–28.2 ms. Under the old 508.3 ms (interval + one frame) the row was over by 3–37 ms. |
| … sub-spans | the release reaches the arbiter 1.3–5.8 ms after the touch-up (`Up -> WakeAt`). **The held turn fires 507.6–524.9 ms after that**: the wake lands 7.6–24.9 ms past its 0.5 s deadline. The accept follows the fire by 0.2–0.3 ms, and the slide starts 0.1–0.2 ms after the accept | record |
| … 0 frames drawn during the wait (3 Animation Hitches + Points of Interest traces, 20 edge taps 1 s apart each) | **no poll in the wait** in any probe run: `polls_while_held` is 2, the release's own frame and the one that fires. Presents: 1–5 frames in the 40 ms after the release (the release's own frame, which the control trace shows too, about 9 ms after it, plus the previous turn's raster landings and last slide frames still being presented: the later taps' extra frames), then **0 frames from 40 ms to 500 ms in 59 of 60 waits** (one frame in one wait in the third trace). A control trace of 10 no-op centre taps (no wait) presents exactly one frame at the touch-down and one 9 ms after the release. The first edge tap of a trace, with no turn before it, does the same. The extra frames in later taps come 40–110 ms after the touch-down, from the previous turn's aftermath | 0 frames: **pass, one exception** (read as no frame drawn for the wait itself; the one frame in one wait of the third trace is the exception) |
| … frames stop after the accept | last main-thread wakeup **560–577 ms** after the accept (6 taps). Each turn's slide presents 45–57 frames over 361–493 ms | ≤ ~800 ms: **pass** |
| … frames at rest after the turn | 0 wakeups after the last one above, to the end of each 16 s window (6 windows) | 0 / 0: **pass** |
| **Double tap** (on "Sherlock", in the edge zone): the second release → the frame drawing the word's highlight (4 runs; run 4 on a fresh library) | **6.1 / 7.8 / 6.9 / 2.9 ms**, in the second release's own frame (Rune's selection change is heard there), then ≤ 8.3 ms to present. **0 turns** in every run: the second `Up` drops the held turn. Rune shows the edit menu too (the menu is built 7.3–15.1 ms after the release) | record; flag > 100 ms: **not flagged** |
| Frames at rest after the double tap (the word selected, its edit menu shown) | the input's wakeups end about 1.24 s after the first tap. Then, in runs 1, 2 and 4, **one burst of 2–3 wakeups at 10.31–10.33 s** (the reclaim), then 0. Run 3 instead had a burst of about 130 wakeups from 9.57 to ~9.94 s, with no Ook probe line in it. Not explained; it didn't repeat in run 4 | 0 / 0 apart from one reclaim: **pass** (run 3's burst noted) |
| Frames at rest with a selection, its handles and the edit menu shown (long press 700 ms on "deep"; Rune selects at about 530 ms) | wakeups end about 1.5 s after the touch-down. Then one reclaim pair at 10.58–10.61 s, then 0 (3 runs) | 0 / 0 apart from one reclaim: **pass** |
| … the selection kept after the menu is dismissed (`x@`, `UIEditMenuInteraction.dismissMenu()`, no touch on the page) | the selection stays (no selection change heard). Wakeups end 988–999 ms after the dismissal, then 0 to 16 s (3 runs) | 0 / 0: **pass** |
| **VoiceOver turn: "accessibility host on, VoiceOver off"**, which approximates VoiceOver's tree cost, not VoiceOver itself. An `a@` at 4 s turns Rune's iOS accessibility host on (Traps). Then `n@` posts a paragraph's "Next page" (3 runs), and 17 s later `b@1` activates the turn button (3 runs) | the app takes the action in the next frame: **1.0–8.9 ms** after the post. The turn is accepted, the slide starts and "Page n of 45" is announced in that same view run (+0.3–0.4 ms), then ≤ 8.3 ms to present. Counted as the edge-tap row is (to the view run, then the present), the worst case is 8.9 + 0.4 + 8.3 = **17.6 ms against 2 frames = 16.7 ms at 120 Hz**; the median run (5 ms + 8.3) is within it | 2 frames: **pass on the median, worst case 0.9 ms over** (host on, VoiceOver off; not measured with real VoiceOver) |
| … frames at rest after it | wakeups end 576–593 ms after the action, then 0 to 16 s (6 windows) | 0 / 0: **pass** (host on, VoiceOver off; the cursor on a paragraph wasn't real VoiceOver's) |
| **Hitches, 20 tap turns 1 s apart on pg1661 sp 3**, "VoiceOver" off (3 Animation Hitches traces) | **0 hitches** in each (hitch time ratio 0). Ook presented 1124 / 1142 / 1135 frames over 30 s; 45–57 a turn | record |
| … **"accessibility host on, VoiceOver off"** (`a@` at 3.5 s; 3 traces) | **0 hitches** in each (ratio 0). 1138 / 1133 / 1125 frames; 42–55 a turn | flag > 2× VoiceOver-off or over slice 5: **not flagged** (host on, VoiceOver off; not measured with real VoiceOver) |
| Memory, pg1661 sp 3 open (`m@` at 8 s; a warning at 9 s; `m@` at 11 s), for #6768's byte-bounded layout pool | 174.6 / 174.8 / 162.5 MB, **148.1–152.3 after a warning**. Drawables (tag 88) 35.3, Metal (tag 100) 39.9–40.8 → 35.9–36.8 | record (slice 8: 150.6–165.7, 143.6–152.4 after a warning) |

**The wait, and why the turn is late.** The arbiter holds an edge tap's turn for Rune's double-press interval and asks Rune for a wake at the release's frame clock + 0.5 s. For a wake more than 2/60 s away, Rune's iOS host pauses its `CADisplayLink` and sets a one-shot timer. When the timer fires, it restarts the link, and the app polls on the link's first tick. Rune's own comment on the threshold says that tick comes "a refresh or two late" (`platform/ios/machine.rs`, `KEEP_LINK_WAKE_THRESHOLD_SECS`). The run-loop counter shows the timer waking the main thread 504–520 ms after the release, and the turn firing on the next tick. That lateness (7.6–24.9 ms), with the release's own frame and the present, is what puts the tail over the 516.7 ms budget. The wait itself costs nothing: no poll and no drawn frame between the release's frame and the fire. A pair of wakeups about 500 ms after the touch-down is Rune's long-press timer (no poll, no frame). The lateness is Rune's, posted as [rune#6966](https://github.com/anomalyco/rune/issues/6966); Ook adds no workaround (#241). Re-measured at Rune `c329937`, which fixes rune#6966: see "Slice 11. Rune bump to `c329937`" below.

**Not measured:**
- **Real VoiceOver on the device.** The VoiceOver-turn and hitches rows were taken with Rune's accessibility host forced on and VoiceOver off, which approximates the tree's cost but not VoiceOver's own work (speech, its cursor, its gestures). Their budgets stay **"not measured with real VoiceOver"**. The walk (#224) checks them by ear and by eye, along with the announcement heard.
- A real finger: synthetic taps skip UIKit's gesture handling. The double tap and the long press go straight into Rune's touch machine.
- Dragging a handle to the page edge: the walk (#224).

**Traces.** Seven traces: 6 Animation Hitches + Points of Interest at 30 s (194–211 MB each on the Mac) and one 18 s control (74 MB). One at a time, each deleted after export.

### Simulator: VoiceOver behaviour (not timing)

`Ook iPhone 16 Pro`, iOS 27.2, a Debug build of `3bb9d36` with #229's throwaway walk hooks: a loose book with no data folder, a Swift probe that runs a custom action or `accessibilityActivate()` by label and then counts main-thread wakeups for 16 s, and a `DYLD_INSERT_LIBRARIES` interposer that logs every `UIAccessibilityPostNotification` with a timestamp. The simulator's existing dev library wasn't touched, and the simulator was left on a clean build of `3bb9d36`. **Simulator timings are not a budget reading.**

| Check (3 runs) | Result |
|---|---|
| A paragraph's "Next page" custom action (pg1661 sp 3, page 1) | turns once, to "Page 2 of 42". Announced, with `LayoutChanged` naming the new page's first paragraph ("“Try the settee,” said Holmes…"). **Pass** |
| The "Next page" turn button | turns once, to "Page 3 of 42", with `LayoutChanged` naming that page's first paragraph. **Pass** |
| Link activation: noteref "1" (`links.epub` ch. I) | jumps to the endnotes; announced "Endnotes, page 1 of 2". **Pass.** Its `LayoutChanged` names no element: on iOS the note's paragraph, which holds the "↩︎" link, is replaced by its link in Rune's tree (#220's Rune draft, unchanged), so there's no paragraph element to move to. Where VoiceOver lands after a footnote jump is a by-ear item in #224 |
| Main-thread wakeups at rest over 16 s after each action | the action's wakeups end about 0.6 s after it. Then 0 in 5 of 9 windows. The other 4 had late wakeups, not explained: 5 at 7.0–7.2 s; 1 at 10.9 s; 2 at 12.3 s; and in one window 25 from 5.7 to 13.4 s. On the phone every such window read 0 (above), so this is recorded, not flagged |
| Simulator, not a budget reading: action → announcement | 9–30 ms (turns), 49–74 ms (the footnote jump) |

### macOS

- **Machine:** Apple M1 Pro, macOS 26.6.2.
- **Build:** `main` @ `3bb9d36` in a clean worktree: release for `just perf`, debug for `--snap`. `just corpus` ran at `407f4ae`, #240's parent (it ran before #240 merged); #240 touches neither `ook-layout` nor the corpus code. Load average 3–17.
- **Rune pin:** `54226f6`.

`just perf`, three runs:

| Measurement | Value | Slice 8 | Budget |
|---|---|---|---|
| `a11y_tree_after_turn`, pg1661 sp 3 page 1 (38 nodes), paragraph actions on (new) | median **100.5 / 98.3 / 107.5 µs**, max 137–246 µs | — | flag > 4 ms: **not flagged** |
| … paragraph actions off | median 90.4 / 92.8 / 98.6 µs | — | — |
| `a11y_tree_after_turn`, Eliot `poetry.xhtml` page 10 (53 nodes), on (new) | median **65.4 / 66.1 / 65.4 µs**, max 84–88 µs | — | **not flagged** |
| … off | median 56.2 / 55.1 / 53.5 µs | — | — |
| Red-Headed League, layout first run / next runs | 31.0 / 20.3 / 20.7 ms; 17.6–19.5 ms | 35.8 / 19.0 / 19.9; 17.8–24.4 ms | 200 ms |
| The Time Machine ch. 5, layout first run / next runs | 27.2 / 17.8 / 17.5 ms; 14.7–17.0 ms | 30.7 / 16.1 / 16.3; 14.9–22.1 ms | 200 ms |
| Raster per page @2x, Red-Headed League | median 9.6 ms | 9.6 ms | — |
| Restyle saving: Time Machine / pg1661 sp 3 | 19 / 18 / 17 % and 10 / 9 / 10 % | 17–18 % and 10 % | — |
| `settings_save_timing` (500 saves) | p99 26 / 28 / 28 µs | 30–115 µs | — |
| `theme_change_timing`, → Night / → Sepia | 5.3–9.0 / 5.5–7.0 ms | 5.6–6.7 / 5.5–6.0 ms | — |
| `typography_change_timing`, up / down | 35.4–42.9 / 36.0–43.1 ms | 34.0–46.4 / 34.7–40.0 ms | — |
| `first_open_pg1661_spine_3` | 46.1–60.4 ms | 45.8–51.4 ms | 300 ms |
| `first_open_pg1661_spine_3_humanist_150` | 44.7–59.1 ms | 44.1–49.9 ms | 300 ms |
| `first_open_eliot_poetry_humanist_150` | 73.7–98.6 ms | 72.5–86.2 ms | 300 ms |
| `first_open_pgimg_1342_illustration` / `_fresh` | 71.0–89.3 / 91.4–101.7 ms | 70.0–78.5 / 88.8–96.8 ms | 300 ms |
| `first_open_wasteland_otf_obf` | 25.2–37.8 ms | 25.2–28.2 ms | 300 ms |

Everything is within budget and within a few ms of slice 8; the first runs are slower, as before. The accessibility tree after a turn costs about a tenth of a millisecond, 2.5 % of the 4 ms flag. The paragraphs' turn actions add 5–15 %.

**Frames at rest, headless** (`--snap OUT --scene book --script S --at T --settle`, pg1661 sp 3 at 900 × 1100, the same script snapped at 4 s and at 19 s). The animating-frame count is the same at both times, so 0 frames over the last 15 s:

| Scene | Animating frames (at 4 s / at 19 s) | Checked |
|---|---|---|
| A drag selection (two paragraphs) | 0 / 0 | the highlight in the snap |
| After a double-click on a word | 0 / 0 | the word ("a") highlighted |
| The selection menu open (a double-click, then a right-click) | 0 / 0 | the tree holds the menu: Copy, Look Up, Search Web |
| After an edge click's turn (click at x 880) | 30 / 30 (the slide) | "Page 2 of 18" |
| After an assistive turn | no `--script` event exists for an accessibility action, so the headless tests stand in: the 14 `not_animating_*` tests pass, `not_animating_after_assistive_turn` and `not_animating_while_a_tap_waits` among them | — |

`just corpus` (at `407f4ae`): 0 failures, no panics, and the missing-glyph baseline holds. The same two Standard Ebooks titles are missing as in every run.

```text
corpus covers: 69 books, 6 without a cover, 126 decodes, 0 errors, 0 panics or oversize, the slowest 88.3 ms, in 4.0 s
missing glyphs: 5508780 placeholders for 2368 code points in 15 of 69 books
corpus kept blocks (#204): the largest window of three is 8.77 MB: idpf-epub30-spec spine 4–6
corpus: 69 books, 4755 content documents (0 skipped) at 2 viewports in 83.0 s on 10 threads: 0 failures
```

**The real-window checks: not run (needs a real window).** #216 asks for two `--window-script` checks: a double-click selects a word and ⌘C copies it (read with `pbpaste`), and an edge click turns after the wait. `--window-script` always opens a real window on the Mac's desktop (`running-the-app.md`), and real windows were off for this round, as in slices 7 and 8. The same behaviour is covered headless above and by the named tests (`double_click_selects_word`, `copy_of_hyphenated_word_is_whole`, `double_tap_defers_single_tap`). The real-window pass is #224's macOS steps 1 and 2.

### The walk's setup

- **The phone:** the probe libraries (`com.dimaportenko.ook.dev/probe`: #207's and this round's) were removed with an `OOK_PROBE_CLEAN` launch. Then a clean **Debug** build of `3bb9d36` was installed over the app. It prints `ook: 3bb9d36` (no `-dirty`), and Ook was left not running.
  - **The dev library** already held four of the walk's books from slices 6 and 7. `fixtures/images.epub` was added through a probe launch with `OOK_PROBE_IMPORT` (`import start 1`).
  - **Its settings row** was Sepia, 150 %, line height 1.50. A probe launch with the new `OOK_PROBE_DEFAULT_SETTINGS` saved the defaults through the app (Day, Publisher, 100 %, 1.40, 1.00, 70). No database was copied over the dev library's.
  - `com.dimaportenko.ook/`, the user's real library, wasn't touched.
- **The Mac (`ook-walk-data`): not touched**, as #208 hasn't run yet. For #224 it needs `fixtures/images.epub` imported (the other four are books 11, 5, 12 and 16) and its settings reset to the defaults if #208 changed them.

## Slice 10. AI keys, models and prompt templates

Measured by an agent on 2026-12-14 for [#250](https://github.com/dimaportenko/ook/issues/250), against the budgets in [#244](https://github.com/dimaportenko/ook/issues/244) ("Budgets, each with its reading"). It's also rule 13's device re-measure after the Rune bump ([#245](https://github.com/dimaportenko/ook/issues/245), `54226f6` → `8aff10c`). All of it predates the user's walk ([#252](https://github.com/dimaportenko/ook/issues/252)). **One row is over: the app binary grew 671 KiB** against the spec's "it shouldn't grow" ([#274](https://github.com/dimaportenko/ook/issues/274)). Every timed row is within its budget. **The tree check found one gap:** on iOS a text field carries no text-field or secure role ([#275](https://github.com/dimaportenko/ook/issues/275), with a Rune draft, not posted). Only fake keys (`sk-test-0000`) were used. Each was forgotten in the same run, and none was printed or logged. The Mac's keychain wasn't touched.

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB and charging (the status bar's bolt). The user confirmed at least 5 GB free (noted on #250).
- **Builds:**
  - **Numbers:** Release, Xcode 27.2, built for `generic/platform=iOS`, a dev build (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE`). It's `main` @ `91908fa` (every slice-10 ticket merged: #245–#249 and #253) with `probe-rust.patch`, the iOS half of `probe-slice7.patch`, `probe-slice8.patch`, `probe-slice9.patch` and the new `docs/agents/probe-slice10.patch`. Its stamp is `e60ee04`, the probe's local commit. None of the probe is committed.
  - **First device check and the walk:** a clean Debug build of `91908fa`, signed with `-allowProvisioningUpdates DEVELOPMENT_TEAM=F2MP7G7FM5` (below).
- **Rune pin:** `8aff10c`.
- **Viewport:** portrait 390 × 844 pt at 3×.

**Signing and the first launch without #239's workaround.** The first device build carried #246's entitlements file. It signed with no error and no Xcode repair, since the team profile already allows `F2MP7G7FM5.*`. The signed app holds `keychain-access-groups = [F2MP7G7FM5.com.dimaportenko.ook]` (`codesign -d --entitlements -`). The Debug build launched with `ook: 91908fa` and no crash. The phone's crash logs held six `Ook-*.ips` before it (the latest 2026-12-13 15:26) and six after; none was new. That launch migrated the dev library from v2 to v3 (its 15 books kept, the three new tables there). The database was copied off first (Ook not running) to `dev-library-backup-v2/` in the agent's session scratchpad. It's a copy for this session only, not kept anywhere durable.

**Method.** Slice 9's: one-book probe libraries seeded on the Mac (pg1661, `fixtures/pg1661.epub`, at migration 3; one per run), a cold launch per run, and taps from the tap probe. What's new (`docs/agents/probe-slice10.patch`):

- **Typing without a finger.** The tap probe's `k@ms` calls `insertText:` on the first responder, which is Rune's hidden `RuneTextInput`, as the keyboard does. A tap on a field focuses it first. `K@ms` types the fake key in one call, like a paste. Each prints `key-event abs=`. The key never reaches UIKit's keyboard, so predictions and the secure keyboard stay in the walk.
- **The keychain is wrapped** in `ook-ios`: each call prints its account, `abs=` and its time on the worker, never a key. That counts launch's keychain calls.
- **The key rows** print the section opening, each status's first view run (`ai-view … None` is the blank first frame), the Save/Forget handler and the answer being taken (`key-answer`, the wake). **The templates** print each edit, the view run that first holds each new length (the keystroke's frame), and the row write alone (`tpl-save us=`).
- **"The first frame"** is the view run, then ≤ 8.3 ms to present, as before. For the keystroke, three Animation Hitches + Points of Interest traces also give Ook's presenting command buffer.
- **Frames at rest** are counted with `q@` (main-thread wakeups), slice 8's method, in windows of 16 s from the input. That's 10 s for the caret blink, which never rests.

**Tap points** (390 × 844 pt, from `devicectl` screenshots): Settings › **AI** (121, 158), below Reader theme (121, 113); in AI, the OpenAI key field (160, 218), its Save (344, 218), and with a key set, Forget (340, 218) (Save moves to (268, 218)); Gemini's field (160, 342) and Save (344, 342); Reset to default (311, 415); the global editor's last line (300, 594). In the panel: This book's Use global (287, 406) and the editor's last line (300, 602). A press to the right of the panel, (370, 300), is the scrim.

#### Keys

| Row (3 runs) | Reading | Budget |
|---|---|---|
| **Saving a key**: Save's release → the first view run showing *Key set* | **57.9 / 63.0 / 58.2 ms**: keychain write on the worker 12.0 / 14.6 / 14.7 ms; then the wake (write done → `poll` takes the answer) 44.7 / 47.8 / 42.4 ms; then the view run 0.1–0.3 ms. Present ≤ 8.3 ms later | < 250 ms: **pass** |
| … **Forget** → *Not set* | **57.1 / 10.0 / 9.8 ms**: the keychain delete 55.6 / 4.4 / 4.9 ms, the wake 0.3 / 4.6 / 3.5 ms | < 250 ms: **pass** |
| **The key status**: the section's first frame → the first frame showing the status | **24.0 / 24.0 / 24.0 ms**. The read alone (both rows' reads run in parallel): **2.9 / 3.1 / 2.9 ms**. The wake after it: 21.3–21.4 ms | < 250 ms: **pass** |
| … the section's first frame isn't held back | the blank first frame is drawn 1.6 / 9.3 / 2.6 ms after the AI row's release, **before the read returns** (by 2.5 / 2.6 / 2.4 ms), so the status is blank, never a wrong *Not set* | **pass** |

The keychain calls are a few ms; the time to *Key set* is the wake. After Save the answer waits 42–48 ms to be taken, against 0.3–4.6 ms after Forget. Save also lets go of the key field, so the iPhone's keyboard goes down meanwhile. Nothing else differs between the two, but the cause isn't confirmed. The status's 21 ms wake is just as steady. Neither is near a budget, and neither was investigated.

#### Templates

| Row | Reading | Budget |
|---|---|---|
| **A template keystroke**, the global editor (Settings › AI; 3 runs × 100 keys 700 ms apart): `insertText:` → the view run drawing the character | median **4.4 / 5.9 / 3.4 ms**, p95 5.9 / 8.3 / 5.9, max 12.8 / 8.5 / 6.2. Then ≤ 8.3 ms to present | record; flag > 2 frames (16.7 ms): not flagged by Ook's own measure; the system's frame lifetime reaches 46 ms (median 29.6) |
| … the book's editor (the panel; 3 runs × 30 keys) | median **5.7 / 6.9 / 9.4 ms**, max 6.5 / 7.6 / 10.0. Each run sits at its own offset from the display link | record; flag > 2 frames: not flagged by Ook's own measure; the system's frame lifetime reaches 46 ms (median 29.6) |
| … Ook's presenting command buffer (Animation Hitches + Points of Interest: the global editor 20 and 15 keys, the panel 20) | **12.7–15.5 ms** (median 14.1), **7.9–11.3 ms** (median 10.3) and **10.3–12.4 ms** (median 11.7) after the key's signpost. Within 2 frames for all 55 | **not flagged by Ook's own measure; the system's frame lifetime reaches 46 ms (median 29.6)** |
| **The template save**: the row write (`Library::save_prompt_template`), 3 runs × 100 debounced saves in the global editor | median 562 / 579 / 605 µs, p95 634 / 662 / 690, **p99 668 / 677 / 720 µs**. The first save of each run is the slowest, 2.47 / 1.81 / 2.61 ms (the global row's first write after the open); the other 99 are all under 0.8 ms | p99 < 2 ms: **pass (p99); first save 1.8–2.6 ms** |
| … the book's editor, 3 runs × 30 saves | median 697 / 725 / 714 µs, max 2.29 / 0.84 / 0.91 ms (2.29 is run 1's first save) | p99 < 2 ms: **pass** (30 saves, so their p99 is their max; the 100-save reading is the global editor's) |

**The present, measured another way.** The Animation Hitches trace's frame lifetimes are the system's, compositor included. A key's frame leaves the screen pipeline 25–46 ms after the key (median 29.6 ms, 15 keys). That's not Ook's alone, and earlier slices read the first frame at Ook's own command buffer, as above.

**A hitch when an editor takes focus.** Each keystroke trace shows one hitch, "Potentially expensive app update(s)", of **91.7 ms** (the global editor) and **100.0 ms** (the panel's), 116–131 ms after the tap that focuses the editor, as the keyboard rises. No other hitch shows (an 8.3 ms one in the panel's trace, and the launch's). No row budgets focusing a field, and the cause wasn't isolated. The candidates are UIKit's keyboard setup in the app's process, Rune's text input becoming first responder, and the keyboard-inset relayout. The walk (#252, steps 8, 10 and 11) judges the keyboard rising by finger.

#### Frames

| Row (3 runs; `q@` windows from the input) | Reading | Budget |
|---|---|---|
| Settings › AI, no field focused (from the AI row's tap, status read included) | last wakeup **514.5 / 514.5 / 524.2 ms**, then 0 to 16 s | 0 / 0: **pass** |
| … after a Save has landed (from Save's tap: the keyboard goes down) | last **610.2 / 609.4 / 602.6 ms**, then 0 | 0 / 0: **pass** |
| … after Forget | last **219.7 / 168.9 / 179.0 ms**, then 0 | 0 / 0: **pass** |
| The global editor focused, after its debounced save (the keyboard up, 10 s) | **only the caret's blink**: a burst of 11–14 wakeups over 77–93 ms every 500 ms, 246 / 247 / 254 in 10 s, nothing between. In the trace the blink presents **1 frame per 500 ms (2 frames/s)**; its other wakeups don't draw | record; flag anything besides the blink: **not flagged** |
| … then a tap outside the editor (it blurs; the keyboard goes down) | last **1015.9 / 1019.3 / 1024.8 ms**, then 0 to 16 s | 0 / 0: **pass** |
| The panel open with its This book group, no field focused | last **579.5 / 589.0 / 583.4 ms**, then 0 | 0 / 0: **pass** (slice 8: 564.5–580.4) |
| … its editor focused, after a debounced save | the blink only, as above (261 / 252 / 250 in 10 s; 2 presented frames/s in the trace) | **not flagged** |
| … then a press on the scrim (the panel closes, the edit saved, the keyboard down) | last **1024.9 / 1034.4 / 1029.4 ms**, then 0. **No turn** in any run | 0 / 0: **pass** |
| **Rule 13 after the bump** (`8aff10c`): a still page, from the cover tap that opens pg1661 sp 3 | last **510.9 / 524.2 / 523.6 ms**, then 0 | 0 / 0: **pass** |
| … after an edge tap's turn (375, 422) | last **1182.3 / 1171.7 / 1194.3 ms** (the 0.5 s wait, then the slide), then 0 | 0 / 0: **pass** |
| … the library (after Close) | last **183.6 / 189.7 / 179.0 ms**, then 0 | 0 / 0: **pass** |
| … the panel | the row above: 0 after 579–589 ms | 0 / 0: **pass** |
| … the Settings screen (the list) | last **168.9 / 158.2 / 164.2 ms**, then 0 | 0 / 0: **pass** (slice 8: 157.3–167.5) |

No window showed slice 9's post-idle burst near 10 s (anomalyco/rune#6695). A 16 s window would have caught it.

#### Launch and size

| Row | Reading | Budget |
|---|---|---|
| **Cold launch** (App Launch traces: process start → Foreground-Active, a one-book probe library, the probe inert) | **111.2 / 110.7 / 111.3 ms**. `sceneWillConnectTo` 41.6 / 40.1 / 40.9 ms; system interface init 23.0 / 24.7 / 21.0; initial frame rendering 3.7–3.8 | < 1 s: **pass** (slice 8 after: 114.8–125.6 ms) |
| **Keychain calls at launch** | **0** in three `--console` launches to the library, and 0 in the three rule-13 runs, which open a book, the panel, the library and the Settings screen. The first calls come when Settings › AI opens: one read per provider | 0: **pass** |
| **The app binary** (clean Release builds, no probe) | `d22a149` (before the slice) 58,326,000 B → `97b3eb4` (the Rune bump) 58,580,544 B (**+248.6 KiB**) → `1db6f54` (keys, templates, the panel) 58,945,232 B (**+356.1 KiB**) → `91908fa` (`ook-ai`'s notices, Gemini; dominated by the notices, +69,477 B) 59,013,152 B (**+66.3 KiB**). The slice: **+687,152 B (+671.0 KiB, +1.18 %)**. The `.app`: 58,468 → 59,208 KB | "shouldn't grow": **over**, and the verdict follows #274's decision ([#274](https://github.com/dimaportenko/ook/issues/274)) |

**What grew.** `ook-ai` isn't linked, as the spec assumed. In the `91908fa` binary "reqwest" and "rustls" appear only as lines of the notices text, and at `1db6f54` not at all. `__TEXT,__text` (code) grew 409,780 B and the first `__TEXT,__const` 91,168 B. The notices' share: `crates/ook-ui/NOTICES.txt` went from 366,290 to 435,767 B (+69,477 B) in #247, compiled in with `include_str!`. #260 hadn't landed, so it's in the size, and it dominates the `1db6f54` → `91908fa` step (+67,920 B, Gemini's code included: the notices alone, +69,477 B, are more than the step). The rest is Rune's bump and the slice's own code. #274 asks the user to accept them or say what to shrink.

**After #260** (the notices list only the apps' shipped crates). Measured on `main` `23a6040` (slice 11 merged, so `ook-ai` and reqwest are linked and keep their notices) against the same tree with #260's `NOTICES.txt`; only the notices differ between the two builds, and `__TEXT,__text` is byte-for-byte the same size. `NOTICES.txt`: 422,198 → 297,319 B (**−124,879 B**), 475 → 264 crates (nothing added). The iOS app's `Ook` binary (Release, `generic/platform=iOS`, `CODE_SIGNING_ALLOWED=NO`, so a few KB under the signed readings above): 62,807,392 → 62,676,320 B (**−131,072 B, −128.0 KiB**; the first `__TEXT,__const` −122,880 B). The macOS `ook-macos` binary (`cargo build --release -p ook-macos`): 67,754,976 → 67,622,880 B (**−132,096 B, −129.0 KiB**). That's more than #250's +69,477 B: the cut is every entry for a crate no app ships (Linux, Windows, Android and wasm crates, dev and build dependencies), while reqwest, rustls and the rest of `ook-ai`'s closure keep theirs, since slice 11 links them.

**Traces.** Three App Launch traces (25, 31 and 36 MB on the Mac) and three Animation Hitches + Points of Interest traces (97, 113 and 83 MB). One at a time, each deleted after export.

### Accessibility: the iOS tree

#244 asked for the tree in the simulator, since the user won't turn VoiceOver on on the phone. It was also read on the phone with Rune's accessibility host forced on. Both come from the tap probe's `a@` (RuneView's `accessibilityElements`; label, value, hint, traits). Traits: 1 button, 257 button + not enabled (VoiceOver's "dimmed"), 64 static text, 65536 header.

- **Simulator:** `Ook iPhone 16 Pro`, iOS 27.2, a signed Debug build of the probe tree (`91908fa` + the patches), on a probe library in its container. The simulator was shut down afterwards.
- **Phone:** the Release probe build, "accessibility host on, VoiceOver off".

| Check | Result (simulator and phone alike) |
|---|---|
| The key field: label, status, no value | label **"OpenAI API key"** ("Gemini API key"); the status in the hint: "Not set. Paste your key", then "Key set. Replace key"; **no value**, also with `sk-test-0000` typed and not yet saved. The status is its own element too ("Not set" / "Key set", static text). **Pass** |
| … a secure text field | **traits 0**: no text-field role, nothing secure. Rune's iOS bridge gives every text input `UIAccessibilityTraitNone` (`uikit_traits`, `a11y/ios.rs` at `8aff10c`). Whether VoiceOver still announces "text field" wasn't heard. **Gap: [#275](https://github.com/dimaportenko/ook/issues/275)**, with a Rune draft (searched first, not posted) |
| Each editor: label and status | "Global prompt template", hint "Default" → "Custom"; "Book prompt template", hint "Following global" → "Custom template". The value is the text. The status rows are their own elements. The hint lines are labels. **Pass** (role as above) |
| Every button labelled; disabled reads as dimmed | Back to settings, Save, Forget, Reset to default, Use global; the panel's steppers and pickers as in slice 8. Save while the field is empty, Save once a key is set, Reset to default while *Default* and Use global while *Following global* all have 257 (not enabled). Save turns to 1 with a key typed, and Forget is 1 (enabled while no call is in flight). Reset to default and Use global once custom weren't read: with the keyboard up their rows were scrolled out of the list (below). **Pass** for what was read |
| Order | the AI heading, then OpenAI (heading, status, field, Save/Forget, note), Gemini (heading, status, field, Save), Prompt template (heading, status, Reset to default, editor, hint). This book: heading, status, Use global, editor, hint, after Line length. **Pass** |

With the keyboard up in the panel, the editor scrolls into view and the elements scrolled out (the This book status and Use global) leave the list. In the simulator the page's paragraphs stay in the list while the panel is open (slice 8's behaviour, outside this slice).

**The simulator keychain round trip (#244's by-hand split):** with the fake key typed, Save → *Key set* (the write took 3.5 ms in the simulator). Then a cold relaunch → AI reads *Key set*, and Forget → *Not set*. No key text appears anywhere in the run's output (`grep sk-test`: 0). **Pass.** `live_keychain_round_trip` on the Mac wasn't re-run: this round doesn't touch the Mac's keychain. #257 ran it against a throwaway service.

### macOS

No device-style rows for the Mac in #244, and no new `just perf` rows. `--snap` frame stats for the walk's PNGs (a clean debug build of `91908fa`): `at-rest frames 0` for `settings-ai` at 900 × 700 and 390 × 844, and for `library-book-panel` under Day, Sepia, Night and with a custom book template. `just perf` and `just corpus` weren't run: slice 10 touches neither layout nor rasterizing.

### The walk's setup

- **The phone:**
  - The probe libraries (`com.dimaportenko.ook.dev/probe`) were removed with an `OOK_PROBE_CLEAN` launch.
  - A clean **Debug** build of `91908fa` was installed over the app. It prints `ook: 91908fa` (no `-dirty`), and Ook was left not running. Nothing was uninstalled.
  - Both key rows read *Not set*: every fake key was forgotten in its run.
  - **The dev library** is at v3 and holds the walk's two books already, pg1661 (two copies) and *The Time Machine*, so nothing was imported. Its settings row was Sepia, 150 %, line height 1.50. A probe launch with `OOK_PROBE_DEFAULT_SETTINGS` saved the defaults through the app (Day, Publisher, 100 %, 1.40, 1.00, 70). No book has its own template.
  - `com.dimaportenko.ook/`, the user's real library, wasn't touched (its files are still dated 2026-12-09).
- **The Mac (`ook-walk-data`): not touched.** It's at v2. It holds `The Adventures of Sherlock Holmes` (books 1 and 11) and *The Time Machine* (book 4), with its settings at the defaults. For #252 it needs:
  - the first open by the walk's build (`just walk 91908fa --library`), which migrates it to v3;
  - then one book's own template, so the walk sees both states. Either the panel (open *The Time Machine*, Aa, type in This book), or with no `ook-macos` running, `sqlite3 ../ook-walk-data/library.sqlite3 "INSERT INTO book_prompt_templates (book_id, template) VALUES (4, 'Explain {selection} from {title} in plain English.')"`.
- **Snaps** (`assets/issue-250`, at `91908fa`): [Settings › AI, wide](https://github.com/dimaportenko/ook/blob/assets/issue-250/settings-ai-wide.png), [narrow](https://github.com/dimaportenko/ook/blob/assets/issue-250/settings-ai-narrow.png); the panel under [Day](https://github.com/dimaportenko/ook/blob/assets/issue-250/panel-day.png), [Sepia](https://github.com/dimaportenko/ook/blob/assets/issue-250/panel-sepia.png), [Night](https://github.com/dimaportenko/ook/blob/assets/issue-250/panel-night.png), and [with a custom book template](https://github.com/dimaportenko/ook/blob/assets/issue-250/panel-custom.png).

**Not measured:**
- Real VoiceOver on the phone (#243). The tree rows are labelled with how they were read.
- A real finger, the secure keyboard, predictions, CJK input and dictation: `insertText:` skips the keyboard. These are #252's steps 8–11.
- The Mac's keychain and its prompt: #252 steps 2–4.

## Slice 11. Rune bump to `c329937`: #241's edge tap re-measured (#265)

Measured by an agent on 2026-12-14 for [#265](https://github.com/dimaportenko/ook/issues/265). The bump brings anomalyco/rune#6972, the fix for [rune#6966](https://github.com/anomalyco/rune/issues/6966). A rested `Tx::wake_at` more than two refreshes away now fires from a strict, zero-leeway GCD timer and draws at once, without waiting for a restarted `CADisplayLink`. **The late wake is fixed.** Every probe tap's wake now lands 0.10–0.28 ms after its deadline, against 7.6–24.9 ms in slice 9. **Not every presented frame is within budget:** 57 of the traces' 60 first slide frames are within 516.7 ms, and 3 are over, by 0.06, 0.59 and 5.65 ms (against 516.667 ms). Each of those three follows an on-time view run, so the lateness is in the present step.

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, on USB. The user confirmed at least 5 GB free (for #250, the same day).
- **Build:** Release, Xcode 27.2, a dev build with the tap probe (`OOK_PROBE`). It is #281's head `948494a` with `probe-rust.patch`, the iOS half of `probe-slice7.patch`, `probe-slice8.patch` (applied `-3`, with the four conflicts resolved as `probe-slice10.patch`'s header says, plus `book.rs`'s `Opened { …, byline }` and `ook-ui`'s `testing` feature with `ook-ai/testing`) and `probe-slice9.patch` (`patch -p1 -F3`). The stamp is `6a45f9e`, a local commit of that tree that was never pushed.
- **Rune pin:** `c329937` (slice 9's reading was at `54226f6`).

**Method.** As slice 9's: one-book libraries (pg1661 with a stored position at spine 3), a cover tap at 1.5 s, and the right edge at (375, 422).
- The probe runs (`--console`, `abs=` clock) use 3 launches with 2 taps each, 5 s apart, and a `q@` window of 4.5 s from each tap. A fourth launch takes 20 taps 1 s apart, the traces' plan.
- The traces are 3 Animation Hitches + Points of Interest traces of 30 s, each with 20 edge taps 1 s apart.
- In the traces, the release is the tap's signpost (its touch-down) + 80 ms, as in slice 9. The trace has no poll clock, so the 60 trace presents are read from that instant, while the 26 probe taps use the hearing poll's own clock. The probe runs show the real hold is 80.2–86.1 ms, so the trace reading overstates each span by 0.2–6.1 ms.

| Row | Reading | Budget |
|---|---|---|
| **Edge tap to turn**: release → the first frame with the strip moved | **Probe, view runs:** the slide starts 501.9 / 507.7 / 506.0 / 506.8 / 501.9 / 502.5 ms after the release (3 launches × 2 taps), then ≤ 8.3 ms to present. The 20-tap launch: 501.0–508.3 ms. **Traces, presents (60 taps):** the first slide frame 505.4–522.3 ms. 57 are within; 3 are over: 516.73 (trace 3), 517.26 (trace 3) and 522.32 ms (trace 2), by 0.06 / 0.59 / 5.65 ms. Slice 9: 517.3–544.9 ms, all 60 over | 0.5 s + two frames = **516.7 ms** (#241). **Every view run is within. 57 of 60 presents are within, and 3 are over by 0.06–5.65 ms** (see below) |
| … the wake | the held turn fires **0.10–0.28 ms after its deadline** (26 taps), and its deadline is the hearing poll's clock + 500.0 ms. The release reaches the arbiter 0.4–8.2 ms after the touch-up. The accept follows the fire by 0.2–0.3 ms, and the slide starts 0.1–0.2 ms later | record (slice 9: 7.6–24.9 ms late) |
| … frames drawn during the wait | **0 presented frames from 40 to 500 ms after the release in all 60 taps** (slice 9: 59 of 60). `polls_while_held` is 2 in the 5 s-apart runs. In the 1 s-apart run it is 2 or 3: the previous turn's aftermath polls once in the wait, without a frame | 0 frames: **pass** |
| … frames stop after the accept | the last main-thread wakeup is **551.9–576.9 ms after the accept** (6 windows; slice 9: 560–577 ms), then 0 to the end of each 4.5 s window. That is 1133.6–1164.4 ms after the touch-down, and the accept comes about 581.7–587.5 ms after it (80 ms hold + ~502 ms wait). No wakeup between the release's frame and the wake | ≤ ~800 ms (slice 9's budget): **pass** |
| **Cold launch** (App Launch traces: process start → Foreground - Active, a one-book probe library, the probe inert) | **the first launch after install: 555.9 ms**, of which `sceneWillConnectTo` is 440.5 ms. Then **110.3 / 102.1 / 106.2 ms**, with `sceneWillConnectTo` at 40.0 / 33.3 / 35.9 ms | < 1 s: **pass** (slice 10: 110.7–111.3 ms) |
| … the first library frame after a fresh install (a `--console` launch right after a second install of the same build) | the cover art lands **91.3 ms** after `app()`, and main-thread wakeups end 1.45 s after the view's load. There is no long blank screen on the phone. The simulator's first launch after install showed white for about 4 s (#281); a relaunch drew within 1 s | record |

**The three late presents.** Each follows an on-time wake: every probe tap fired 0.10–0.28 ms after its deadline, and no view run started the slide later than 508.3 ms after the release. In trace 2's 522.3 ms tap, the next frame came 5.5 ms after the first slide frame, not 8.3, so that first frame was held up between the view run and the present. The trace keeps no stderr, so which part was held up isn't known. The trace reads the release as touch-down + 80 ms, and the real hold ran 0.2–6.1 ms longer (80.2–86.1 ms), so all three **could be within** budget: the first two need only 0.06 and 0.59 ms of that. The 522.3 ms one needs 5.65 ms, which only the longest hold seen (86.1 ms) would give, and its next frame came 5.5 ms later (not 8.3), so I read it as a real late present, not method error. The budget stays at two frames: interval + one frame (508.3 ms) still can't be met, because the wake is anchored to the hearing poll's frame clock (#241, #242's review).

**The first launch after install.** Its 440 ms in `sceneWillConnectTo` happened once: the next three launches and a launch after a reinstall of the same build were fast. A likely cause is Rune's Metal pipeline cache, which `c329937` builds and persists (`MTLBinaryArchive`), or the system's first-launch work for a new binary. Neither was traced, and the old pin's first launch after install wasn't measured.

**Traces.** One App Launch trace (39 MB), three more App Launch traces and three Animation Hitches + Points of Interest traces (204–303 MB). One trace was on the Mac at a time, and each was deleted after export. One attempt was cut off while saving (3.7 GB, unreadable) and deleted. The phone often answered `xctrace` with "Timed out waiting for device to boot" right after a run; a `devicectl device info lockState` before the next record cleared it.

**The phone afterwards:** the probe libraries were removed with an `OOK_PROBE_CLEAN` launch. A clean Debug build of #281's head was installed over the app, and Ook was left not running (#281). `com.dimaportenko.ook/` (the user's library) wasn't touched.

## Slice 11. The chat (#271)

Measured by an agent on 2026-12-15 for [#271](https://github.com/dimaportenko/ook/issues/271), against the budgets in [#264](https://github.com/dimaportenko/ook/issues/264) ("Budgets, each with its reading"). Every reply came from a probe-only scripted provider replaying a recorded transcript at a fixed rate. No request went to a provider, no real key was used, and no run reached the phone's keychain: the probe's store is in memory with a made-up `sk-test`, and without it the probe refuses every keychain call.

**Over budget** (follow-ups filed):
- **frames while a fast reply streams:** ~105/s against ≤ 30 ([#289](https://github.com/dimaportenko/ook/issues/289));
- **a piece to the screen:** p95 ~48–50 ms against 41.7 ms at 120 Hz ([#290](https://github.com/dimaportenko/ook/issues/290));
- **the long Markdown reply's frame cost:** p95 11–13 ms against 8 ms ([#291](https://github.com/dimaportenko/ook/issues/291));
- **Ask AI to the panel:** borderline on 33 ms ([#292](https://github.com/dimaportenko/ook/issues/292));
- **the binary:** +3.62 MiB, of which +2.19 MiB is accepted ([#294](https://github.com/dimaportenko/ook/issues/294)), under #274's 1 MiB flag. It's within the spec's older 8 MB bar.
- **a composer keystroke:** about 14–20 ms end to end in 3 runs, over 2 frames (16.7 ms) in 2 of them ([#297](https://github.com/dimaportenko/ook/issues/297)).

**The simulator's tree** found a gap: a settled reply's text isn't in the iOS accessibility list ([#293](https://github.com/dimaportenko/ook/issues/293)).

**Gaps (not measured), with a follow-up ([#296](https://github.com/dimaportenko/ook/issues/296)):** power over 60 s, and the cold launch's time. The traces cost the phone far more space than expected ("The phone's storage", below), and the round stopped recording. Each is a gap against its budget row, not a pass.

### iPhone

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1, 120 Hz, on USB.
- **Builds:**
  - **Numbers:** Release, Xcode 27.3, a dev build (`OOK_DEV_BUILD=1`) with the tap probe (`OOK_PROBE`). It's `main` @ `0c3c4f5` (#265–#270, #259 and #260 merged) with #265's probe tree, `probe-slice10.patch` and the new `docs/agents/probe-slice11.patch`. Its stamp is `c295a7b`, a local commit never pushed.
  - **The walk:** a clean Debug build of `0c3c4f5`.
- **Rune pin:** `c329937`.
- **Viewport:** portrait, 390 × 844 pt at 3×.

**Method.**
- **Libraries:** one-book probe libraries (pg1661 at spine 3), a cold launch per run, taps from the tap probe.
- **The passage:** a 311-character selection made by `H@` (a long press on "deep", then the same finger dragged), the edit menu dismissed (`x@`), then Ask AI at (368, 69).
- **Replies:**
  - `md`: the long Markdown reply (`openai/markdown.sse`, re-cut into ~3,700 one-word pieces; a table and a code fence near its end);
  - `long`: the same words cycled into a 60 s reply;
  - `fail`: `md` with the connection dropped after 200 pieces.
- **Timings:**
  - The probe's `abs=` lines: the handler, each view run, the drain, the task's first poll.
  - "A frame" is a `poll`: Rune polls once a frame. Its cost is the main thread's CPU from one poll to the next (`CLOCK_THREAD_CPUTIME_ID`).
  - Presents come from Animation Hitches traces **attached** to a `--console` launch, with the console's `abs=` mapped onto the trace through one tap's signpost.
  - Rest windows are `q@`'s main-thread wakeups over 16 s (10 s for the caret).
  - A view run is followed by its present p50 8.2–9.1 ms, p95 11.2–12.7 ms later (four traces).

#### The chat's timings

| Row | Reading (three runs unless said) | Budget |
|---|---|---|
| **Ask AI to the panel**: release → the first frame showing the passage as a message | **Release → the view run that shows it: 16.4–25.9 ms** (6 runs), so a present at ~25–38 ms. Under a trace, the presents were **46.5–49.9 ms**. Sub-spans: release → handler 0.4–6.2 ms; the panel's first frame, still blank while the key check runs, comes 5.3–13.4 ms after the release (presented at 23.9–26.8 ms in the traces); the key check's answer → the passage, one more frame. No slide-in, so there's no slide length | 2 frames (33 ms): **borderline: in some runs, over in others** ([#292](https://github.com/dimaportenko/ook/issues/292)) |
| **Send to the runtime**, the first send of a launch: Send/Ask AI → the task's first poll on `ook-chat` | **0.58–1.76 ms** (9 runs). Building the runtime 0.37–0.93 ms. The key read runs inside the task, after this. The probe's in-memory read plus the script's build took 1.8–6.0 ms; the real keychain read was 2.9–3.1 ms in slice 10 | 50 ms: **pass** |
| … a later send | **0.15 / 0.15 / 0.30 ms** | 5 ms: **pass** |
| **A piece to the screen**, p95 at 200 pieces/s | **Piece → the view run that draws it: p95 39.7–41.0 ms**, max 49.7–72.5 (12 runs; 3,723 or 12,000 pieces each). Add the present (p50 8.5, p95 12.7), so **~48–50 ms**. Drains run at 25.1–25.8/s, not 30: half their frame-clock gaps are 33.3–35 ms and half 39.5–42 ms | 1/30 s + 1 frame = 41.7 ms at 120 Hz (50 ms at 60 Hz): **over at 120 Hz** ([#290](https://github.com/dimaportenko/ook/issues/290)) |
| … at 20 pieces/s | p95 **9.1–9.3 ms** to the view run; then the present (p50 4.0, p95 8.4) | record |
| **Frames while streaming**, 200 pieces/s | **Presents: 104.7–107.5/s** on average, **97–116 in every full 1 s window** (traces TA1–3 at 18.6 s and TB1 at 60 s; TB2/TB3 lost data mid-trace). **Polls: 115–117/s** in all 6 runs, every 1 s window (`chat-frames`). Only 25.1–25.8 frames/s draw new text; the rest cost ~0.8 ms of CPU each but present | ≤ 30 fps, average and every 1 s window: **over** ([#289](https://github.com/dimaportenko/ook/issues/289)) |
| … 20 pieces/s | **20 polls/s and 20 presents/s** in every window, one frame per piece (3 runs, plus one trace) | record (≤ 20 expected): **as expected** |
| **The frame's cost while streaming** the long Markdown reply: main-thread CPU per frame that draws | **p50 7.7–8.0 ms, p95 11.2–12.2 ms, max 15.0–16.5 ms**. On the 60 s reply: p95 12.4–13.4 ms, max 16.2–18.1. At 20 pieces/s: p95 10.4–10.6 ms. Flat over the reply's length. `chat::panel`'s own view build is 0.6–1.5 ms (p95 ≤ 2.2) | p95 ≤ 8 ms: **over** ([#291](https://github.com/dimaportenko/ook/issues/291)) |
| **A keystroke** in the composer, 40 messages above (3 runs × 30 keys, `insertText:`) | Start: the `insertText:` call (`key-event abs=`). **To the view run:** median **5.2 / 9.6 / 11.2 ms**, p95 6.0 / 10.5 / 12.7, max 7.7 / 10.7 / 20.9 (one key of 90); the panel's own view build is 2.5–3.6 ms of it. **To the present:** the one trace taken (TK1, a separate traced run with the same plan, 25 keys, mapped through the composer tap's signpost; its view-run median was 5.2 ms, like run 1's): median **10.1 ms**, p95 11.4, max 11.9. **End to end for runs 2 and 3**, adding the measured view run → present delay (p50 8.5, p95 12.7 ms): about **18 and 20 ms** at the median, ~23–25 at p95; run 1 about 14 ms | record; flag > 2 frames (16.7 ms at 120 Hz): **flagged**: runs 2 and 3 are over by this estimate (only the run-1-like phase has a trace). Not the streaming frame's cost (#291): the view build is small. [#297](https://github.com/dimaportenko/ook/issues/297) |
| **Scrolling a 40-message chat** (3 traces × 16 flings, 24 s each) | **0 hitches**, so the hitch time ratio is 0 ms/s. 2,155 / 2,169 / 2,171 presents; gaps between presents of 15–25 ms: 6 / 5 / 19; of 25–300 ms: 6 / 5 / 0 | flag over #147's page turns (0 hitches): **not flagged** |

**Why ~105 frames/s** ([#289](https://github.com/dimaportenko/ook/issues/289)): partly confirmed on the phone.
- At 200 pieces/s each drain sets the next as a keyed wake 1/30 s away; at 20/s each piece wakes the app. Rune's iOS host pauses its display link only for a wake more than 2/60 s away, and 1/30 s is 2/60 s.
- A probe override of the drain interval (`OOK_PROBE_DRAIN_MS`, 20 s at 200 pieces/s) gave 112 polls/s at 34 ms, 110–112 at 40 ms, then **18.6 at 60 ms, 12.2 at 100 ms and 7.3 at 200 ms**.
- So the keyed wake does keep the link running, but the cut-off is between 40 and 60 ms. Where Rune measures its 2/60 s from is unconfirmed.
- A headless test (virtual clock, no display link) or the simulator (timer ticks) can't show it: `wakes_coalesced_to_30hz` passes. (Note: that test was replaced by `streaming_lets_the_ios_display_link_rest` in #289; the reading above is unchanged.)
- **The cause, read from Rune's code at `c329937` (#289's PR):** the host measures the 2/60 s from the end of the frame (after the drain's view, layout and present: `embed_frame.rs`'s `wake_after_secs`), not from the poll's clock. A wake at the poll's clock + 1/30 s is always under 2/60 s by then, and a 40 ms one is too after a drain frame of more than 6.7 ms. #289's fix drained every 1/20 s, and #290's budget followed it (1/20 s + 1 frame).
- **Fixed upstream (#301):** anomalyco/rune#7951 (`dd9ea02`, rune#7932) measures the span on the frame's own clock and keeps the link only for a wake within `1.25 ×` the refresh period (~10.4 ms at 120 Hz, ~20.8 ms at 60 Hz). Ook moved to Rune `47afa67` and the drain went back to 1/30 s, and with it #290's budget: a piece to the present, p95 ≤ 1/30 s + 1 frame (41.7 ms at 120 Hz, 50 ms at 60 Hz), as the rows above were read. The device reading at the new pin is #302's.

#### Frames at rest

| Row (three runs; `q@` from the input) | Reading | Budget |
|---|---|---|
| The panel open, empty, composer unfocused (Ask AI with no selection) | last wakeup **576.7 / 569.6 / 578.3 ms**, then 0 to 16 s | 0 / 0: **pass** |
| After a reply settles | presents stop **16.5 / 19.7 / 17.7 ms** after the settle (traces). Wakeups go on for 85–100 ms with no present, then 0 | 0 / 0, frames stop within 2 frames: **pass** |
| After Stop (mid-reply) | last **168.7 / 156.0 / 162.4 ms**, then 0 | 0 / 0: **pass** |
| After an error (the connection dropped after 200 pieces) | last wakeup **75 / 77 / 76 ms** after the failed settle, then 0 | 0 / 0: **pass** |
| "Thinking…" while no piece comes (the first held 10 s) | the open's last wakeup ~575 ms after Ask AI, then **0 for ~8.9 s** until the first piece | 0 frames: **pass** |
| The composer focused, keyboard up (10 s) | **the caret blink only**: 2 wakeups every 500 ms. In 2 of 3 runs one more pair, at 2.87 s and 2.91 s, cause not found (no trace) | record; flag anything besides the blink: **one unexplained pair, flagged**: a watch item for the walk (#272) and for [#296](https://github.com/dimaportenko/ook/issues/296)'s trace |
| After the panel closes | last **170.1 / 169.7 / 164.0 ms**, then 0 | 0 / 0: **pass** |

#### Rule 13 at Rune `c329937` (the #207 rows)

| Row (runs R2–R4; R1 below) | Reading | Budget |
|---|---|---|
| A still page, from the cover tap (pg1661 sp 3) | last **332.7 / 346.2 / 347.0 ms**, then 0 | 0 / 0: **pass** (slice 10: 510.9–524.2) |
| After an edge tap's turn (375, 422) | last **1135.8 / 1166.2 / 1150.3 ms**, then 0 | 0 / 0: **pass** (slice 10: 1171.7–1194.3) |
| The reading settings panel ("Aa" at (288, 69)) | last **586.5 / 583.5 / 584.2 ms**, then 0 | 0 / 0: **pass** |
| The library (after Close) | last **187.7 / 184.9 / 185.6 ms**, then 0 | 0 / 0: **pass** |
| The Settings screen | last **173.1 / 170.0 / 170.8 ms**, then 0 | 0 / 0: **pass** |

**R1 broke 0 / 0 twice and wasn't reproduced; the pass above is over R2–R4.** R1 was the first launch after installing the probe build. On the still page the wakeups ran again at 1.9 s and 4.05 s after the cover tap (the last at 4,093 ms against 0 expected), and its panel window had a ~10 Hz train out to 5.6 s (last 5,638.8 ms). Its other three rows matched R2–R4. R2 to R4 didn't repeat it (R4 ran on a fresh library, with 0 keychain calls). A likely cause, untraced: the same Rune pipeline-cache warm-up that made the first launch after an install take 556 ms in #265's measurements (440 ms of it in `sceneWillConnectTo`), though here it showed as late wakeups on a still page, not a slow launch. #241's edge tap was re-measured in #265.

#### Launch and size

| Row | Reading | Budget |
|---|---|---|
| **Cold launch** to the first frame | **Gap: not measured**: no App Launch trace and no in-process timing this round ([#296](https://github.com/dimaportenko/ook/issues/296)) | < 1 s: **no reading** (#265 at the same Rune pin: 102.1–110.3 ms) |
| **Keychain calls at launch** | **0** in every launch of the round (4 rule-13 runs that open a book, the panel, the library and Settings, plus 10 free-space reads). Any call would have printed `REFUSED` | 0: **pass** |
| **No chat runtime at launch** | `ook-chat` threads: **0** at 1 s after launch (4 runs). Still 0 with the panel open and nothing sent (20.5 s, 3 runs). 1 after the first send | none: **pass** |
| **The app binary** (Release, `generic/platform=iOS`, `CODE_SIGNING_ALLOWED=NO`, `Ook.app/Ook`) | `f27306f` (before ticket 2) 58,878,768 B → `0c3c4f5` 62,676,512 B: **+3,797,744 B (+3.62 MiB)**. By PR: #266 +3.74 MiB (the network stack), #265's Rune bump −2.27 MiB, **#267 +2.19 MiB (accepted on #282)**, #260 −128 KiB, the rest under 30 KB each. Table on [#294](https://github.com/dimaportenko/ook/issues/294) | The spec's older bar of 8 MB (#264): **pass** at +3.8 MB. #274's tighter flag of 1 MiB (the reading #271 was told to use): **+2.19 MiB accepted (#282); the other +1.43 MiB net flagged** ([#294](https://github.com/dimaportenko/ook/issues/294)) |

#### Power

**Gap: not measured, no reading against its budget** ([#296](https://github.com/dimaportenko/ook/issues/296)). The round stopped recording after the scrolling traces (below), so there was no Power Profiler trace of a 60 s reply or of a still page. The in-process numbers stand in for now: 115–117 frames/s while a fast reply streams (#289), against 0 on a still page.

#### The phone's storage

Each figure says which reading it is: **available** (`volumeAvailableCapacity`, what an install or a trace gets) or **important** (`volumeAvailableCapacityForImportantUsage`, which counts purgeable space and reads higher).

- **The first round, 17:20–18:52:** **nine** Animation Hitches traces were recorded, attached to console launches: four of 42 s, three of 80 s, one of 42 s and one of 40 s (490 s in all). Five more attempts, three scrolling traces and two retries, failed to start once the space was gone (14 attempts in all, 9 of them recorded). On the Mac the nine were 0.26–0.91 GB each, each deleted after export.
- **What it did to the phone:** available space went from **29.16 GB** (important: 35.16 GB) at 17:20 to **0.11 GB** (available and important) by about 18:33: about 0.06 GB of phone space per second of recording. No reading was taken between those traces, so nothing stopped the round until the phone was full.
  - After that, traces failed ("Failed starting ktrace session"), Ook's library wouldn't open, and installing the walk build failed ("Insufficient storage").
  - The three rule-13 runs made then are discarded.
  - The user restarted the phone and freed space.
- **The second round, 19:11–19:46:**
  - **Start:** 35.43 GB available (important: 45.81 GB).
  - **Three 42 s scrolling traces**, costing **2.62 / 1.93 / 2.33 GB** of available space (35.35 → 32.73, 32.69 → 30.76, 30.76 → 28.43), or 0.062 / 0.046 / 0.055 GB per second, for `.trace` files of 324 / 272 / 310 MB on the Mac (7–8×).
  - **The first trace already cost 2.62 GB, over the ~1 GB per-trace stop the round had been given, and two more were run after it.** That stop wasn't checked between traces: the round's script only stopped under 5 GB available, so it went on. The scrolling hitches, the three traces' result, are valid, but the stop wasn't kept.
  - **No power or launch traces were taken**, since the round stopped after the third.
  - **End:** 26.87 GB available (important: 27.80 GB). Total drop 35.43 → 26.87 GB (8.6 GB, of which the three traces were 6.9).
  - Restarting the phone should give the traces' space back (not checked).
- **The rule this led to** (`measuring-on-device.md`, step 1 and the trap): read the *available* space before and after every trace; before each Animation Hitches trace, stop if available minus 0.06 GB/s × its length (about 2.7 GB for 45 s) would fall below 5 GB; stop after one that cost over 1.5× its estimate; the ~1 GB single-trace stop is for Power Profiler and App Launch traces only; at most 6 Hitches traces of ≤ 45 s a round unless the user agrees; and restart the phone after the round. The ~1 GB stop was wrong for Hitches traces: 1 GB is under 20 s of recording.

### Simulator: the iOS tree and the panel by `idb`

`Ook iPhone 16 Pro`, iOS 27.2, a signed Debug build of the probe tree, scripted replies (an in-memory store; nothing sent). The tree is `RuneView.accessibilityElements` via the tap probe's `a@` (VoiceOver off, Rune's host on); the edit menu via `idb ui describe-all`. Traits: 1 button, 257 button + not enabled, 64 static text, 65536 header.

| Check | Result |
|---|---|
| **Empty** | "Chat" (header), "Model" (value `gpt-6-luna`, button), "Close chat", "No messages yet.", the composer (label "Message", hint "Ask about this book"; the field's traits now include a text-entry bit, 140737488617472), Reset (257) and Send (257). **Pass** |
| **Streaming** (20 pieces/s) | The visible blocks of both messages as static text (the template's lines, the passage, the reply's heading as a header), then the composer, Reset (257) and **Stop** (1). Model is 257 while a reply streams. The "You" / "Reply" groups don't show on iOS: the list is flat. **Pass**, groups noted |
| **Settled** | **Only the chrome and the composer**: neither message's text, in two reads 2.5 s apart, though the reply fills the screen. Mid-stream at 200 pieces/s one read had no message text and one only a table's cells. **Gap: [#293](https://github.com/dimaportenko/ook/issues/293)** |
| **Failed** (connection dropped) | The partial's visible list items, then "The connection to OpenAI dropped." (static text), the composer, Reset (1), Send (257). **Pass** |
| **Missing key** | "Chat", "Model", "Close chat", "Add your OpenAI key in settings to chat." (static text); no composer. **Pass** |
| **The edit menu's Ask AI** (a long press on the page) | One row: **Copy, Look Up, Search Web, Ask AI**, at 402 pt. On the 390 pt phone the menu showed `Copy | Look Up | ›`, with the last two behind the overflow (device screenshot, synthetic long press), so #272's one-row check matters | **Pass** in the simulator; the phone's row is #272's |
| **`idb`: the keyboard never covers the composer** | Tapping the composer mid-reply: the composer, Reset and Stop sit above the keyboard. On the phone too (a `devicectl` screenshot with 40 messages and a draft) | **Pass** |
| **`idb`: a swipe right closes the panel** | `idb ui swipe 40 400 360 400` mid-reply: the panel closes, the reply's task is aborted (`chat-report aborted`), the page doesn't turn (still 1 of 42) | **Pass** |
| **Rotation keeps the chat** (`R@`, landscape mid-reply) | The panel is still open in landscape with the reply streaming (Stop up), its controls laid out for the landscape width | **Pass** |

### macOS

No device-style Mac rows in #264. The `just perf` row `chat_frame_long_reply` landed with #267. The walk's PNGs come from the headless scenes, the scripted provider replaying `openai/markdown.sse`, at `0c3c4f5` (`chat::snap_chat_panel`, `chat_panel::snap_chat_panel_markdown` and the new `chat_panel::snap_chat_panel_states`), in [`assets/issue-271`](https://github.com/dimaportenko/ook/tree/assets/issue-271):
- each state (the failed one drops the replayed connection after 150 SSE events, the headless replay's own count, chosen so the partial fills the panel; the probe's `fail` kind drops it after 200 pieces, and the two are unrelated), wide (800 × 600 at 2×) and narrow (390 × 844 at 3×), in Day, Sepia and Night: `state-{empty,streaming,settled,failed,missing-key}-{wide,narrow}-{day,sepia,night}.png`;
- the settled Markdown reply scrolled to its table: `chat-{wide,narrow}-{day,sepia,night}.png`, and in Sans at 150 %;
- the key note, and the model picker open.

### The walk's setup

- **The phone:**
  - A clean **Debug** build of `0c3c4f5` was installed over the probe build. It prints `ook: 0c3c4f5` (no `-dirty`). Ook was left not running, and nothing was uninstalled.
  - The probe libraries (`com.dimaportenko.ook.dev/probe`) were removed with an `OOK_PROBE_CLEAN` launch.
  - The dev library already held pg1661 (twice) and *The Time Machine*, so nothing was imported. *The Time Machine* (id 7) now has its own template, "Explain this passage from {title} by {author} ({chapter}) in plain English:", saved through the app (`OOK_PROBE_BOOK_TEMPLATE`).
  - The keychain was never read or written.
  - `com.dimaportenko.ook/` (the user's library) wasn't touched.
- **The Mac (`ook-walk-data`):** not touched this round (slice 10's notes apply). The walk opens it with `just walk 0c3c4f5 --library`.

**Not measured:**
- Power, and the cold launch's time (the traces' space, above).
- A real finger, the soft keyboard's Return, CJK and dictation, and the phone's edit-menu row: #272.
- iPhone VoiceOver (#243): the tree rows are the simulator's.

## Slice 12. The measurements audit (#302)

Made by an agent on 2026-12-16 at `main` @ `450515b` (Rune `47afa67`), before the device round. The phone wasn't used. This section lists every budget row of the specs of slices 2–11 ([#40](https://github.com/dimaportenko/ook/issues/40)/[#20](https://github.com/dimaportenko/ook/issues/20) and `docs/slices-to-parity.md` for slices 2–3; [#58](https://github.com/dimaportenko/ook/issues/58) slice 3; [#102](https://github.com/dimaportenko/ook/issues/102), [#155](https://github.com/dimaportenko/ook/issues/155), [#180](https://github.com/dimaportenko/ook/issues/180), [#201](https://github.com/dimaportenko/ook/issues/201), [#216](https://github.com/dimaportenko/ook/issues/216), [#244](https://github.com/dimaportenko/ook/issues/244), [#264](https://github.com/dimaportenko/ook/issues/264)) against this file, and says for each: a reading (where), or the open issue that owns the gap. The rows marked **ROUND** are the ones [`docs/agents/device-round-302.md`](agents/device-round-302.md) fills; its row ids (R1…) are in the last column. When the round is done it writes its own section after this one and flips these to a reading.

**Verdicts.** *Reading* = a reading exists in this file, at the pin named. *Final pin* = it was last read at an older Rune pin, and the round re-reads it at `47afa67` (rule 13, or the parity sign-off's "rerun at the final pin"). *Gap* = no reading. *Over* = a reading over budget, with its issue.

**The result of the audit.** About 77 budget rows in 7 specs. Every one has a reading except four gaps, each with an owner, and one reading that lived only in a PR:
- **Gaps (device, the round fills them):** power over 60 s with a reply streaming and with a still page; the cold launch's time at the pin (its keychain and thread counts were read, its time wasn't); the keyboard-up composer's unexplained wakeups at ~2.9 s ([#296](https://github.com/dimaportenko/ook/issues/296)). No new issue: #296 owns all three, and the round closes it. **Filled by the round** (below): power, the cold launch (87.3–89.7 ms), and the caret (only the blink presents).
- **Gap (walk):** Reduce Motion's frames after a turn (slice 5; a system setting no host command can switch): walk item 11 of [#304](https://github.com/dimaportenko/ook/issues/304).
- **Filled from a PR:** slice 8's binary size (+3.50 MiB, under its ~4 MB flag) was recorded only in [PR #213](https://github.com/dimaportenko/ook/pull/213); the row below copies it.
- **Not a gap, a stated limit:** real VoiceOver (slice 9's rows read "host on, VoiceOver off"). VoiceOver is paused (`delegating.md`), so parity is signed "VoiceOver not verified by ear" ([#300](https://github.com/dimaportenko/ook/issues/300) decision 3), with [#275](https://github.com/dimaportenko/ook/issues/275) and [#293](https://github.com/dimaportenko/ook/issues/293) open for the iOS tree.
- **Over budget, each with its issue** (none new from the audit): frames while streaming ([#289](https://github.com/dimaportenko/ook/issues/289), closed by #306's drain back to 1/30 s; **ROUND** reads the fix on the phone), a piece to the screen ([#290](https://github.com/dimaportenko/ook/issues/290); **ROUND** re-reads it at 1/30 s), the frame's cost on the long reply ([#291](https://github.com/dimaportenko/ook/issues/291)), Ask AI to the panel ([#292](https://github.com/dimaportenko/ook/issues/292)), the composer keystroke ([#297](https://github.com/dimaportenko/ook/issues/297)), the app binary ([#274](https://github.com/dimaportenko/ook/issues/274) and [#294](https://github.com/dimaportenko/ook/issues/294), closed, accepted). #291, #292 and #297 are after-parity work (#300).
- **New, from the Mac readings below:** the test loop is slightly over its budget ([#314](https://github.com/dimaportenko/ook/issues/314)), and `just perf` runs the live provider tests ([#315](https://github.com/dimaportenko/ook/issues/315)).

### The budget rows, by spec

"Frames at rest" everywhere is slice 2's definition (0 frames and 0 main-thread run-loop passes over 10 s). Line numbers are this file's, at `450515b`.

| Spec · budget row | Budget | Reading (where) | Verdict | Round |
|---|---|---|---|---|
| **Slice 2** · cold launch to the first frame | < 1 s | 98.3–228.6 ms (l. 71); library 0 / 20 books (l. 277–278); 102.1–110.3 ms (#265, l. 1178); slice 10: 110.7–111.3 (l. 1108); slice 11 (#271): **no reading** (l. 1279) | **Reading, final pin: pass** | Read in the round (#302, below): L1 88.4 / 87.3 / 89.7 ms (379.5 ms first after the install); L2 106.9 ms to Foreground - Active |
| · frames and run-loop passes over 10 s at rest | 0 / 0 | l. 72–73; every slice since (rule 13): l. 1255–1271 at `c329937` | **Reading, final pin**: pass but one exception | Read in the round (#302, below): R1–R5, R7–R9 pass; R6 (Settings) 4 of 5 runs, one lone wakeup at 14.25 s in one run ([#341](https://github.com/dimaportenko/ook/issues/341)) |
| · CPU at rest | ~0 % | 0.0 / 3.0 ms over 60 s (l. 74); the library 60 s (l. 276) | **Reading, final pin**: pass | Read in the round (#302, below): P4–P6: Ook's CPU 1–3 ms over 60 s on a still page, GPU impact 0 |
| · frames stop after a tap turn | ≤ ~800 ms | 43–50 ms after the release (l. 75); re-read every slice (l. 1177: 551.9–576.9 ms after the accept, from #241's budget) | Reading | Read in the round (#302, below): E2 last wakeup 552.0–577.0 ms after the accept |
| · Power Profiler, 60 s of reading | baseline | l. 76 (a tap turn every 10 s) | Reading | — |
| · chrome font setup on the launch path | ≤ ~150 ms | ~5–10 ms (l. 77) | **Reading, final pin**: pass | Read in the round (#302, below): L2: 4 of 129 main-thread samples on the launch path (~3–4 ms) |
| · GPU work in the background | none | 0 command buffers over 10.4 s (l. 78); l. 139, l. 286 | Reading, slice 4's pin | Walk item 3 ([#304](https://github.com/dimaportenko/ook/issues/304): background and foreground) |
| **Slice 3 (#58)** · frames at rest, chrome hidden / shown / by a centre tap / ToC open | 0 / 0 | l. 130–134, 181–189, 226–231 (last at `abfa9db`, #114); the pages and the ToC at `c329937`: l. 1267–1268 (still page, after a turn) | **Reading, final pin**: pass | Read in the round (#302, below): R2 (the page, chrome shown) and E1 (the ToC open: last 566.6–584.4 ms, then 0) |
| · frames stop after a centre tap, a boundary turn, a ToC jump | ≤ ~800 ms | l. 135–136, 190–192, 232–233 | Reading | — |
| · ToC button press feedback | ~0.35 s | l. 137, 193, 234 | Reading | — |
| · background 10 s then foreground | none | l. 139 | Reading | Walk item 3 |
| · not measured: finger scroll of the ToC, rotation | — | l. 150–153 | Walk | Walk items 2, 5 ([#304](https://github.com/dimaportenko/ook/issues/304)) |
| **Slice 4 (#102)** · the library's frames at rest (empty, the grid decoded, after a scroll, edit mode, the dialog, the status line, after Close, a reopened book) | 0 / 0 | l. 268–275 | Reading at slice 4's pin; the library after Close at `c329937` (l. 1270) | Read in the round (#302, below): R1 (library after Close: last 165.1–177.7 ms, then 0). Edit mode, the dialog and the status line aren't re-read: walk item 9 (a delete) |
| · cold launch to the library's first frame, 0 / 20 books | < 1 s | l. 277–278 | Reading | Read in the round (#302, below): L1, one book: 87.3–89.7 ms |
| · the covers of a 20-book grid | record | l. 279–280 | Reading | — |
| · a cover tap to the restored page, frames stop after Close and the taps | ≤ ~800 ms | l. 281–284 | Reading | — |
| · import of a 10-book batch | record | l. 285 | Reading | Walk item 7 (import from Files) |
| · position save on the UI thread | p99 < 2 ms | l. 287–288, 324 | Reading | — |
| · memory, 45 books (`n45`) | record | l. 289–291 | Reading, old pin; Rune's idle-footprint changes since ([#197](https://github.com/dimaportenko/ook/issues/197), [#233](https://github.com/dimaportenko/ook/issues/233) open) | Read in the round (#302, below): E4 reads a book open (152.6–163.3 MB), not `n45` |
| · layout under 200 ms (macOS) | 200 ms | l. 102–104, 328–329, 546–549, 728–731, 883–887 | Reading; at `450515b`: below | Mac, below |
| **Slice 5 (#135)** · tap and swipe turn: the tail | ≤ 2 frames | l. 459–461, 588–589; #147 closed (the app's clock passes, the trace-and-model reading differs by one frame) | Reading | Read in the round (#302, below): E3: 1 frame in 39 of 40 slides (app's clock) |
| · frames stop after a swipe, a tap, a cancelled drag, three quick taps | ≤ ~800 ms | l. 373–376, 462–465, 591–594 | Reading | Read in the round (#302, below): E2 (tap: 552.0–577.0 ms after the accept) |
| · frames and passes over 10 s at rest after a turn | 0 / 0 | l. 377–379, 466; l. 1268 at `c329937` | **Reading, final pin**: pass | Read in the round (#302, below): R3: last 1151.7–1165.0 ms, then 0 |
| · Animation Hitches over 21 swipes / 20 taps | record; flag any hitch | l. 371–372, 467, 596 (Rune `dc94252`, `f178aae`) | **Reading, final pin**: 0 hitches | Read in the round (#302, below): H1: 0 hitches over 20 tap turns, 1,123 presents |
| · Power Profiler, a swipe / a tap every 10 s | baseline | l. 381–382; not re-run at later pins (l. 453, 475, 600) | Reading, old pin | Read in the round (#302, below): P4–P6 (the still page: 0 GPU, 1–3 ms CPU). The turn power isn't re-read: no budget |
| · Reduce Motion: the turn lands in ≤ 3 frames | ≤ 3 frames | **not measured** (l. 383): a system setting, no host switch | **Gap, owned** | Walk item 11 ([#304](https://github.com/dimaportenko/ook/issues/304)) |
| · a real finger's swipe, flick, catch mid-slide | — | l. 391–394 | Walk | Walk item 10 |
| **Slice 6 (#155)** · layout on the iPhone: Eliot's `poetry.xhtml`, Leviathan | record; > 500 ms → ticket | 500–501: pass (Rune `f178aae`) | Reading | Read in the round (#302, below): F: `paginate` 5.3–8.6 ms on the three books (Eliot not re-read) |
| · layout on macOS: Red-Headed League, The Time Machine `chapter-5` | < 200 ms | l. 546–549 and the Mac rows after; **at `450515b`: below** | Reading | Mac, below |
| · the test loop: `cargo test --workspace` ~10 s warm, every test < 1 s | ~10 s / 1 s | **at `450515b`: below**: 12.0–12.2 s | **Over**, slightly ([#314](https://github.com/dimaportenko/ook/issues/314)) | Mac, below |
| · frames at rest after opening the Eliot chapter and a turn | 0 / 0 | l. 506–508 | Reading, `f178aae` | Read in the round (#302, below): R2, R3 on pg1661 (Eliot not re-read): pass |
| · accessibility elements at slice 3's five points | same shape | l. 509 (the list); the simulator's trees at the pin: [#303](https://github.com/dimaportenko/ook/issues/303) | Reading | #303 |
| **Slice 7 (#180)** · the whole first open, `Book::open` to the page's pixels | < 300 ms | l. 624–629 (98–150 ms); l. 733–736 on the Mac | **Reading, final pin**: pass | Read in the round (#302, below): F: 100.5–101.3 / 123.2–126.5 / 71.4–92.5 ms |
| · no raster wait on an illustrated book, 20 turns | 0 of 20 | l. 646: 0 of 20 | Reading, old pin | Read in the round (#302, below): F: the plate's raster lands inside the open (114.7–116.9 ms). The 20 turns weren't repeated (H1 turned 20 times on a text book) |
| · frames at rest after a link jump, a noteref jump that waited, an image page, Safari and back | 0 / 0 | l. 648–651 | Reading | Walk item 12 (Safari and back); R2 (a still page) |
| · memory (#133) | record | l. 662–684 | Reading, `f178aae`; Rune's memory changes since | Read in the round (#302, below): E4: pg1661 open 152.6–163.3 MB, 145.8–151.4 after a warning |
| · binary size, the WOFF decoder and SHA-1 | flag > ~1 MB | l. 707–716 | Reading | Binary sizes, below |
| **Slice 8 (#201)** · a theme change, Day → Night, Night → Sepia | < 100 ms | l. 783–788 | Reading, `4007e61` | Walk item 14 (every reading setting) |
| · a typography change on Eliot, pg1661 | < 250 ms | l. 789–794 | Reading, `4007e61` | Walk item 14 |
| · rapid changes (+, 150 ms apart) | < 400 ms | l. 795 | Reading | — |
| · no wait after a change | 0 of 5 | l. 796 | Reading | — |
| · frames at rest: the panel open; the Font listbox open; after a change; Settings; the library under Night | 0 / 0 | l. 808–816; l. 1269, 1271 at `c329937` | **Reading, final pin**: pass but R6's one exception | Read in the round (#302, below): R4 578.0–584.5 ms, R5 879.2–886.2 ms, R6 4 of 5 (one lone wakeup at 14.25 s, [#341](https://github.com/dimaportenko/ook/issues/341)); the library under Night isn't repeated |
| · the panel open / close stop within ~800 ms | ≤ ~800 ms | l. 809–810 | Reading | — |
| · first open under Night, Humanist, 150 % | < 300 ms | l. 797–798 | Reading | — |
| · the settings save on the UI thread | p99 < 2 ms | l. 799 | Reading | — |
| · memory | record, flag > 10 MB | l. 825–831 | Reading | Read in the round (#302, below): E4: as slice 8, not flagged |
| · binary size (the three new families) | flag > ~4 MB | **not in this file**; recorded only in [PR #213](https://github.com/dimaportenko/ook/pull/213) ("iOS release binary growth"): `Ook.app/Ook` Release, `generic/platform=iOS`, `CODE_SIGNING_ALLOWED=NO`, `ad4b1de`'s sources 52,979,552 B → the branch 56,652,632 B, **+3,673,080 B (+3.50 MiB)**, of which the 12 TTFs are 3,665,660 B. Copied here | Reading (copied from #213): under the line | Binary sizes, below |
| **Slice 9 (#216)** · edge tap to the turn | 516.7 ms at the present | l. 940–944; re-measured at `c329937` (l. 1172–1177): 57 of 60 within | **Reading, final pin**: pass | Read in the round (#302, below): E2 502.3–508.4 ms to the view run; H1 16 of 20 within 516.7 ms (80 %; #265: 57 of 60, 95 %), 4 over by ≤ 2.0 ms: within a frame, flagged |
| · 0 frames during the wait; frames stop within ~800 ms | 0 / ≤ ~800 ms | l. 942–943, 1176–1177 | **Reading, final pin**: pass | Read in the round (#302, below): E2 `polls_while_held 2` ×6, H1 0 presents 40–500 ms in all 20 waits; stop 552.0–577.0 ms |
| · the double tap's highlight | record; flag > 100 ms | l. 945 | Reading | — |
| · a VoiceOver turn within 2 frames | 2 frames | l. 949 — **"host on, VoiceOver off"**: real VoiceOver **not measured** | **Gap, owned**: VoiceOver is paused (`delegating.md`); signed "VoiceOver not verified by ear" ([#300](https://github.com/dimaportenko/ook/issues/300) decision 3); [#243](https://github.com/dimaportenko/ook/issues/243) closed | — |
| · hitches with VoiceOver on vs off | flag > 2× | l. 951–952 (host on, VoiceOver off) | As above | — |
| · frames at rest: a selection with handles and the menu; kept after dismissal; after a double tap; after a VoiceOver turn; after an edge tap's turn | 0 / 0 | l. 944, 946–948, 950 | Reading, `54226f6`; the selection and the edge tap's rest at `c329937`: l. 1268 | Read in the round (#302, below): R9 (one reclaim burst at ~11.35 s, then 0; kept: last 968.8–987.1 ms), R3: pass |
| · `a11y_tree_after_turn_*` on the Mac | flag > 4 ms | l. 986–989 (≈ 0.1 ms) | Reading; re-run at `450515b`: below | Mac, below |
| **Slice 10 (#244)** · saving a key; Forget; the key status | < 250 ms | l. 1063–1066 | Reading, `8aff10c` | Walk items 16, 19 ([#304](https://github.com/dimaportenko/ook/issues/304)) |
| · a template keystroke | record; flag > 2 frames | l. 1074–1076 | Reading | Walk item 17 |
| · the template save, p99 | < 2 ms | l. 1077–1078 | Reading | — |
| · frames at rest: Settings › AI; after Save; after a debounced save; the panel with This book | 0 / 0 | l. 1088–1095 | Reading, `8aff10c`; Settings and the panel at `c329937` (l. 1269, 1271) | Read in the round (#302, below): R4, R7 (175.0–201.8 ms, then 0): pass |
| · the caret blink: record, flag anything besides it | record | l. 1091, 1094; chat's composer l. 1260: **one unexplained pair at 2.9 s in 2 of 3 runs** | **Reading**: the blink only | Read in the round (#302, below): K1: only the blink presents (1 every 500 ms); no present near 2.9 s in the one trace, the pair not reproduced. The focusing tap hitched 391.7 ms ([#340](https://github.com/dimaportenko/ook/issues/340)) |
| · cold launch under 1 s; 0 keychain calls | < 1 s / 0 | l. 1108–1109; keychain 0 at the pin (l. 1280) | **Reading, final pin**: pass | Read in the round (#302, below): L1 87.3–89.7 ms, 0 keychain calls |
| · the app binary shouldn't grow | none | l. 1110: +356 KiB…; **over**, #274 closed (accepted) | Over, closed | Binary sizes, below |
| · the iOS tree in the simulator | — | l. 1118–1135, 1306–1321 | Reading | [#303](https://github.com/dimaportenko/ook/issues/303) |
| **Slice 11 (#264)** · Ask AI to the panel | 2 frames | l. 1232: 16.4–25.9 ms to the view run; presents 46.5–49.9 ms under a trace | **Over / borderline** ([#292](https://github.com/dimaportenko/ook/issues/292), after parity) | — |
| · Send to the runtime, first and later | 50 ms / 5 ms | l. 1233–1234: 0.58–1.76 / 0.15–0.30 ms | Reading | — |
| · a piece to the screen, p95 at 200 pieces/s | 1/30 s + 1 frame (41.7 ms at 120 Hz) | l. 1235: ~48–50 ms **at the 1/30 s drain, Rune `c329937`** | **Over or borderline** ([#290](https://github.com/dimaportenko/ook/issues/290)) | Read in the round (#302, below): C1–C3: p95 32.8–32.9 ms to the view run; the combined p95 with the present wasn't measured (see the section) |
| · frames while streaming: ≤ 30 fps, on average and in every 1 s window | ≤ 30 | l. 1237: ~105/s at `c329937`, over | **Pass**: the user decided the budget counts the stream only ([#289](https://github.com/dimaportenko/ook/issues/289), 2026-12-17). Passes in every full window after the first; the first window reads 63–66 polls / 70 presents (the panel's ~0.5 s open at 120 Hz) | Read in the round (#302, below): C1–C3 29–30 polls, T1 29–30 presents a window; control 19–20; C7 not measured |
| · … at 20 pieces/s | record (≤ 20) | l. 1238 | **Reading, final pin** | Read in the round (#302, below): D1–D3 and T2: 20 a window |
| · the frame's cost on the long reply, p95 | ≤ 8 ms | l. 1239: p95 11.2–12.2 ms | **Over** ([#291](https://github.com/dimaportenko/ook/issues/291), after parity) | Read in the round (#302, below): p95 12.9–13.2 ms, max 17.9–18.7 |
| · frames at rest: the panel idle; after a settle; after Stop; after an error; "Thinking…"; after the panel closes | 0 / 0 | l. 1255–1261 at `c329937` | **Reading, final pin**: pass | Read in the round (#302, below): R8 573.2–584.6 ms, then 0; the last draw 5.8–6.1 ms after the settle |
| · the composer focused, keyboard up | record | l. 1260 (the unexplained pair) | **Reading** | Read in the round (#302, below): K1: the blink only (2 presents/s); a 391.7 ms hitch on the focusing tap ([#340](https://github.com/dimaportenko/ook/issues/340)) |
| · a keystroke in the composer | record; flag > 2 frames | l. 1240: 14–20 ms | **Flagged** ([#297](https://github.com/dimaportenko/ook/issues/297), after parity) | — |
| · scrolling a 40-message chat | flag over #147 | l. 1241: 0 hitches | Reading | — |
| · power over 60 s, a streamed reply and a still page | record ([#20](https://github.com/dimaportenko/ook/issues/20)) | l. 1286: **no reading** | **Reading** | Read in the round (#302, below): streamed: GPU impact 6.1, CPU 316–402 ms/s; still: 0 and 1–3 ms over 60 s |
| · cold launch under 1 s; 0 keychain calls; no chat runtime | < 1 s / 0 / none | l. 1279–1281: keychain 0 and no `ook-chat` thread measured; **the time: no reading** | **Reading: pass** | Read in the round (#302, below): L1 87.3–89.7 ms, 0 keychain calls, 0 `ook-chat` threads |
| · the app binary: the spec's 8 MB bar; #274's 1 MiB flag | 8 MB / 1 MiB | l. 1282: +3.62 MiB, +2.19 MiB accepted ([#294](https://github.com/dimaportenko/ook/issues/294), closed) | Over the 1 MiB flag, accepted | Binary sizes, below |
| · the phone's storage, the traces' cost | the rule | l. 1288–1304 | Reading | Read in the round (#302, below): S1 31.21 GB available after the restart (26.87 at #271's end); the four Hitches traces cost 0.033 GB/s |
| **Every spec** · the test loop | ~10 s / 1 s | 12.0–12.2 s at `450515b` (below) | **Over**, slightly ([#314](https://github.com/dimaportenko/ook/issues/314)) | Mac, below |

### Mac readings at `450515b` (Rune `47afa67`)

Headless, no window opened, on the M1 Pro, in a clean worktree. Libraries were temp `--data-dir`s seeded from `fixtures/pg1661.epub`; no key, no keychain, no user book.

**Frames at rest** (`cargo run -p ook-macos --features devtools -- --snap … --settle`, Rune's frame stats):

| Scene | `at-rest frames` | animating frames |
|---|---|---|
| A still page: `--scene book --spine 3 fixtures/pg1661.epub` | **0** | 0 |
| The default chapter: `--scene book fixtures/pg1661.epub` | **0** | 0 |
| The library, one book (`--scene library`) | **0** | 0 |
| The empty library (`--scene library-empty`) | **0** | 0 |
| Settings, narrow 390 × 844 and wide 900 × 700 (`--scene settings`) | **0** / **0** | 0 |
| Settings › AI, narrow (`--scene settings-ai`) | **0** | 0 |
| Settings › Reader theme, wide (`--scene settings-reader-theme`) | **0** | 0 |
| The reading settings panel with This book (`--scene library-book-panel`, 900 × 1000) | **0** | 0 |

- **The chat panel idle** has no `--snap` scene (a reply needs the scripted provider, which the apps never link). Headless tests at this commit pass (5 of 5): `chat_panel::not_animating_with_the_chat_open_and_idle`, `chat::no_frames_at_rest_after_stream`, `chat::not_animating_while_waiting_for_the_first_piece` and `chat::streaming_lets_the_ios_display_link_rest` (and its 60 Hz twin), which model the 1/30 s drain pausing the display link at 120 and 60 Hz.
- **A turn, headless.** `--script apps/macos/scripts/wheel-quiet-by-event-time.json` ends on "Page 3 of 18" (two pages on, pass) and `trackpad-swipe-and-coast.json` on "Page 2 of 18" (one page, pass), both on pg1661 spine 3 under `--scene book --script … --at 3 --tree`. **The `--window-script` run in a real window was not done**: this round opened no real Mac window. The headless script reads the same turn.

**Layout and the first open** (`just perf`'s tests, release, `cargo test --workspace --release -- --ignored --nocapture --skip corpus_ --skip rune_gap_ --skip live_ --skip snap_`, with the main checkout's `corpus/` linked in; see [#315](https://github.com/dimaportenko/ook/issues/315) for why the skips):

| Row | Reading | Budget |
|---|---|---|
| Red-Headed League, layout first run / next | 21.19 ms / 19.2, 19.2, 18.8, 18.8 ms (23 pages) | 200 ms: pass |
| The Time Machine `chapter-5`, layout first run / next | 19.00 ms / 15.6, 15.4, 15.4, 16.1 ms (15 pages) | 200 ms: pass |
| Raster per page @2× (Red-Headed League) | 8.2–11.2 ms over 23 pages | record |
| `first_open_pg1661_spine_3` (3 runs) | 68.7 / 62.5 / 49.6 ms | 300 ms: pass |
| `first_open_pg1661_spine_3_humanist_150` | 80.2 / 49.8 / 50.0 ms | 300 ms: pass |
| `first_open_eliot_poetry_humanist_150` | 105.7 / 96.8 / 105.5 ms | 300 ms: pass |
| `first_open_pgimg_1342_illustration` / `_fresh` | 84.6 / 98.9 / 76.2 ms / 115.0 / 109.7 / 96.6 ms | 300 ms: pass |
| `first_open_wasteland_otf_obf` | 43.7 / 35.9 / 32.1 ms | 300 ms: pass |
| `restyle_time_machine_longest_chapter` / `restyle_pg1661_spine_3` (medians of 21) | restyle 12.07 / 16.57 ms against a fresh layout of 15.12 / 18.31 ms (the restyle saves 20 % / 9 %) | record |
| `theme_change_timing` (→ Night, → Sepia; 3 runs) | 6.2–7.5 ms whole | record |
| `typography_change_timing` (font size up / down) | 37.4–69.7 ms / 37.9–49.5 ms whole | record |
| `settings_save_timing` (500 saves), `save_position_timing` (500) | median 16 µs, p99 42–47 µs / median 16–18 µs, p99 46–53 µs | p99 < 2 ms: pass |
| `a11y_tree_after_turn`, pg1661 sp 3 (39 nodes) / Eliot page 10 (54 nodes) | median 116–126 µs, max 0.13–0.54 ms / 76–80 µs, max 0.09–0.11 ms | flag > 4 ms: not flagged |
| `chat_frame_long_reply` (headless, view + layout + draw) | 90 frames, median 1.30 ms, p95 3.86 ms, max 42.5 ms | the phone's p95 ≤ 8 ms is [#291](https://github.com/dimaportenko/ook/issues/291)'s; this is the model's, not a reading of it |
| `markdown_reply_draws_at_most_30_frames_a_second` (headless model) | 624 pieces over 1 s drew **31** frames at 120 Hz and at 60 Hz | the first 1 s window of a reply reads 31 (the first piece's frame plus the too-soon one, #306); the steady rate is 30. The round reads the device's windows with that in mind |

**The test loop.** `cargo test --workspace`, warm, nothing else running: **11.98 s and 12.21 s** (the sum of the test binaries' own times; compile excluded). `ook-ui`'s `app` binary is 439 tests in 11.36 s; `ook-layout`'s `layout` 186 tests in 1.06 s; everything else ≤ 0.15 s. The spec's budget is about 10 s, so it's about 20 % over ([#314](https://github.com/dimaportenko/ook/issues/314)). Single tests against the 1 s line weren't read: stable `cargo test` prints no per-test times.

**Binary sizes** (Release, the commands #306 used: `cargo build --release -p ook-macos`, and `xcodebuild -configuration Release -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO`, `Ook.app/Ook`; a clean `450515b`, built on this machine):

| Binary | #301's "before" (`main` @ `cac1222`, the code of `c35e65c`; #306's table) | `450515b` | Growth | vs the 1 MiB flag |
|---|---|---|---|---|
| macOS `ook-macos` | 67,622,880 B | **67,668,336 B** | +45,456 B (+44.4 KiB) | under |
| iOS `Ook.app/Ook` | 62,676,512 B | **62,953,432 B** | +276,920 B (+270.4 KiB) | under |

#306 (the Rune bump) grew them by +1.60 MiB and +1.55 MiB (flagged, #274), and #308's feature trim took back −1.55 MiB and −1.28 MiB, so `450515b` sits 44 KiB and 270 KiB above the "before". #308 measured the same macOS size (67,668,336 B) and an iOS size 224 B smaller (62,953,208 B): the same code builds to sizes ±200 B apart (#306 saw the same). Over slice 11 as a whole (iOS `f27306f` 58,878,768 B → now 62,953,432 B) the binary is **+4,074,664 B (+3.89 MiB)**, of which +2.19 MiB was accepted ([#282](https://github.com/dimaportenko/ook/pull/282), [#294](https://github.com/dimaportenko/ook/issues/294)).

### What the round fills

The device round ([`docs/agents/device-round-302.md`](agents/device-round-302.md)) fills the **ROUND** rows above: S0 (free space after a restart), C1–C7 and D1–D3 with T1–T2 (#289, #290, #291), K1 (the caret), L1–L2 (the cold launch), P1–P6 (power), R1–R9 (rule 13), F (the first open), E2 with H1 (the edge tap and 20 turns), and the optional E1, E3, E4. It writes its own section, "Slice 12. The device round at Rune `47afa67` (#302)", after this one.

**Done (2026-12-16).** The round ran, and its section follows. Each row that was marked **ROUND** now says "Read in the round" with its reading, and its verdict is updated. C7 (Low Power Mode) wasn't measured: skipped on the coordinator's instruction (the user wasn't asked this round); #289's 60 Hz risk stays unmeasured.

## Slice 12. The device round at Rune `47afa67` (#302)

Measured by an agent on 2026-12-16, 20:02–21:10, following [`docs/agents/device-round-302.md`](agents/device-round-302.md) step by step. No real key, no keychain item (the probe refuses every call), and no user book. The dev library's titles were not listed: only the walk's titles were counted, and the copy was deleted.

- **Device:** iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), 120 Hz ProMotion, on USB the whole round (so impact scores only). The user restarted it before the round and set Auto-Lock to Never. Low Power Mode wasn't asked for this round.
- **Build:** `main` @ `450515b` plus the probe stack (`7d1f7c6` #265's tree, `ac224af` slice 10, `9e43c5c` slice 11, and `probe-slice12.patch` in the working tree). Release, `OOK_PROBE`, `OOK_DEV_BUILD=1`, team F2MP7G7FM5. Stamp **`ook: 9e43c5c-dirty`**. `main` has moved on since (`aec32ea`, slice 13), but the round measures `450515b`, the commit parity is signed at.
- **Rune pin:** `47afa67`.
- **The Mac** was under heavy load from two other agents' builds (load average 79–133). That doesn't change what the phone reads: every number here comes from the phone's own clocks or Instruments' on-device recording.
- **Libraries:** the seeds from §0 of the sheet (pg1661 at spine 3's start, `pgimg-1342` at the plate `27/0:0`, `idpf-wasteland-otf-obf`), one per run, 101 MB. Plus five extra pg1661 libraries for the check runs (`rb4`–`rb6`, `rs4`, `rs5`; below).
- **One change to the sheet's helpers:** the console sometimes splits the stamp line (`ook: ` and `9e43c5c-dirty` arrive on separate lines). The sheet's `grep '^ook: '` check then reports "printed no probe lines" on a good run (s0, ra1), so the check became `grep 'ook: [0-9a-f]'`. (`STOP` was kept in a file, `out/STOP`, because each shell call started afresh; no stop ever fired, so it stayed 0.) Otherwise the helpers are the sheet's.

### Free space (the storage rule)

`S@`'s readings, in GB, as *important* / **available**. The rule uses *available*.

| When | Important | Available | Cost (available) | Estimate | Cap | |
|---|---|---|---|---|---|---|
| **S1**, 20:03: the first launch after the restart, **after** S0's install of the probe build (~130 MB) | 45.35 | **31.21** | | | | |
| before T1 (seeds copied: 101 MB) | 44.96 | 31.29 | | | | |
| after T1 (Hitches, 33 s) | 43.73 | 30.19 | **1.10** | 1.98 | 2.97 | ok |
| before / after T2 (Hitches, 33 s) | 43.74 / 31.49 | 30.19 / 29.12 | **1.07** | 1.98 | 2.97 | ok |
| before / after K1 (Hitches, 22 s) | 31.89 / 31.36 | 29.12 / 28.59 | **0.53** | 1.32 | 1.98 | ok |
| before / after H1 (Hitches, 30 s) | 31.36 / 30.17 | 28.59 / 27.40 | **1.19** | 1.80 | 2.70 | ok |
| before / after P1 (Power, 75 s) | 30.25 / 30.20 | 27.40 / 27.36 | 0.04 | 1.20 | 1.00 | ok |
| before / after P2 | 30.20 / 30.16 | 27.36 / 27.32 | 0.04 | 1.20 | 1.00 | ok |
| before / after P3 | 30.16 / 30.12 | 27.32 / 27.28 | 0.04 | 1.20 | 1.00 | ok |
| before / after P4 | 30.12 / 30.08 | 27.28 / 27.24 | 0.04 | 1.20 | 1.00 | ok |
| before / after P5 | 30.08 / 30.08 | 27.24 / 27.24 | 0.00 | 1.20 | 1.00 | ok |
| before / after P6 | 30.08 / 30.08 | 27.24 / 27.24 | 0.00 | 1.20 | 1.00 | ok |
| before / after L2 (App Launch, 15 s) | 30.08 / 30.08 | 27.24 / 27.24 | 0.00 | 0.24 | 1.00 | ok |
| end of the round, 21:05 | 30.08 | **27.24** | | | | |

- **Every gate passed and no stop fired.** Four Animation Hitches traces (118 s) of the six allowed; the reserve (H2) wasn't needed. They cost **3.89 GB in all, 0.033 GB/s**: 0.024–0.040 GB/s per trace, about half the rule's 0.06 GB/s estimate and of #271's 0.046–0.062. The seven small traces cost 0.16 GB together.
- **Important** dropped 12.2 GB during T2 while *available* dropped 1.07: iOS purged space it had counted as purgeable. This is why the rule reads *available*.
- **Does a restart give the space back?** #271's second round ended at **26.87 GB** available on 2026-12-09. After this round's restart, S1 read **31.21 GB**, with the probe build's ~130 MB install already in it. So **4.34 GB** more was available (about 4.5 GB without the install's ~130 MB), which fits the restart giving the traces' System Data back. It's not proof: the phone was in use for a week in between. 

### #289's device check: the chat at 1/30 s (C1–C3, D1–D3, the control C4–C6)

The plan: open, select 311 characters (`sel_len Some(311)`), dismiss the menu, Ask AI, a 20 s scripted reply. Every run printed 0 keychain lines.

| Row (3 runs each) | Polls/s (`chat-polls-per-s`), every 1 s window | Drawing frames (`chat-windows`) | Drain gaps, frame clock | Piece → view run | CPU per drawing frame |
|---|---|---|---|---|---|
| **C1–C3: 1/30 s, 200 pieces/s** | **First window 66 / 63 / 64**, then **29–30 in every full window**. 31.5–31.7/s over the reply, 29.8/s without its first second | 29–30 in every window, mean 29.8; 596–597 drains for 4,000 pieces | **33.3–33.7 ms in 589 / 591 / 591 of 595–596** (peak 33.5 ms); the rest 40.2–43.9 ms (4–6 a run), plus one 34.8 ms in c2 | p50 17.8, **p95 32.8 / 32.9 / 32.9**, max 42.1 / 42.1 / 41.1 ms | p50 8.13–8.54, **p95 12.91 / 13.10 / 13.23**, max 18.69 / 17.89 / 17.92 ms |
| **D1–D3: 20 pieces/s** | first window 56 / 58 / 59, then **20** in every full window | 20 (the first 21); 400 a run | 50.0 ms (the pieces' own cadence), a few at 41.6 / 58.4 ms | p50 2.0–6.8, p95 9.3 / 5.9 / 8.9 ms | p95 8.77 / 9.13 / 9.77 ms, max 15.5–18.7 |
| **C4–C6: the control, `OOK_PROBE_DRAIN_MS=50`, 200/s** | first window 59 / 58 / 58, then **19–20** | 19–20; 399 drains | **50.1–50.3 ms** in 391–392 of 399 | p95 48.7 / 48.6 / 48.6, max 58.9 / 58.6 / 57.2 ms | p95 13.80 / 13.65 / 13.71 ms |

- **The first window.** Every run's first second has **33–40 polls that draw no piece** (`chat-frames`' "others": 35–38 at 200/s, 36–39 at 20/s, 39–40 in the control). That's on top of the window's 29–30 (or 20) drawing frames. T1 shows what they are: **the first 0.50 s after the Ask AI tap presents at 120 Hz** (55 presents ~8.3 ms apart), then the drains' cadence takes over. The idle panel's rest window (R8, below) runs wakeups for the same ~575 ms with no reply. So this is the panel opening, not the drain. It is not #306's "31 in the first window" case.
- **Verdict against "≤ 30 frames in every 1 s window at 200 pieces/s": every full window after the first passes** (29–30 polls, 29–30 presents, three runs plus T1). The drain itself never draws more than 30 a second. **Read literally, the rule fails in the first window**: 63–66 polls and 70 presents, because the panel's open animation shares that second with the reply's first drains. That also takes the reply's average to 31.5–31.7 polls/s. **Decided (the user, on [#289](https://github.com/dimaportenko/ook/issues/289), 2026-12-17): the budget counts the stream only, so it passes.**
- **The drain gaps are one peak now**, 33.4–33.7 ms, against #290's two at `c329937` (33.3 and 39–42 ms). The few 40.2–43.9 ms gaps (and c2's one 34.8 ms) are about 1 % (5–6 of 596 a run).
- **Drain frames over 16.7 ms:** the probe prints the drawing frames' CPU p95 and max, not a count. The p95 is 12.9–13.2 ms, so fewer than 5 % of drain frames run over 16.7 ms. The max is 17.9–18.7 ms, so each run had at least one. None of them kept the display link running: after the first second, polls equal drawing frames in every window (29–30 each). So no extra frames followed an overrun.
- **Frames stop after the settle:** the last drawing frame (`chat-last-draw`) comes 5.8 / 6.1 / 5.8 ms after `chat-settled` at 200/s, and 1.1 / 1.3 / 1.4 ms at 20/s. T1's last present is 20.16 s after the Ask AI tap, and nothing follows it in the trace.
- **A piece to the screen** ([#290](https://github.com/dimaportenko/ook/issues/290)): to the view run, p95 **32.8–32.9 ms** (max 41.1–42.1). The present wasn't re-read: a trace keeps no console, so the two can't be paired per piece. The combined p95 wasn't measured, and adding the view run's p95 to the present's (8.3 ms for one frame, 12.7 ms for #271's p95) overstates it, so it can't be read against 41.7 ms: **over or borderline**. #271 read ~48–50 ms. The control's 1/20 s drain reads p95 48.6–48.7 ms to the view run.
- **The frame's cost** ([#291](https://github.com/dimaportenko/ook/issues/291)): p95 **12.9–13.2 ms** against ≤ 8 ms: still over, and slightly up from #271's 11.2–12.2 (the phone and the pin both differ from #271's).
- **C7, Low Power Mode (60 Hz): not measured.** Skipped on the coordinator's instruction: the user wasn't asked this round. So #289's 60 Hz risk (a drain frame that overruns one 60 Hz refresh) stays unmeasured.

### The traces: T1, T2, K1, H1

Each was launched with `--launch` and Points of Interest, then exported and deleted on the Mac. Presents are Ook's (its pid) `metal-command-buffer-frame-assignment` rows with `has-present 1`, counted per full 1 s window from the Ask AI tap's signpost.

| Trace | Reading | Verdict |
|---|---|---|
| **T1**: 200 pieces/s, 33 s (`.trace` 179 MB) | Presents per 1 s from the Ask AI tap: **[70, 30, 29, 30, 30, 30, 30, 29, 30, 30, 30, 30, 30, 29, 30, 30, 30, 30, 29, 30, 5]**. The first 0.50 s presents at 120 Hz (the panel opening, above), then 22–43 ms apart. 718 presents in all. 4 hitches: 3 during the selection, before the tap, and one 12.5 ms "app update(s), GPU work" hitch 0.11 s after the tap (the panel's first frame, [#292](https://github.com/dimaportenko/ook/issues/292)). None while the reply streams | **≤ 30 in every full window after the first**; the first window reads 70, as above |
| **T2**: 20 pieces/s, 33 s (167 MB) | [62, 20, 20, …, 20, 3]: **20 in every full window** after the first. 10 hitches of 8.3–16.7 ms, all at the launch, the selection or the panel's open (42–109 ms after the tap). None while streaming | as expected |
| **K1**: the caret window, 22 s (93 MB); the composer at (159, 752) from K0's `a@` (`frame=24,741,271,22`) | After the focusing tap: the keyboard rises (31 presents to 0.96 s), then **exactly 1 present every 500 ms** (1.09 s, 1.59 s … 10.59 s), the caret blink's 2 frames/s. **No present near 2.9 s in the one trace; whether the wakeups occurred in that run is unknown. The pair is not reproduced.** **The focusing tap hitched for 391.7 ms**: no present from 93 ms to 579 ms after the tap. #250's template editor read 92–100 ms (a first keyboard in the process; untraced cause) | the 2.9 s pair: **not reproduced** (no present near 2.9 s; no console count of wakeups in the traced run). **The 391.7 ms focus hitch is flagged** (4× #250's), filed as [#340](https://github.com/dimaportenko/ook/issues/340) |
| **H1**: 20 edge-tap turns 1 s apart, 30 s (183 MB) | **0 hitches** (hitch time ratio 0), 1,123 presents, 50–60 a second. Release (touch-down signpost + 80 ms) → the first slide present: **508.1–518.7 ms; 16 of 20 within 516.7 ms (80 %; #265 had 57 of 60, 95 %)**: 4 over by ≤ 2.0 ms (516.9, 517.8, 518.6, 518.7). Within one frame (8.3 ms) of the budget, but more misses than at #265. Flagged. **0 presents from 40 to 500 ms** in all 20 waits | hitches: as #147 (0), not flagged. Edge tap: **pass within a frame; flagged** (80 % within, against #265's 95 %) |

### Power over 60 s (P1–P6) and the App Launch trace (L2)

Power Profiler, 75 s per trace, read over trace time 8–68 s. Ook's per-second impact rows (`ProcessSubsystemPowerImpact`) and its CPU time (`ProcessCPUUsage`). The phone was on USB, so these are impact scores, not drain.

| Row (3 traces) | CPU impact (mean) | GPU impact (mean, max) | Display impact | Ook's CPU over the 60 s |
|---|---|---|---|---|
| **A streamed reply**, 200 pieces/s, 66 s (`ps*`) | 0.10 / 0.12 / 0.10 | **6.08 / 6.12 / 6.08** (max 8–13) | 4.0 | **24,089 / 18,996 / 18,933 ms** (316–402 ms/s) |
| **A still page** (`pt*`) | 0.00 | **0.00** | 4.0 | **3 / 1 / 1 ms** |

- The still page is at rest: 0 GPU and 1–3 ms of CPU in a minute, which agrees with R2.
- The streamed reply's cost is the GPU's (6 a second) and about a third of a core of CPU, at 30 drawing frames a second.
- Instruments' CPU impact score reads 0.1 while streaming. It read 3.0 at the launch, and 316–402 ms/s of CPU didn't move it above 0.1: take the score as Instruments' and the CPU ms as the reading.
- P2, P3, P5 and P6 weren't dropped: each cost ≤ 0.04 GB.

**L2: one App Launch trace** of a cold launch with the probe inert (15 s, 29 MB). `life-cycle-period`: process start (0.737 s) → **Foreground - Active at 0.843 s: 106.9 ms**. The phases: system interface 23.5 ms, static runtime 6.8, UIKit init 18.7, scene creation 16.8, `sceneWillConnectTo` 34.6, initial frame rendering 3.9. The chrome font setup on the launch path: **4 of the main thread's 129 samples** before Foreground - Active have `rune_text` font frames (`ensure_bundled_inter_slow`, `TextSystem::new_local`). That's about 3 % of the launch path, ~3–4 ms, against slice 2's ≤ ~150 ms (5–10 ms then).

### The cold launch, in-process (L1)

| Launch | process-start → first view run (`first-view abs − process-start abs`) | process-start → `app()` | `ook-chat` threads at 1 s | keychain calls |
|---|---|---|---|---|
| **First after the install** (S1's `s0`) | **379.5 ms** | 96.7 ms | — | 0 |
| la1 / la2 / la3 (one-book library) | **88.4 / 87.3 / 89.7 ms** | 47.9 / 47.3 / 48.9 ms | **0 / 0 / 0** (13–14 threads; only `ook-library` named) | **0 / 0 / 0** |

**Pass: < 1 s**, 0 keychain calls, no chat runtime. The present follows the first view run by up to a frame (8.3 ms). The first launch after an install is slower again (#265: 556 ms), likely the same first-launch warm-up, untraced. L2's trace reads 106.9 ms to Foreground - Active.

### Rule 13 at `47afa67`: frames at rest (R)

`q@` from the input, 16 s windows, 3 runs. "Last" is the input's last main-thread wakeup, then 0 to the window's end unless stated.

| Row | Last wakeup (ms) | Budget |
|---|---|---|
| R1 the library, after Close | 165.1 / 171.7 / 177.7 | 0 / 0: **pass** |
| R2 a still page, from the cover tap | 313.4 / 336.6 / 325.0 | 0 / 0: **pass** |
| R3 after an edge tap's turn (E2's second window) | 1151.7 / 1165.0 / 1161.3 | 0 / 0: **pass** |
| R4 the reading settings panel | 584.5 / 578.0 / 579.3 | 0 / 0: **pass** |
| R5 its Font listbox | 886.2 / 879.2 / 881.9 | 0 / 0: **pass** |
| R6 Settings | 166.5 / **173 then one wakeup at 14,252.5** / 162.5. Two more runs (`rs4`, `rs5`, the same steps): 160.9 / 168.3, then 0 | **4 of 5 at 0 / 0**; rr2 broke it once (below) |
| R7 Settings › AI | 201.8 / 175.0 / 198.0. The status read is the probe's: 2 `REFUSED` lines at the AI tap (none at launch), *Secret store unavailable* shown | 0 / 0: **pass** |
| R8 the chat panel idle | 584.6 / 573.2 / 573.6 | 0 / 0: **pass** |
| R9 a selection with its menu up | the input's wakeups, then **one burst of 2–3 wakeups at 11.34–11.37 s** after the touch-down, then 0. Read twice: the plan's window (`ra*`, last 11,363.4 / 11,348.7 / 11,357.1; the probe prints only the first 80 times of 140–152) and three more runs (`rb4`–`rb6`) with the window from 2.5 s after the touch-down, which saw only that burst (2 / 2 / 3 wakeups) | 0 / 0 apart from one reclaim: **pass** |
| R9 … kept after the menu is dismissed | 968.8 / 982.6 / 987.1 | 0 / 0: **pass** |

- **R6's exception:** in rr2 the Settings window had **one main-thread wakeup 14.25 s after the gear tap**, alone, with no probe line near it. That's not the reclaim's timing or shape (2–3 wakeups ~10.3 s after the first input). It didn't repeat in the other four runs. It's one wakeup, and a wakeup is an upper bound on a frame, not a frame. Filed as [#341](https://github.com/dimaportenko/ook/issues/341) (low priority).
- R9's reclaim comes ~11.35 s after the touch-down (~10 s after the hold's release), against slice 9's 10.58–10.61 s.

### The first open (F) and the edge tap (E2)

| Row (3 launches) | Reading | Budget |
|---|---|---|
| **F, plain** (pg1661 sp 3) | `first-open` total **101.3 / 100.5 / 101.0 ms**; paginated at 59.1–59.8 ms; `paginate` 8.6 ms within a 47.2 ms layout | < 300 ms: **pass** |
| **F, illustrated** (`pgimg-1342`, the plate, lands at (2, 4)) | **123.2 / 125.4 / 126.5 ms**; its first page's raster lands at 114.7–116.9 ms (no raster wait beyond the open); `paginate` 6.5 ms | < 300 ms: **pass** |
| **F, font-embedding** (`idpf-wasteland-otf-obf`) | **72.3 / 71.4 / 92.5 ms**; fonts at 18.7–23.1 ms; `paginate` 5.3 ms | < 300 ms: **pass** |
| **E2**: release → the view run that starts the slide (2 taps × 3) | **502.7 / 503.2 / 507.8 / 508.4 / 502.3 / 504.5 ms** (516.7 − one frame = 508.4) | **pass** (508.4 on the line) |
| … 0 frames during the wait | `polls_while_held 2` in all six | **pass** |
| … frames stop after the accept | last wakeup **552.0–577.0 ms** after the accept | ≤ ~800 ms: **pass** |

The illustrated book's 20 raster-free turns (slice 7) weren't repeated: H1 turned 20 times on pg1661, as the sheet planned.

### Optional: E1, E3, E4

| Row | Reading | Budget |
|---|---|---|
| **E1** the ToC open (3 runs) | last wakeup 584.4 / 577.9 / 566.6 ms, then 0 | 0 / 0: **pass** |
| **E3** the slide tail, app's own clock (`OOK_PROBE_POLL`, 20 tap turns then 20 swipes, one run) | **Pass on 39 of 40 slides (1 frame each); the 19th tap is unresolved**: the landing poll is 0.43–0.47 px from rest, and the poll before it ≥ 0.51 px. The 19th tap's log ends at 0.509 px with no landing poll logged before the next tap (a lost console line, or a rest just over 0.5 px; not resolved). Swipes released at −1536 to −1550 pt/s, sliding from 182.22 pt | ≤ 2 frames: **pass** (as #176) |
| **E4** footprint, pg1661 open (3 runs) | **163.2 / 152.6 / 163.3 MB**; after a memory warning 151.3 / 145.8 / 151.4 (graphics ledger 36.2 → 35.0) | record: as slice 8 (150.6–165.7; 143.6–152.4), not flagged |

### After the round (Z)

- **The walk's books:** with Ook not running, the dev library's database was copied off, only the walk's titles were counted, and the copy was deleted. *Links* and *Pride and Prejudice* were already present, and so were pg1661 and *The Time Machine*. **Nothing was imported** (§5 step 1: "minus any the query found").
- `OOK_PROBE_CLEAN` removed `com.dimaportenko.ook.dev/probe` (`cleaned probe dir: Ok(())`). Then the **clean Debug build of `450515b`** (`../ook-302-debug`) was installed over the probe build, never uninstalled. Its console stamp reads **`ook: 450515b`**, no `-dirty`.
- The container: no `probe/` folder. The `com.dimaportenko.ook/` files are dated 2026-12-09, before this round: nothing written there by the round. Ook was left not running. The seeded dev library stays.
- The phone needs **a restart** (Instruments' data), and Auto-Lock needs to go back from Never. Asked of the coordinator.

### Verdicts in one place

- **Pass:** cold launch (88–90 ms warm, 379.5 ms first after the install; 0 keychain; 0 `ook-chat`), rule 13 R1–R5 and R7–R9, the first open (71–127 ms), the edge tap's view run (502–508 ms; H1's presents are flagged below), 0 frames in the wait, hitches over 20 turns (0), 20 pieces/s (20/s), the slide tail (1 frame), the ToC at rest.
- **Decided: pass.** The user decided ([#289](https://github.com/dimaportenko/ook/issues/289), 2026-12-17) that the ≤ 30 budget counts the stream only, not the panel's open. Frames while streaming at 1/30 s read 29–30 in every full window after the first (console and trace). The first window reads 63–66 polls and 70 presents, because the panel's ~0.5 s open at 120 Hz shares that second.
- **Pass within a frame, flagged:** the edge tap's present in H1: 16 of 20 within 516.7 ms (80 %; #265 had 95 %), 4 over by ≤ 2.0 ms.
- **Recorded:** power (a streamed reply: GPU impact ~6.1, ~0.3 core of CPU; a still page: 0 and 1–3 ms), the drain gaps (one peak at 33.5 ms), the control (20/s, 50.1–50.3 ms gaps), footprint.
- **Over or borderline, with their issues:** a piece to the screen ([#290](https://github.com/dimaportenko/ook/issues/290): 32.9 ms p95 to the view run; the combined p95 with the present wasn't measured, and adding the two p95s overstates it, so it's somewhere near the 41.7 ms budget), the frame's cost ([#291](https://github.com/dimaportenko/ook/issues/291): p95 12.9–13.2 ms).
- **Flagged and filed:** R6's single wakeup at 14.25 s (1 of 5 runs), [#341](https://github.com/dimaportenko/ook/issues/341); K1's 391.7 ms hitch on the composer's focusing tap, [#340](https://github.com/dimaportenko/ook/issues/340). **Flagged, not filed:** H1's 4 misses of 516.7 ms (above).
- **Not measured:** C7 (Low Power Mode, 60 Hz), skipped on the coordinator's instruction (the user wasn't asked this round). #289's 60 Hz risk stays unmeasured.

## Slice 13 (without the phone) at `01a1dcc` (#328)

Measured by an agent on 2026-12-17, 20:23–21:17. The commit is `main` at **`01a1dcc`**: every slice-13 build ticket (#322–#327), plus #333 and #339. The "before" is **`32ed569`**, the ticket's base: the last `main` before slice 13, which is #315's `just perf` with the skips. Rune is `47afa67` at both.

- **Machine:** Apple M1 Pro, in two clean worktrees (`ook-328` on `01a1dcc`, `ook-328-base` on `32ed569`), each with its own `target/`. `corpus/` was linked in from the main checkout, as at `450515b` above.
- **Load:** #329's agent was building in parallel. Every build and reading here waited until no `cargo`, `rustc`, `xcodebuild`, `swift-frontend`, `clang` or `ld` was running. A monitor logged none during either `just perf` run. The load average stayed at 25–130 from other apps, so **the timings are upper bounds**: compare base with head, not with earlier rounds.
- **No real Mac window was opened.** Screen Recording isn't granted to the terminal (`screencapture -l` fails), so decision 4's agent-owned window was not used, and the coordinator dropped it. The GPU glass was checked in the simulator only (below). **The glass on a Mac's GPU is left to the walk ([#330](https://github.com/dimaportenko/ook/issues/330)).**
- **No key, no keychain, no user book.** The headless runs use Rune's memory store. The simulator used the made-up key `sk-test`: saved, never sent, forgotten at the end. Every library is public-domain books (`fixtures/` and `just corpus`).

### Binary sizes (decision 3: flag over 256 KiB per platform, ask at 1 MiB)

Release, #306's commands: `cargo build --release -p ook-macos`, and `xcodebuild -configuration Release -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO` (`Ook.app/Ook`). Both commits were built on this machine.

| Binary | `32ed569` | `01a1dcc` | Growth | vs 256 KiB |
|---|---|---|---|---|
| macOS `ook-macos` | 67,668,336 B | **67,715,792 B** | **+47,456 B (+46.3 KiB)** | under |
| iOS `Ook.app/Ook` | 62,953,408 B | **63,004,288 B** | **+50,880 B (+49.7 KiB)** | under |

Each ticket's own reading stayed within ±76 KiB (#322 −70 / −72 KiB, #324 +71 / +75, #323 +19 / +41, #325 −48 / −51, #326 +21 / +38, #327 +35 / +37 KiB, macOS / iOS). They were taken against different `main`s and don't sum exactly to the total. The glass adds no linked code: the blur is in `rune-render`, registered lazily. **Slice 13 as a whole: +46 KiB macOS, +50 KiB iOS, under the flag.** (`32ed569`'s macOS size is the same as `450515b`'s, 67,668,336 B. Its iOS size is 24 B smaller than `450515b`'s, within the ±200 B noise above.)

### `just perf`, before and after

`just perf` (release, `--ignored`, skipping `corpus_`, `rune_gap_`, `live_` and `snap_`, keys unset) at each commit, with the same `corpus/`. Three runs where the test makes three.

| Test | `32ed569` | `01a1dcc` | Budget |
|---|---|---|---|
| `first_open_pg1661_spine_3` | 58.1 / 62.6 / 50.6 ms | 61.2 / 50.0 / 46.4 ms | < 300 ms: pass |
| `first_open_pg1661_spine_3_humanist_150` | 65.9 / 56.0 / 52.8 ms | 73.4 / 53.9 / 47.2 ms | < 300 ms: pass |
| `first_open_eliot_poetry_humanist_150` | 142.2 / 94.0 / 90.1 ms | 147.2 / 92.7 / 81.5 ms | < 300 ms: pass |
| `first_open_pgimg_1342_illustration` | 99.4 / 92.5 / 73.1 ms | 121.6 / 76.6 / 70.8 ms | < 300 ms: pass |
| `first_open_pgimg_1342_fresh` | 143.7 / 118.6 / 93.2 ms | 175.4 / 99.2 / 94.5 ms | < 300 ms: pass |
| `first_open_wasteland_otf_obf` | 39.6 / 37.8 / 35.1 ms | 52.6 / 54.5 / 38.3 ms | < 300 ms: pass |
| `markdown_reply_draws_at_most_30_frames_a_second` (the iOS link's model, 624 pieces over 1 s) | **31** at 120 Hz, **31** at 60 Hz | **31** at 120 Hz, **31** at 60 Hz | ≤ 31: pass (#306's first-window 31) |
| `chat_frame_long_reply` (view + layout + headless draw, 90 frames) | median 1.37, p95 2.69, max 59.6 ms | median 1.38, p95 4.74, max 56.1 ms | record (the phone's ≤ 8 ms p95 is #291's) |
| `theme_change_timing` (→ Night / → Sepia, 3 runs) | 12.3, 8.1, 6.8 / 21.0, 6.7, 6.4 ms | 5.7, 3.5, 4.3 / 17.3, 3.2, 3.7 ms | record |
| `layout_red_headed_league` / `layout_time_machine_longest_chapter`, first run | 26.7 / 25.3 ms | 24.9 / 21.0 ms | 200 ms: pass |
| `a11y_tree_after_turn`, pg1661 sp 3 / Eliot p. 10 | 39 nodes, median 121 µs / 54 nodes, 83 µs | 36 nodes, median 120 µs / 36 nodes, 70 µs | flag > 4 ms: not flagged |

- **The first open is unchanged**: every run at both commits is under 300 ms, with run-to-run spread larger than any difference. The first run of each test is the slowest at both commits (a cold process).
- `chat_frame_long_reply`'s p95 moved from 2.7 to 4.7 ms on one run each. The model draws on the CPU, so this isn't the phone's reading. Ticket 7 ([#329](https://github.com/dimaportenko/ook/issues/329)) reads #291's p95 on the device.
- The a11y node counts dropped (39 → 36, and Eliot's page 54 → 36) because slice 13's chrome and page geometry changed what one page holds (#324's re-blessed goldens). The timing isn't affected.

### Headless frames at rest on every scene with glass

`ook-macos --features devtools --snap … --settle` at `01a1dcc`, reading Rune's `animating frames` and `at-rest frames`. Every scene below read **`animating frames 0, at-rest frames 0`**:

- **The library:** `library`, `library-edit`, `library-delete` (the dialog) and `library-empty`, in Day, Sepia and Night, at 1280 × 900, 390 × 844 and 844 × 390.
- **The book:** `book` (a still page) and `book-toc`, `book-toc-sepia`, `book-toc-night` on pg1661 spine 3. `library-book-panel` (Aa with This book) in each theme and `book-panel` (Aa over a loose book).
- **Settings:** `settings` (wide and narrow), `settings-reader-theme`, `settings-ai` and `settings-acknowledgements` at 1280 × 900 and 390 × 844.
- **Under `--prefer reduce-transparency`:** the dialog, Aa, the ToC and Settings › AI. Under `--prefer reduce-motion,increase-contrast`: the dialog.

That's 52 runs, all 0 / 0. The walk's set isn't committed (the user's call on #349): [`docs/slice13-walk/regenerate.sh`](slice13-walk/regenerate.sh) makes it locally, and its [README](slice13-walk/README.md) lists the scenes, sizes and preferences.

**Aa's listboxes have no scene,** so they were opened by `--script` (a click on `theme-trigger` or `font-trigger` at 0.5 s). A scripted run forces every frame at 60 fps, so it reads "at-rest frames" as the frames a real window wouldn't draw. **The listbox animates for 47 frames after the click (≈ 0.78 s) and then stops**: the count is 47 at 3 s and still 47 at 8 s. A control run with the same script minus the click reads 0. Measured on the Theme listbox in Day, the Font listbox in Night at 390 × 844, and the Theme listbox in Sepia under Reduce Transparency.

**The chat idle and a held Thinking** have no `--snap` scene (a reply needs the scripted provider). These headless tests pass in `just check` at `01a1dcc`: `chat_panel::not_animating_with_the_chat_open_and_idle`, `chat::not_animating_while_waiting_for_the_first_piece` (a held Thinking), `chat::no_frames_at_rest_after_stream`, `chat::streaming_lets_the_ios_display_link_rest` and `…_at_60_hz`. So do the other rest tests that slice 13 touched: `headless::not_animating_with_chrome_and_toc`, `theme::not_animating_with_panel_open`, `library::not_animating_in_library_states`, `settings_screen::not_animating_on_settings_screen`, `ai_settings::not_animating_on_ai_settings`, and `preferences::reduce_motion_draws_the_dialog_and_settings_listbox_at_rest_at_once` / `…_the_book_s_surfaces_at_rest_at_once`.

### The simulator: the iOS trees (not VoiceOver)

`Ook iPhone 16 Pro` (iOS 27.2, **402 × 874 pt**: the simulator, not 390 × 844), the signed Debug build of `01a1dcc` (`just sim-signed`, stamp `01a1dcc`), read with `idb ui describe-all`. Its dev library holds public-domain books and fixtures only. Settings › AI and the chat used the made-up `sk-test`: saved, never sent (no Send, and Ask AI only with no passage), then forgotten (*Not set* again). The simulator was shut down after. Listings: [`docs/slice13-walk/ios-trees.txt`](slice13-walk/ios-trees.txt).

| Screen | Golden | Result |
|---|---|---|
| Library | `a11y/library.json` | `library-title`, `library-add` "Add books", `edit-toggle` "Edit library", `library-settings` "Settings", `cover-N` "Open <title>" match, in the golden's new order (heading, Add, Edit, gear; #323). The heading's frame is the new 38 pt Literata, and the buttons are 44 pt targets. Gaps: the containers and the empty `library-status` region aren't listed ([#311](https://github.com/dimaportenko/ook/issues/311)) |
| Edit and the dialog | `a11y/library_edit.json` | `delete-N` "Delete <title>" are 44 × 44 at each cover's top-right, and `edit-toggle` reads "Done". The dialog lists `delete-title`, `delete-message` ("Dracula will be removed from this device."), `delete-cancel` and `delete-confirm`, both 44 high |
| A book page | `a11y/book_page.json` | `chrome-close`, `chapter-label`, `chrome-settings`, `chrome-toc`, `chrome-ask-ai` (all 44 × 44; Ask AI is icon-only, #339), `turn-previous` / `turn-next` and the paragraphs match. **[#310](https://github.com/dimaportenko/ook/issues/310) shows again:** right after the book opens, `chrome-settings` reports the ToC's frame (x 293), until Aa is opened once (then x 246). Gaps: `page-N` and the toolbar aren't listed (#311) |
| Aa | `a11y/reading_settings_panel.json` | Every control key matches: `theme-trigger` (value "Day"), `font-trigger` ("Publisher"), the four steppers with their values, and the This book group (`book-template-heading`, `-status`, `-reset`, the editor). **One element per picker, no chevron element.** The editor reads *TextArea* ([#275](https://github.com/dimaportenko/ook/issues/275), known). The hint below the editor is scrolled out of view, so it isn't listed |
| Aa's listbox | — | `theme-option-day`, `-sepia`, `-night`, each 44 high |
| Settings (narrow) | no narrow golden (`settings_screen_narrow_opens_one_section` covers it) | `settings-back` "Back to library", `settings-title`, `build-stamp`, and the three section rows, 59–60 pt high (#326's 60) |
| Settings › AI | `a11y/settings_ai.json` | All section keys match: *Not set*, then **Key set** with `openai-key-save` (x 244) and `openai-key-forget` (x 307) at separate frames. #310's "Save over Forget" didn't show this time. Then *Not set* after Forget. No list holds the key. The fields read *TextArea* (#275) |
| The chat, idle | `a11y/chat_panel.json` | `chat-title`, `chat-model-trigger` (value `gpt-6-luna`), `chat-close`, the composer `input` "Message", `chat-reset` and `chat-send` match. `chat-empty` "No messages yet." stands in for the golden's messages. The model picker lists `chat-model-option-…` rows, 44 high |

**Not new:** #310, #311 and #275. Nothing else was seen.

### The simulator: the GPU glass (interim evidence, decision 4)

The same build and simulator, screenshotted with `xcrun simctl io booted screenshot`, kept locally and not committed (like the `--snap` set). **The simulator doesn't count for iOS** (`CODING_STANDARDS.md`, hosts): this is interim evidence only. The phone is #329's.

- **The ToC over a page** (Dracula, chapter I), Day, Sepia and Night: the page's text shows through the ToC's glass as a soft blur. That's the Metal backdrop blur, which the CPU snaps only approximate.
- **Aa, and its Theme listbox open**, Day, Sepia and Night: the listbox's glass blurs Aa's rows under it.
- **The delete dialog**, Day and Night: the covers blur behind the card.
- **The chat idle and its model picker**, Day: the picker's listbox is the chat's only real blur (decision 5 as amended). The composer row sits on paper.
- **Settings › AI**, Day, with *Not set* and with *Key set* (the field shows "Replace key", never the key).
- **`SIMCTL_CHILD_RUNE_REDUCE_TRANSPARENCY=1`**, relaunched: the ToC, Aa, the Theme listbox and the delete dialog draw **opaque**, with no text or cover showing through, in the same places. Aa was checked in Day and Night.

The simulator's screen is 402 × 874, not 390 × 844. The 390 × 844 captures are the headless `--snap` set.

### The test loop (decision 6)

`just check` at `01a1dcc` passes: fmt, clippy, the tests, the iOS-simulator build, and the launch-path stack at 288 KB / 512 KB. **The sum of the test binaries' `finished in` is 12.06 s**, against the "about 10 s" budget. `ook-ui`'s `app` binary (478 tests) took **10.62 s** in `just check`. Copied into an empty folder (#337), three runs read **10.58 / 10.06 / 10.18 s**, and in place (69,128 entries in `deps`) **11.19 / 11.64 / 10.19 s**. All of these were under a load average of 80–127 from other apps, so they are upper bounds. #321 left the workspace at 9.1–9.3 s, and slice 13's tickets added tests: #332 read 9.1–9.3 → 9.6–10.3 s, #334 10.0–10.6 s, and #342 ≈ 12.4 s in place. **Over budget, filed as [#348](https://github.com/dimaportenko/ook/issues/348)** (re-read below).

**Re-read on a quieter machine (#348)**, 2026-12-18, 19:52–19:56, at `8bf7732` (`01a1dcc` plus #352's focus rings and #354, so 480 tests in `app`). Built in a fresh worktree, `just prune-deps` first (14,353 entries in `deps`). The 1-minute load average was 5.8–7.3, sampled before each run, not during it, and nothing else was building.

| Reading | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| `app` copied into an empty folder, `finished in` | 8.61 s | 8.58 s | 8.80 s |
| `cargo test --workspace`, sum of `finished in` (`app` in place) | 10.36 s (8.99) | 9.97 s (8.70) | 9.86 s (8.66) |

The `app` binary used 76.3–76.4 CPU-s per run (#321 left it at 68–74). **That is within "about 10 s", with almost no margin**: run 1's workspace sum was 10.36 s, 3.6 % over 10 s, and the `app` binary has ~1.2 s of headroom. So #348 closed with this reading and no test changes. The 12 s readings above were most likely the load; the in-place readings also had 69k `deps` entries against 14k now (#337). The empty-folder readings (10.06–10.58 s then, 8.58–8.80 s now, with 2 more tests) isolate load from the `deps` size, since the folder is the same size in both. Per-test times (`--report-time`, the binary in an empty folder): run in parallel, only `headless::focus_follows_the_page_on_screen_across_turns` is over 1 s (1.13 s; 0.67 s alone, as #321 found). Then come `preferences::the_book_s_and_chat_s_glass_goes_opaque_in_place` (0.97 s; 0.70 s alone; #353's flake), `library::opening_from_a_cover_tap_does_not_turn` (0.96; 0.80 alone) and `paper_and_glass::delete_dialog_holds_contrast_over_a_saturated_cover` (0.89; 0.54 alone). If the next slice pushes the loop over again, a place to look first is the three `delete_dialog_holds_contrast_over_*` tests (parallel times 0.89 s saturated, 0.72 s light, 0.71 s dark: 2.3 s between them; 0.54 s alone for the saturated one, the others not run alone). **Unverified:** this is a guess from names and parallel times, not a check of whether they overlap.

### #318's budgets

| #318 budget | Reading here | Verdict |
|---|---|---|
| Cold launch under 1 s, no keychain call, no eager chat runtime | Device: 94–95 ms warm, 299 ms first after the install; 0 keychain calls; 0 `ook-chat` threads (#302: 87–90 ms) | **pass** ([#329](https://github.com/dimaportenko/ook/issues/329), "Slice 13 (device)", Cold launch) |
| 0 frames and 0 display-link ticks over 10 s at rest: library, page, ToC, Aa, Settings, idle chat, held Thinking | Headless: 0 / 0 on every scene with glass; Aa's listboxes stop 47 frames after the click; the chat idle and a held Thinking by the headless tests above | headless model: **pass**. Device: 0 / 0 on all of them (library, page, Aa and its listbox, delete dialog, Settings, Settings › AI, idle chat, held Thinking); the ToC 5 of 6 runs, one stray (#341): **pass, one flag** ("Slice 13 (device)", Frames at rest) |
| The caret blink recorded separately; no background GPU work | Device: the blink is 2 wakeups every 500 ms; 0.00 GPU impact and 1–4 ms of CPU a minute with the ToC's blur at rest, 12 ms on the library | **pass**, recorded (#340 is the composer's focus hitch, not re-traced) |
| Touch release to the last motion on a turn, ~800 ms, the edge tap's wait recorded | Device: frames stop 560–577 ms after an edge tap's accept (the wait, 501–508.5 ms, recorded apart), 501–515 ms after a swipe, ≤ ~0.6 s after the ToC and Aa open and close | **pass** (#302: 552–577 ms) |
| Hitches over 20 turns and a library fling against the baseline | Device: 0 hitches over 20 turns (H1), 0 over a six-fling library fling (HF) | **pass** (#302's H1: 0) |
| Never continuously redraw stationary glass | Every glass scene reads 0 animating and 0 at-rest frames after `--settle`; a listbox stops after its open | headless: **pass**; device: 0.00 GPU impact and 1–4 ms of CPU a minute with the ToC's blur on screen, and 0 / 0 at rest on every scene above: **pass** |
| ≤ 31 frames for 600 pieces over one virtual second | `markdown_reply_draws_at_most_30_frames_a_second`: 31 at 120 Hz and 60 Hz, before and after | **pass** |
| On the device ≤ 30 frames per 1 s window at 200 pieces/s | Device: 29–30 in every full window after the panel's opening second, 60 s at 200 pieces/s, 3 console runs and a trace (the first window reads 60–64: the panel's open, not counted, #289) | **pass** ("Slice 13 (device)", Streaming) |
| Stop drawing within two frames of the settle | `chat::no_frames_at_rest_after_stream` passes | headless: **pass**; device: the last drawing frame 8.4–9.3 ms after the settle: **pass** |
| p95 view-through-present against 8 ms | `chat_frame_long_reply` (headless model) p95 2.7 → 4.7 ms | Device: p95 13.9–14.0 ms (60 s reply; #302's 20 s reply read 12.9–13.2) | **over, deferred** ([#291](https://github.com/dimaportenko/ook/issues/291) commented, no new issue) |
| Ask AI to the first panel frame within two refresh intervals | Device: the panel's first view run 1.9–3.6 ms after the release, the first present 13.3 ms after it; 5 hitches of 8.3 ms around the open | **recorded** (deferred, [#292](https://github.com/dimaportenko/ook/issues/292)) |
| The first ToC or Aa open's shader warm-up (#318's risk) | Device: the first ToC open had no hitch (45 presents, last at 514 ms; the second open 481 ms) | **pass** ("Slice 13 (device)", TC) |
| Binary size: flag over 256 KiB, ask at 1 MiB (decision 3) | +46.3 KiB macOS, +49.7 KiB iOS | **pass** |
| The test loop, ~10 s warm (decision 6) | 12.06 s workspace, `app` 10.1–10.6 s, under load. Re-read at a quieter time (load 6–7, #348): 9.86–10.36 s workspace, `app` 8.58–8.80 s | **pass, no margin** ([#348](https://github.com/dimaportenko/ook/issues/348)) |
| The walk's captures: 1280 × 900 and 390 × 844 in each theme, compact landscape, Reduce Transparency | [`docs/slice13-walk/regenerate.sh`](slice13-walk/regenerate.sh): 41 PNGs, all at rest, **generated locally and not committed** | done (CPU-drawn; the GPU's are the simulator's and the walk's) |

## Slice 13 (device) at `01a1dcc` (#329)

Measured by an agent on 2026-12-17, 21:33–23:11, and 2026-12-18, 10:48–11:06, following [`docs/agents/device-round-302.md`](agents/device-round-302.md) and `measuring-on-device.md`'s storage rule. Baselines are #302's ("Slice 12. The device round at Rune `47afa67` (#302)"). No real key, no keychain item (the probe refuses every call; every launch printed 0 `REFUSED` lines, and Settings › AI printed only its 2), no network (scripted replies only), no user book.

- **Device:** iPhone 13 Pro (iPhone14,2), **iOS 27.2.1 (24B156)**, 390 × 844 pt at 3×, 120 Hz ProMotion. **Connected over Wi-Fi** (`devicectl`'s "Transport Type: localNetwork"; the only USB device was a MagSafe charger), so impact scores only. Low Power Mode wasn't asked for.
- **Build:** `main` @ `01a1dcc` (every slice-13 build ticket merged) plus the probe stack: #302's three local commits cherry-picked onto it (four conflicts, each resolved by keeping both sides: `panel.rs`, `ai_settings.rs`, `prompt_template.rs`, `chat.rs` and `lib.rs`), and `probe-slice12.patch` in the working tree. Release, `OOK_PROBE`, `OOK_DEV_BUILD=1`, team F2MP7G7FM5. Stamp **`ook: 603167a-dirty`**. `main` is `a1ed93b` now, which changes only docs and `.gitignore`.
- **Rune pin:** `47afa67`.
- **Libraries:** pg1661 at spine 3's start, one per run, plus a 40-book corpus library for the fling (137 MB in all).
- **Changes to the sheet:**
  - **Every tap point has moved since slice 12.** They were re-read on the phone with `a@` (see below).
  - **`devicectl` ignored `timeout`'s TERM** once: a stuck launch ran for 16 min. Every command now runs under `timeout -k 5`, and `free` retries up to 4 times.
  - **The phone locked mid-round** (23:11), and TC's first recording saved empty (4.8 MB, no frames or signposts). The round paused until the user unlocked the phone and set Auto-Lock to Never, then resumed the next morning.
  - **STOP fired twice from failed connections** (Wi-Fi, then the lock), not from storage. Each time a retried reading came back, and STOP was reset. Both are noted in the space log below.

**Where things are on the phone at `01a1dcc`** (390 × 844 pt, from `a@`'s container-space frames):

- **Library:** Add (226, 93), Edit (298, 93), the gear (352, 93), the first cover (99, 265). In edit mode the first cover's delete badge is (161, 161); the dialog's Cancel (239, 478) and Delete (321, 478).
- **Book header:** Close (39, 75), Aa (256, 75), ToC (303, 75), Ask AI (350, 75). The page starts at y 103, and the right edge is (375, 456).
- **Aa panel:** Theme (216, 145) and Font (216, 197). The panel is glass over x ≈ 14–302, so **(40, 700) is inside it** (it focuses the book template editor). Close it with (350, 700).
- **ToC:** rows from y 117, x 20–336. Close it with (378, 600).
- **Settings:** back (37, 91), Reader theme (194, 165), AI (194, 225).
- **Chat:** the composer (159, 743), Send (341, 770), Close (352, 83).
- **Selection:** "deep" is now (180, 299). `H@4000,180,299,250,482,700,600` selects 311 characters.

### Free space (the storage rule)

`S@`'s readings in GB, *important* / **available** (the rule uses *available*). Hitches traces are capped at 1.5 × 0.06 GB/s × their length, and Power and App Launch traces at 1 GB.

| When | Important | Available | Cost | Estimate | Cap | |
|---|---|---|---|---|---|---|
| **S1**, 21:33: the first launch after the probe's install (over #302's clean Debug build; no restart since #302's round was asked for) | 46.04 | **31.13** | | | | |
| before / after **T1** (Hitches, 33 s) | 46.04 / 33.12 | 31.05 / 29.66 | **1.39** | 1.98 | 2.97 | ok |
| before **TC**, first attempt (23:01) | 33.18 | 29.66 | — | 1.92 | | saved empty: the phone had locked; no after-reading (no connection) |
| resume, 10:48 (after the unlock) | 45.72 | **30.88** | | | | |
| before / after **TC** (Hitches, 32 s) | 45.73 / 44.91 | 30.88 / 30.19 | **0.69** | 1.92 | 2.88 | ok |
| before / after **H1** (Hitches, 30 s) | 44.91 / 32.66 | 30.19 / 29.12 | **1.07** | 1.80 | 2.70 | ok |
| before / after **HF** (Hitches, 22 s) | 32.66 / 31.44 | 29.12 / 27.89 | **1.23** | 1.32 | 1.98 | ok |
| before / after **P1** (Power, 75 s) | 31.44 / 31.40 | 27.89 / 27.85 | 0.04 | 1.20 | 1.00 | ok |
| before / after **P2** | 31.40 / 31.40 | 27.85 / 27.85 | 0.00 | 1.20 | 1.00 | ok |
| before / after **P3** | 31.40 / 31.40 | 27.85 / 27.85 | 0.00 | 1.20 | 1.00 | ok |
| before / after **P4** (Power, 75 s, the library) | 31.40 / 30.04 | 27.85 / 26.50 | **1.35** | 1.20 | 1.00 | **over the cap: STOP** |
| a check 28 s later | 30.16 | **26.95** | | | | |

- **Four Hitches traces (117 s: T1, TC, H1, HF) of the six allowed, 4.38 GB in all (0.037 GB/s).** TC's empty first attempt recorded nothing and isn't counted (it cost no space I could read: the connection was gone).
- **P4's stop:** its trace was 5.3 MB on the Mac, yet *available* fell 1.35 GB across it, and the next reading had 0.45 GB of that back. This looks like iOS's own housekeeping during those two minutes rather than the trace, but the rule is the rule: **STOP fired, so L2 (the App Launch trace) wasn't recorded.** The cold launch rests on L1's in-process readings.
- **Restart:** the phone wasn't restarted between #302's round (which ended at 27.24 GB) and this one. S1 read 31.13 GB.
- Each trace was exported, read and deleted on the Mac before the next one. None is left.

### Cold launch (L1)

| Launch | process-start → first view run | → `app()` | `ook-chat` threads at 1 s | keychain calls |
|---|---|---|---|---|
| First after the install (S1's `s0`) | **299.4 ms** | 129.8 ms | — | 0 |
| la1 / la2 / la3 | **94.3 / 94.9 / 95.0 ms** | 51.1 / 48.8 / 50.2 ms | **0 / 0 / 0** (10–11 threads; only `ook-library` named) | **0 / 0 / 0** |

**Pass: < 1 s**, 0 keychain calls, no chat runtime. That's +5–8 ms on #302's 87–90 ms (cause not traced). The present follows the first view run by up to a frame (8.3 ms). L2 wasn't recorded (the stop above).

### Streaming with glass present (C1–C3, T1)

The plan: open, select 311 characters, dismiss the menu, Ask AI, then **a 60 s scripted reply at 200 pieces/s** (`long,200,60`). The budget counts the stream only, not the panel's opening second (#289).

| Row | C1 / C2 / C3 |
|---|---|
| Polls per 1 s window (`chat-polls-per-s`) | **first window 60 / 63 / 64** (the panel's ~0.5 s open at 120 Hz), then **29–30 in every full window** |
| Drawing frames per window (`chat-windows`) | 29–30, mean 29.8; 1,790 / 1,790 / 1,791 drains for 12,000 pieces |
| Polls over the reply | 30.4/s (1,821–1,826 in 60 s, of which 32–36 draw no piece) |
| Drain gaps (frame clock, 0.1 ms bins) | **33.3–33.7 ms in 1,782 / 1,781 / 1,785** of 1,789–1,790; 1 / 2 / 0 at 34.8–35.2 ms; 6 / 6 / 5 at 39.5–43.7 ms |
| Piece → view run | p50 18.3–18.4, **p95 33.4**, max 43.8–48.4 ms |
| CPU per drawing frame ([#291](https://github.com/dimaportenko/ook/issues/291), against 8 ms) | p50 10.4–10.5, **p95 13.94–13.99**, max 17.3–19.0 ms |
| Last drawing frame after `chat-settled` | **8.9 / 9.3 / 8.4 ms**, then none |
| Ask AI → the first panel view run ([#292](https://github.com/dimaportenko/ook/issues/292)) | 3.0 / 3.6 / 1.9 ms after `chat-ask` (the release) |

- **T1** (Animation Hitches, 33 s, a 20 s reply; `.trace` 207 MB). Presents per 1 s from the Ask AI tap: **[63, 30, 30, 29, 30, 30, 30, 30, 29, 30, 30, 30, 30, 30, 29, 30, 30, 30, 30, 29, 5]**. The last present is 20.15 s after the tap, at the settle, and nothing follows it until the recording's last 0.3 s (9 presents at 25.2–25.5 s after the tap, as the recording ends).
- **Hitches in T1:** 9. Four came during the selection and its menu, before the tap. Five of 8.3 ms came 47–105 ms after the Ask AI touch-down, around the panel's open. None came while streaming.
- **The first present after the release** came 13.3 ms after it. Presents alone don't say which frame first shows the panel. #302 read one 12.5 ms hitch at 0.11 s.
- **Verdict: ≤ 30 in every full window after the panel's opening second, pass** (console and trace), at the stream's full 60 s. Frames stop within two frames (16.7 ms) of the settle: **pass**. #291's p95 (13.9–14.0 ms, up from #302's 12.9–13.2 with a 3× longer reply) and #292 are **recorded**: both are deferred and over budget, and nothing new is filed. This reply is 60 s against #302's 20 s, so the two p95s aren't strictly comparable.
- **Glass against solid:** no streaming budget slipped, so the `DEVICECTL_CHILD_RUNE_REDUCE_TRANSPARENCY=1` comparison wasn't needed. The chat's controls over the messages are the flat composite (decision 5, amended), and its one real blur is the model picker's listbox, which stays closed while streaming.

### Frames at rest (R): `q@` from the input, 16 s windows, 3 runs

**Every row passes at 0 / 0 except the ToC: 5 of 6 runs at 0 / 0, one with a stray (below).** "Frames stop" below, and in the verdicts, is counted from the turn's **accept** (the edge tap's wait is recorded separately).

"Last" is the input's last main-thread wakeup in ms. After it the window reads 0 unless stated.

| Row | Last wakeup (ms) | Budget |
|---|---|---|
| A still page (from the cover tap) | 310.1 / 326.0 / 324.0 | 0 / 0: **pass** |
| The library (after Close) | 179.3 / 177.8 / 175.7 | **pass** |
| Settings (the gear) | 164.2 / 163.0 / 160.6 | **pass** (3 of 3; [#341](https://github.com/dimaportenko/ook/issues/341)'s stray didn't show) |
| Settings › AI | 199.4 / 198.2 / 195.9 (2 `REFUSED` at the tap; none at launch) | **pass** |
| The Aa panel (open) | 602.3 / 595.6 / 607.0 | **pass** |
| Its Font listbox (open) | 887.9 / 881.1 / 876.0 | **pass** |
| … the listbox closed (a tap beside it) | 372.0 / 381.8 / 376.7 | **pass** |
| The Aa panel closed (350, 700) | 168.5 / 165.3 / 168.9 | **pass** |
| **The ToC (open)** | 574.4 / **578.5, then 12 wakeups at 12,514.7–14,271.3** / 579.7; three more runs 586.0 / 590.9 / 573.7 | **5 of 6 at 0 / 0**; one stray (below) |
| The ToC closed (378, 600) | 159.2 / 163.2 / 164.5 | **pass** |
| The delete dialog (open) | 887.2 / 887.9 / 892.1 | **pass** |
| … Cancel (back to edit mode) | 455.2 / 455.9 / 460.3 | **pass** |
| The chat panel idle (Ask AI, no selection) | 558.8 / 571.3 / 559.4 | **pass** |
| **A held Thinking** (a selection, Ask AI, the first piece held 25 s: `long,200,5,25000`) | 569.2 / 568.7 / 581.4 | **pass** |

- **The ToC's stray (rt2):** the window from the ToC's open ran its 67 wakeups to 578.5 ms. Then, **12.5–14.3 s after the open, came 12 wakeups in six pairs** (12,514.7 / 12,529.5, 12,938.4 / 12,950.4, 13,022.3 / 13,033.7, 13,388.5 / 13,396.1, 13,788.1 / 13,804.5, 14,263.5 / 14,271.3), with no probe line near them. It's not the reclaim's shape (one burst of 2–3 at ~10.3 s). It didn't repeat in five more runs. A wakeup is an upper bound on a frame, not a frame, and no trace was running. It is added to [#341](https://github.com/dimaportenko/ook/issues/341) (the same class: a stray at rest in 1 of N runs).
- **The reclaim burst** didn't show in any window this round (no selection window was measured).
- **The caret blink, separately** (rk1–rk3: the composer focused at 7 s, a 10 s window from 8.5 s). **Two wakeups every 500 ms**, a pair 1–1.5 ms apart (… 582.6 / 583.4, 1,082.7 / 1,084.1 …): 42–50 wakeups in 10 s. That is lighter than #250's ~12-wakeup bursts. Beside the blink: one extra pair in each run (at 1.90, 1.90 and 2.06 s into the window, ~3.4–3.6 s after the tap) and, in rk1 only, 8 wakeups at 2.33–2.46 s. All of these are during or after the keyboard's rise. The focusing tap's hitch (#340) wasn't traced again.

### Frames stop after a turn (E2), and the swipe

`e1`–`e3`: two edge taps at (375, 456) 5 s apart, then a forward swipe.

| Reading | e1 / e2 / e3 | Budget |
|---|---|---|
| Release → the view run that starts the slide (the wait, recorded) | **507.6, 508.5 / 501.7, 508.5 / 508.2, 501.3 ms** | recorded. Two of six read 508.5 ms, **0.1 ms over the 508.4 ms line** (516.7 − one frame); the present is H1's |
| 0 frames during the wait | `polls_while_held 2` in all six | **pass** |
| Last wakeup after the accept | **568.5, 568.6 / 565.9, 576.7 / 560.1, 567.9 ms** (1,068–1,085 ms after the release, the wait included) | ~800 ms from the turn's start: **pass** |
| A swipe: last wakeup after the lift (accept) | **514.5 / 502.1 / 501.0 ms**, released at −1,468 to −1,642 pt/s | ≤ ~800 ms: **pass** |

### The traces: TC (the first ToC open), H1, HF

Each was recorded with `--launch` and Points of Interest. Presents are Ook's `metal-command-buffer-frame-assignment` rows with `has-present 1`.

| Trace | Reading | Verdict |
|---|---|---|
| **TC**: the ToC opened, closed, opened, closed, then Aa the same, 3 s apart; 32 s (115 MB) | **The first ToC open: no hitch.** It presented 45 frames, the last 513.9 ms after the tap, and its largest gap is 31.3 ms. The second open presented 45, last at 481.1 ms, largest gap 26.0 ms. Aa's first and second opens: 46 and 45 presents, last at 523.3 and 490.3 ms. Each close: **2 presents, the last 88–95 ms after the tap**. The trace's only hitch is one 8.3 ms "app update" at launch (1.31 s). | **No shader warm-up hitch on the first blur**; the first open runs ~33 ms longer than the second. Frames stop ≤ ~800 ms after every open and close: **pass** |
| **H1**: 20 edge-tap turns 1 s apart, 30 s (187 MB) | **0 hitches**, 1,123 presents. **0 presents 40–495 ms into every wait.** Release (the touch-down signpost + 80 ms) → the first slide present: **508.8–518.1 ms; 14 of 20 within 516.7 ms** (6 over by ≤ 1.4 ms: 516.8, 516.9, 517.5, 517.7, 517.8, 518.1) | hitches: as #147 and #302 (0), **pass**. The wait is recorded. #302 read 16 of 20 within, 4 over by ≤ 2.0 ms; within a frame, the same flag as #302's |
| **HF**: the library fling, 40 books, three fast flings up then three down (500 pt over 100 ms each), 22 s (194 MB) | **0 hitches during the flings**; the trace's one hitch is at launch (1.31 s, 8.3 ms). 1,079 presents. Each fling's longest present gap is 16.2–35.1 ms. The first flings each way scroll on to the next fling (2.5 s); the third each way stops 904–905 ms after its touch-down | **pass**: no hitch over the fling |

### Power at rest (P1–P4): no background GPU work

Power Profiler, 75 s per trace, read over trace time 8–68 s: Ook's `ProcessSubsystemPowerImpact` rows and its CPU time (`ProcessCPUUsage`). On Wi-Fi with a MagSafe charger, so these are impact scores, not drain.

| Row | GPU impact (mean, max) | CPU impact | Display impact | Ook's CPU over the 60 s |
|---|---|---|---|---|
| **The ToC open over a page** (the real backdrop blur, at rest), P1 / P2 / P3 | **0.00, 0.00** in all three | 0.00 (max 0.1) | 3.9–4.0 | **4 / 1 / 3 ms** |
| **The library at rest** (glass header, the flat composite), P4 | **0.00, 0.00** | 0.06 (max 1.0) | 3.9 | **12 ms** |

**Pass: no background GPU work** with the blur on screen, and 1–12 ms of CPU a minute (#302's still page read 1–3 ms). A streamed reply's power wasn't re-read this round (#302: GPU ~6.1).

### Binary size (iOS)

`01a1dcc`'s clean Release `Ook.app/Ook` (the build installed at the end) is **63,146,912 B signed**, and **63,004,536 B** with the signature removed (`codesign --remove-signature` on a copy). Ticket 6 (#328, above) read **63,004,288 B** for the same commit unsigned (`CODE_SIGNING_ALLOWED=NO`): **+248 B**, the ±200 B one build of the same code shows against another. The signature is 142,376 B. Against `32ed569` it is #328's **+49.7 KiB: under the 256 KiB flag**.

### After the round

- `OOK_PROBE_CLEAN` removed `com.dimaportenko.ook.dev/probe` (`cleaned probe dir: Ok(())`); no `.dev/probe` entry is left.
- **A clean `main` Release build was installed over the probe build** (never uninstalled). It is `01a1dcc` from a detached worktree, with no `OOK_DEV_BUILD`; `main`'s `a1ed93b` changes only docs. A Release build prints no stamp, and its launch printed no probe line.
- That one check launch opened the app's own library, as the user's next launch would: `com.dimaportenko.ook/`'s `-wal` and `-shm` are dated 11:06. Nothing else was written there.
- Ook was left not running. The seeded `.dev` library stays.
- The phone needs **a restart** (Instruments' data), and Auto-Lock needs to go back from Never. Asked of the coordinator.

### Verdicts in one place

- **Pass:**
  - cold launch: 94–95 ms warm, 299 ms first after the install; 0 keychain calls, 0 `ook-chat` threads;
  - streaming at 200 pieces/s for 60 s: 29–30 in every full window after the panel's opening second, console and trace;
  - frames stop 8.4–9.3 ms after the settle;
  - frames at rest on the library, a page, Aa and its listbox, the delete dialog, Settings, Settings › AI, the idle chat and a held Thinking;
  - frames stop after the ToC and Aa open and close, and after a turn (560–577 ms after an edge tap's accept, 501–515 ms after a swipe);
  - 0 frames in the edge tap's wait;
  - hitches: 0 over 20 turns, 0 over the library fling;
  - no background GPU work with the ToC's blur on screen;
  - iOS binary: the same as #328's.
- **The first ToC open:** no hitch. It runs ~33 ms longer than the second open (514 against 481 ms to the last present).
- **Flagged, added to [#341](https://github.com/dimaportenko/ook/issues/341):** the ToC's rest window had 12 stray wakeups at 12.5–14.3 s in 1 of 6 runs.
- **Flagged, not filed (pass within a frame):** the edge tap's present in H1: **14 of 20 within 516.7 ms (70 %), 6 over by ≤ 1.4 ms** (516.8–518.1 ms). It went **from 16 of 20 (#302: 80 %, 4 over by ≤ 2.0 ms) to 14 of 20**; #265 read 57 of 60 (95 %). The view run (E2) reads 501.3–508.5 ms, two of six at 508.5, 0.1 ms over the 508.4 ms line. **No issue filed:** every miss is within one frame (8.3 ms) of the budget, none is over by a visible amount, the count moved by two between two rounds on different builds, and 0 frames draw in any wait. A third round that reads below 14, or a miss over 8.3 ms, would warrant one.
- **Recorded, not budgets here:** the caret blink (2 wakeups every 500 ms, plus a few extras after the keyboard rises); [#291](https://github.com/dimaportenko/ook/issues/291) (p95 13.9–14.0 ms, over 8 ms, deferred); [#292](https://github.com/dimaportenko/ook/issues/292) (the first present 13.3 ms after the release; 5 hitches of 8.3 ms around the panel's open).
- **No budget over its limit**, so no new `needs-triage` issue, and no glass against solid comparison was needed.
- **Not measured:** L2, the App Launch trace (P4's storage stop); Low Power Mode (60 Hz), as in #302; VoiceOver (paused).

## #197: covers and images decoded at the size drawn (without the phone)

Measured by an agent on 2026-12-19 for [#197](https://github.com/dimaportenko/ook/issues/197), on an Apple M1 Pro, main `00b1a5a` against the branch `ticket-197-decode` (its code before the last three-line change, which refuses a header with no pixels), both built in the same worktree. Other agents were building throughout (load 6–29), so the timings are upper bounds; compare main with head only. **The iPhone readings (the library's footprint after scrolling 20 covers, a fresh book's first open on its cover) are not taken: the phone wasn't lent this round.** They're left for the next device round, re-measured as #186 did.

**What changed.** A JPEG is decoded by zune-jpeg's reduced IDCT at the fewest eighths of its size, up to a half, that still cover the drawn size (bumped 0.5.15 → 0.5.17 for it), or whole when a half wouldn't cover it. A PNG is read a row at a time. Either is shrunk by a row-streaming Catmull-Rom (`ook-layout/src/shrink.rs`, `image`'s weights), with no crop copy and no float copy of the image. GIF, WebP, interlaced PNG and progressive JPEG still decode whole, under `MAX_ALLOC`.

**Covers drawn now** (slice 13's grid, #323): an iPhone 13 Pro in portrait, two columns of 168.33 × 253 pt, is **505 × 759 px** at 3× (read from a headless library at 390 pt); a Mac's default 900 pt window, five columns of 145 × 217.6 pt, is **290 × 435 px** at 2×. `MAC_CELL` and `PHONE_CELL` (`ook-layout`'s tests) now say so; #110's were 321 × 482 and 513 × 770.

### One decode, by the counting allocator

The `layout` test binary's allocator counts each thread's live bytes, its peak, and the bytes asked for in blocks of 1 MiB or more (#186's "large" churn, which the allocator keeps dirty after it's freed).

| Decode | main: peak / large | head: peak / large |
|---|---|---|
| `two-tone-large.jpg` (1600 × 2400) into 160 × 240, fitted / filling | 17.0 / 16.8 MB, 22.0 / 27.8 MB | **0.83 / 0 MB**, 0.83 / 0 MB |
| `two-tone-large.png` (1600 × 2400) into 160 × 240, fitted / filling | 17.0 / 16.8 MB, 22.0 / 27.8 MB | **0.51 / 0 MB**, 0.51 / 0 MB |
| The corpus's 63 covers at 505 × 759: mean peak, max peak; large a decode | 17.5, 36.8 MB; 23.8 MB | **3.7, 7.3 MB; 3.2 MB** |
| … at 290 × 435 | 12.4, 31.0 MB; 17.1 MB | **1.8, 3.4 MB; 0.1 MB** |
| The 20 books below at 505 × 759: large in all, a decode | 648.8 MB, 32.4 MB | **60.6 MB, 3.0 MB** (1.5 MB of each is the kept raster) |
| … their decode time on the Mac (release), summed | 608 ms | **164 ms** |
| The corpus's slowest cover | 58.9 ms | **23.2 ms** |

`images::one_decode_holds_memory_for_its_drawn_size_not_the_image_s` pins the bound: at most 6.25 × the drawn raster's bytes (the head's JPEG is at 5.7 ×, 6.9 × if zune's reduced planes are held through the shrink; its PNG at 3.4 ×; main's 113 ×).

### A 20-cover library, headless

20 public-domain books from `corpus/` (the 12 Standard Ebooks, `pgimg-1342`, `pgimg-11`, `pgimg-84`, `pg-1661`, `pg-84`, `pg-11`, `pg-1342`, `pg-2701`), imported with the `ook-core` example. `ook-macos --features devtools --snap … --scene library --settle --size 390x3200 --scale 3`: a window tall enough to show all 20 covers at the iPhone's cell, so every cover is decoded once (a scripted scroll outruns the decode worker on the headless clock: most covers never landed). `/usr/bin/time -l`, debug builds, alternating, three runs:

| | main | head |
|---|---|---|
| peak memory footprint | 368.0 / 365.6 / 364.5 MB | **316.9 / 321.3 / 317.4 MB** (−47 MB) |
| wall time | 2.40 / 2.11 / 2.12 s | 3.40 (load 29) / 1.08 / 1.08 s |

The footprint includes the 1170 × 9600 px headless frame, the same in both. All 20 covers are drawn in both snaps.

### The first open on a cover, headless

`first_open::first_open_pgimg_1342_fresh` (release, the binaries copied, alternating, three runs): **84.7–86.5 ms → 62.3–64.1 ms**, the raster step 69.6–70.2 → 47.3–47.4 ms. It's #180's row; the budget is 300 ms. The phone's 147–151 ms (#186), 81 ms of it the cover, is for the next device round.

### Goldens and drift (the tolerance)

- **No golden moved.** `golden::image_page` (seven PNG and SVG figures) is byte-identical to its golden: it also passes at `channel: 0, max_fraction: 0`. Nothing was re-blessed.
- **Covers** have no golden, so the corpus sweep compares each JPEG cover with the same cover decoded whole (handed over as a lossless PNG, so it's shrunk from its full size). Over 120 decodes: mean 1.13 levels a colour channel, 12.7 % of channels over 2; the worst cover is pg-16's cloth weave at 290 × 435 (mean 6.98). Side by side at 2–3× zoom, pg-16, pg-730 and pgimg-1342 look the same. `corpus_covers_decode` now asserts a mean ≤ 2 and a worst cover ≤ 10. A crop sampled half a pixel off (an early version) read 4.03 and 18.7. `images::a_reduced_jpeg_decode_samples_where_the_whole_one_does` is the fast guard: at most 16 levels against the whole decode at the red-blue edge, 77 with the crop rounded.

**Review round 1.** A reduced decode is rounded up to whole pixels (`ceil(W·n/8)`), so its last column and row hold less than a pixel of picture. An EXIF turn that brings them to the origin moved the crop by up to a reduced pixel: the reviewer read orientation 3 on a 1801 × 1203 JPEG at a mean of 2.80 from main. The crop now moves with it. On the 401 × 603 fixture, all eight orientations are 37–39 at worst from the whole decode (JPEG's chroma at the colours' edges), against 72–200 without the move. A lossless JPEG is decoded whole, decided from its header, and a failed reduced decode no longer retries whole. The corpus sweep reads the same after the round: mean 1.13, worst 6.98.

### Test time and binary sizes

- `just check`: green. The test binaries copied into empty folders, alternating, three runs (the worktree's `target/debug/deps`: 27,929 entries; `notices` skipped in both, since one of the two always disagrees with the worktree's `Cargo.lock`): `layout` 1.62 / 0.86 / 0.88 s → 1.54 / 0.87 / 0.86 s, `app` 10.35 / 8.86 / 8.59 s → 10.02 / 8.09 / 8.23 s.
- **Release sizes: over the 256 KiB flag on both platforms.** `ook-macos`: 67,732,704 → 68,056,704 B (**+324,000 B, +316.4 KiB**). iOS `Ook.app/Ook` (Release, `generic/platform=iOS`, `CODE_SIGNING_ALLOWED=NO`): 63,025,168 → 63,346,600 B (**+321,432 B, +313.9 KiB**). It's all zune-jpeg 0.5.17: main with only the bump is 68,120,688 B on macOS (+388 KB), and this change's own code nets −64 KB (`image`'s resize and JPEG glue drop out). By symbol on macOS: `zune_jpeg` +320 KB, `image` −83 KB, `ook_layout` +17 KB.

## Slice 14 (without the phone) at `1cb6595` (#365)

Measured by an agent on 2026-12-20, 03:07–04:00. The commit is `main` at **`1cb6595`**: every slice-14 build ticket (#360–#364, PRs #368–#372). The "before" is **`25a7995`**, the commit before ticket 0 (#358). Rune is `47afa67` at both. Spec: #359 §1 and "Performance and device evidence".

- **Machine:** Apple M1 Pro (10 cores), macOS, two worktrees (`ook-365` on `1cb6595`, `ook-365-base` on `25a7995`, removed after), each with its own `target/` copied warm. `corpus/` was linked in from the main checkout.
- **Load:** the 1-minute load average was **18–40** during the Release builds and `just perf` (other agents and Spotlight), 7–39 during `just corpus` (per run below), and 6–33 across the test-loop readings. Nothing of ours ran beside a measurement (`pgrep -f 'cargo|xcodebuild|rustc'` was empty before each one). **Timings are upper bounds: compare base with head, not with other rounds.** Builds ran under `nice -n 10`; timed runs did not.
- **No real Mac window, no device, no key, no keychain, no user book.** Headless runs use Rune's memory store. The simulator's library is public-domain books only (below).

### Binary sizes (decision 3: flag over 256 KiB per platform, ask at 1 MiB)

Release, #306's commands: `cargo build --release -p ook-macos`, and `xcodebuild -configuration Release -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO` (`Ook.app/Ook`). Both commits were built on this machine.

| Binary | `25a7995` | `1cb6595` | Growth | vs 256 KiB |
|---|---|---|---|---|
| macOS `ook-macos` | 68,055,216 B | **68,197,280 B** | **+142,064 B (+138.7 KiB)** | under |
| iOS `Ook.app/Ook` | 63,345,024 B | **63,484,312 B** | **+139,288 B (+136.0 KiB)** | under |

Slice 14 as a whole is about +139 KiB on each platform, about half the flag. The tickets' own readings were +30 to +34 KiB (the counter, #360/#361), +3 KiB (#364) and +17 / +12 KiB (#363), against different `main`s; the scrubber's ticket (#362) is the rest. **No flag.** Both base sizes equal the ones #368 recorded.

### `just perf`, before and after

`just perf` (release, `--ignored`, skipping `corpus_`, `rune_gap_`, `live_` and `snap_`, keys unset) once at each commit, in its own worktree with the same `corpus/`. The test makes three runs where it has them. Load average 24–27 when each started.

| Test | `25a7995` | `1cb6595` | Budget |
|---|---|---|---|
| `first_open_pg1661_spine_3` | 49.1 / 45.9 / 44.7 ms | 46.3 / 49.3 / 46.9 ms | < 300 ms: pass |
| `first_open_pg1661_spine_3_humanist_150` | 49.8 / 42.6 / 41.3 ms | 52.5 / 42.1 / 42.9 ms | < 300 ms: pass |
| `first_open_eliot_poetry_humanist_150` | 88.6 / 82.9 / 77.4 ms | 86.6 / 83.4 / 79.1 ms | < 300 ms: pass |
| `first_open_pgimg_1342_illustration` | 71.6 / 68.0 / 66.4 ms | 78.1 / 74.5 / 67.1 ms | < 300 ms: pass |
| `first_open_pgimg_1342_fresh` | 69.1 / 66.3 / 63.5 ms | 84.8 / 72.3 / 63.8 ms | < 300 ms: pass |
| `first_open_wasteland_otf_obf` | 39.1 / 22.4 / 23.5 ms | 24.6 / 31.8 / 28.1 ms | < 300 ms: pass |
| `typography_change` font size up / down (pg1661, 3 runs) | 41.3 / 43.4 / 33.7 ms; 40.3 / 34.9 / 33.9 ms | 47.3 / 34.9 / 33.7 ms; 37.2 / 38.5 / 33.9 ms | < 250 ms (#207): pass |
| `theme_change` → Night / → Sepia | 3.8, 3.1, 2.9 / 7.7, 3.2, 3.0 ms | 4.7, 4.3, 2.9 / 4.0, 3.3, 2.9 ms | record |
| `layout_time_machine_longest_chapter` / `layout_red_headed_league`, first run | 23.3 / 29.1 ms | 27.9 / 26.8 ms | 200 ms: pass |
| `restyle_pg1661_spine_3`, restyle (median of 21) | 15.98 ms | 16.09 ms | record |
| `markdown_reply_draws_at_most_30_frames_a_second` | 31 at 120 Hz, 31 at 60 Hz | 31 at 120 Hz, 31 at 60 Hz | ≤ 31: pass |
| `chat_frame_long_reply` (headless model, 90 frames) | median 1.06, p95 2.61, max 39.4 ms | median 1.05, p95 4.18, max 41.6 ms | record |
| `a11y_tree_after_turn`, pg1661 sp 3 / Eliot p. 10 | 36 nodes, 108 µs / 36 nodes, 70 µs | 37 nodes, 113 µs / 37 nodes, 77 µs | flag > 4 ms: not flagged |
| `count_book_time_machine`, phone 390 × 707 (163 pages) | — | 95 / 84 / 83 ms | record |
| `count_book_time_machine`, Mac 1280 × 760 (86 pages) | — | 79 / 78 / 78 ms | record |
| `count_book_pg1661`, phone 390 × 707 (547 pages) | — | 245 / 218 / 216 ms | #359 §1: 227–231 ms (390 × 695, 554 pages): **0.95–1.06×** |
| `count_book_pg1661`, Mac 1280 × 760 (295 pages) | — | 201 / 199 / 199 ms | §1: 224 ms (294 pages): **0.89×** |

- **The first open and the typography change are unchanged:** every run at both commits is under budget, with run-to-run spread larger than any difference (`pgimg_1342_fresh`'s first run is 84.8 against 69.1 ms, the first, cold run at 24–27 load; its second and third are 72.3 / 63.8 against 66.3 / 63.5). The counter starts only after the page is drawn and 1 s of quiet, so these tests (which never wait that long) can't see it.
- The a11y node count rose by one (36 → 37): the folio button (#363). `chat_frame_long_reply`'s p95 moved 2.61 → 4.18 ms on one run each, as at slice 13 (2.7 → 4.7): a CPU-drawn model under load, not the phone's reading.

### `just corpus`: the count sweep (`corpus_count_every_book`)

`cargo test --release -p ook-layout --test layout -- --ignored --nocapture corpus_count` (the `corpus_count_*` half of `just corpus`; the corpus was already fetched, so the download step wasn't run), three runs. Every one of the 69 books counts at both viewports (390 × 844 and 1280 × 800) with no panic and **0 disagreements** between the counter's path and a laid-out chapter. Load average at each run's start and end: 39 → 23, 23 → 18, 18 → 7.

| Run | Pages | Time (both viewports) | Median book (390 / 1280) | Slowest book | Slowest chapter |
|---|---|---|---|---|---|
| 1 | 67,249 | 38.0 s | 143 / 139 ms | `idpf-mahabharata` 3.09 s at 390 × 844 | `idpf-childrens-literature` `EPUB/s04.xhtml`, 122 ms |
| 2 | 67,249 | 37.4 s | 140 / 137 ms | `idpf-mahabharata` 3.02 s | same, 120 ms |
| 3 | 67,249 | 37.8 s | 143 / 140 ms | `idpf-mahabharata` 3.06 s | same, 121 ms |

One viewport is 18.5–19.3 s, against §1's 21.4 s for the whole corpus at 390 × 695 (a different viewport and a load of 18–35); §1's median book was 145 ms, and the 90th percentile 628 ms (here 471–494 ms).

**Against #359 §1, book by book** (390 × 844 here against §1's 390 × 695; Mac 1280 × 800 against 1280 × 760). The page counts differ with the viewport; the times follow the text:

| Book | §1, 3 runs | Here, 3 runs (390 × 844) | Ratio | Here (1280 × 800) | §1 (1280 × 760) |
|---|---|---|---|---|---|
| `pg-1661` | 227 / 230 / 231 ms | 214 / 208 / 212 ms | 0.92× | 203–206 ms | 224 ms |
| SE Moby-Dick | 545 / 549 / 576 ms | 544 / 536 / 544 ms | 0.97× | 522–533 ms | 565 ms |
| SE Crime and Punishment | 490 / 491 / 493 ms | 494 / 486 / 486 ms | 1.0× | 471–479 ms | 465 ms |
| `pgimg-1342` | 298 / 302 / 328 ms | 305 / 273 / 300 ms | 0.95× | 265–268 ms | 282 ms |
| SE Eliot, *Poetry* | 68 / 68 / 69 ms | 64 / 63 / 63 ms | 0.92× | 60–61 ms | 65 ms |
| `pg-2600` (War and Peace) | 1.25 / 1.25 / 1.26 s | 1.18 / 1.16 / 1.18 s | 0.93× | 1.13–1.15 s | 1.23 s |
| `pg-100` (Shakespeare) | 2.36 / 2.39 / 2.41 s | 2.29 / 2.25 / 2.26 s | 0.95× | 2.22–2.25 s | 2.35 s |
| `idpf-mahabharata` | 3.10 / 3.10 / 3.17 s | 3.09 / 3.02 / 3.06 s | 0.98× | 3.00–3.05 s | 3.03 s |

**No book is over 2× its §1 reading** (the highest is 1.0×; the machine was under a load of 7–39). The estimate for the phone (×2 to ×3.5) stands for #366: pg1661 0.4–0.75 s, War and Peace 2.3–4.1 s, pg-100 4.5–7.9 s, Mahabharata 6.1–10.8 s.

**One flag, a chapter, not a book: `idpf-childrens-literature` `EPUB/s04.xhtml` counts in 120–122 ms at 390 × 844 (129 ms in #369's run).** §1 named 56–78 ms as the slowest chapters (Eliot's `poetry.xhtml` at 56–58 ms, `idpf-linear-algebra`'s at up to 78 ms), so this one is **1.6× the highest and 2.1× Eliot's**. §1 didn't list it. The whole book is 220 pages in 124 ms (a median book), so it's the book's one heavy chapter, and the count runs on its own thread at utility QoS, where nothing waits on a chapter (a typography change, a jump and a raster are on the layout worker). It matters only for the cost of cancelling: a count cancelled mid-chapter wastes up to 120 ms on the Mac, about 0.25–0.4 s on the phone (§1 said ≤ ~80 ms). Not investigated further. If #366 reads a long wait for the count to stop, this is the chapter to look at.

### Headless frames at rest, with the scrubber shown

`ook-macos --features devtools --snap … --settle` at `1cb6595` (`docs/slice14-walk/regenerate.sh`), *War and Peace* at spine 100, reading Rune's `animating frames` and `at-rest frames`. **All 29 scenes read `animating frames 0, at-rest frames 0`:**

- the scrubber hidden (`book`), shown (`book-scrubber`) and dragged (`book-scrubber-drag`, the bubble), each in Day, Sepia and Night, at 1280 × 900 and 390 × 844;
- shown and dragged in compact landscape (844 × 390), each theme;
- shown under `--prefer reduce-transparency` (Mac Day, phone Night), dragged under it (phone Night);
- shown (Mac Day) and dragged (phone Night) under `--prefer increase-contrast`.

**The folio tap and a scrub jump, by `--script`** (1280 × 900, Day; the script waits for the page, clicks `folio`, then clicks the track at x 1000). A script forces every frame, so "at-rest frames" is what a real window wouldn't draw (264 of 301); **`animating frames` is the reading, and it stops:**

| Script | `--at 3` | `--at 8` |
|---|---|---|
| Control (waits for the page only) | 0 | 0 |
| Folio click (scrubber shown) | 47 | 47 |
| Folio click, then a track click (the jump, the scrubber hides) | 36 | 36 |

47 frames at 60 fps is 0.78 s from the click to the last animating frame, **inside "frames stop ≤ ~800 ms" with 20 ms to spare**, and the same 47 as slice 13's listbox (a timed overlay curve plus Rune's own settle). From spine 20 the jump lands on the chapter at 85 % of the track (the snap's clock never lets the counter land, so by chapter): `CHAPTER VIII`, where the control stays on `CHAPTER XIX`. **The device reading is what counts:** the 47 frames come from a script that forces 60 fps on a virtual clock, not from a display link. **Frames at rest with the count landed and the scrubber shown are not measured by any snap:** a scene's clock never lets the counter land, so every capture above is by chapter and uncounted, and a scene can't cheaply be made to land it. That case rests on the headless tests, which pass in `just check` at `1cb6595`: `scrubber::the_scrubber_rests_at_0_frames` (shown after its fade, mid-drag, after ⌥⌘G, →, Page Down, Home and Escape), `counting::counting_draws_no_frames_until_it_lands` (0 animating frames while it counts, one view run when it lands, then at rest) and `counting::a_memory_warning_restarts_the_count`. Counted-and-shown at rest is left to #366's device reading ("Frames at rest", with the scrubber shown).

### The simulator (interim evidence; the simulator doesn't count for iOS)

`Ook iPhone 16 Pro` (iOS 27.2, **402 × 874 pt**, not 390 × 844), the unsigned Debug build of `1cb6595` (`just check-ios`), stamp `1cb6595-dirty`: the tree was dirty only by a throwaway, uncommitted landscape hook in `SceneDelegate.swift` (reverted). Its dev library is public-domain books only; *War and Peace* was added from the corpus. Screenshots kept locally (`docs/slice14-walk/sim-*.png`, ignored), taken with `xcrun simctl io booted screenshot`. Taps and the thumb's drag came from the committed tap probe; the book is mid-book and counted (`1929 of 2982 · 7 left in chapter` in portrait, `1523 of 4294 · 6 left in chapter` in landscape). The simulator was shut down after.

- **The scrubber shown, 402 × 874,** Day, Sepia and Night: the group sits on glass over the page's last lines, with the thumb and the filled track in the accent; the folio below it is in accent ink.
- **The bubble, mid-drag,** each theme: `Page 1543 of 2982` over the chapter label, centred above the thumb, inside the group's ends, with the page's lines blurred through both the group and the bubble. The page didn't move.
- **Landscape (874 × 402),** each theme, shown and mid-drag: the group clears the 47 pt side insets and sits above the folio.
- **`SIMCTL_CHILD_RUNE_REDUCE_TRANSPARENCY=1`:** the group and the bubble draw opaque (no text through them): portrait Day (shown), portrait Night (dragged), landscape Day (shown).
- **Not done in the simulator:** Increase Contrast (no setting to flip without touching the Simulator's preferences, which the notes forbid; the headless `--prefer increase-contrast` captures stand in), and a finger.
- **The iOS tree** (`idb ui describe-all`, spot check): the folio is `Button | Page 1 of 2982. Show page scrubber | collapsed`, then `… Hide page scrubber | expanded`, and the slider is `Slider | Go to page | Page 1 of 2982, Chapter 1 of 367` (44 pt tall, x 12–390). That's #372's tree, the counted form.

The GPU blur's look and cost, a real finger on the thumb, and the moving blur's hitches are #366's and #367's.

### The test loop

`cargo test -p ook-ui --test app` and `cargo test --workspace` (the sum of the binaries' `finished in`), warm and in place, three runs each at each commit, `just prune-deps` first. Load average 6.7–33 (not quiet): **upper bounds.**

| | `25a7995` (481 tests in `app`) | `1cb6595` (550 tests in `app`) |
|---|---|---|
| `app`, warm | 8.58 / 8.17 / 8.44 s | 9.23 / 9.09 / 9.13 s |
| Workspace total | 9.41 / 9.31 / 9.26 s | 10.38 / 10.29 / 10.26 s |
| `ls target/debug/deps \| wc -l` | 8,635 | 9,064 |

The slice added 69 `app` tests (+0.7 s, about 10 ms each: the counter is gated, and only the counting tests open it) and 1.0 s to the workspace: **10.3 s against decision 6's "about 10 s", 3 % over.** #348's precedent was a margin of 3.6 % over with the same wording ("within about 10 s, almost no margin"); the loop is at its limit again. Not filed; **a re-read on a quiet machine (as #348 did) should settle it before the next slice.**

### Walk captures and Ticket 7's setup

[`docs/slice14-walk/regenerate.sh`](slice14-walk/regenerate.sh): 30 PNGs (1280 × 900 and 390 × 844 in each theme with the scrubber hidden, shown and dragged; landscape; Reduce Transparency; Increase Contrast; after a jump), **generated locally and not committed** (its [README](slice14-walk/README.md) lists them). `seed-library.sh` seeds the walk library. #367's "Before you start" was filled in on the issue.

## Slice 15 (without the phone) at `1a93a28` (#378)

Measured by an agent on 2026-12-20, 21:10–22:45. The commit is `main` at **`1a93a28`**: every slice-15 build ticket (#375–#377, PRs #381–#383). The "before" is **`0fae874`**, the commit before ticket 0 (#375): slice 14's code at `1cb6595` plus docs. Rune is `47afa67` at both. Spec: #374, "Performance and device evidence".

- **Machine:** Apple M1 Pro (10 cores), macOS, two worktrees (`ook-378` on `1a93a28`, `ook-378-base` on `0fae874`), each with its own warm `target/`; `corpus/` linked from the main checkout.
- **Load:** the 1-minute load average was **6–66** during the builds, `just corpus` and `just perf` (other agents; per run below) and **22–103** (5-minute 87–103) during the test-loop readings. One heavy build at a time, under `nice -n 10`; timed runs did not. **Timings are upper bounds: compare base with head.**
- **No real Mac window, no device, no key, no keychain, no user book.**

### Binary sizes (decision 3: flag over 256 KiB per platform, ask at 1 MiB)

Release, #306's commands (`cargo build --release -p ook-macos`; `xcodebuild -configuration Release -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO`, `Ook.app/Ook`). Both commits built on this machine.

| Binary | `0fae874` | `1a93a28` | Growth | vs 256 KiB |
|---|---|---|---|---|
| macOS `ook-macos` | 68,197,280 B | **68,216,432 B** | **+19,152 B (+18.7 KiB)** | under |
| iOS `Ook.app/Ook` | 63,484,512 B | **63,506,760 B** | **+22,248 B (+21.7 KiB)** | under |

**No flag.** The bases equal slice 14's `1cb6595` sizes (68,197,280 B; 63,484,312 B, ±200 B as before).

### `just corpus`: the count sweep

`cargo test --release -p ook-layout --test layout -- --ignored --nocapture corpus_count` (both `corpus_count_*` tests; corpus already fetched), three runs. **0 disagreements** in each: 69 books at both viewports, **14,138 ToC entries' pages** checked against the worker's chapters (`corpus_count_matches_the_worker`).

| Run | Sweep (`corpus_count_every_book`) | Load at start → end | Slowest book | Slowest chapter |
|---|---|---|---|---|
| 1 | 38.6 s | 57 → 16 | `idpf-mahabharata` 3.02 s | `idpf-childrens-literature` `EPUB/s04.xhtml` 122 ms |
| 2 | 37.5 s | 16 → 10 | same, 3.02 s | same, 122 ms |
| 3 | 37.5 s | 10 → 13 | same, 3.01 s | same, 123 ms |

67,249 pages each time. Against #365's **37.4–38.0 s** (mean 37.7 s): the mean here is 37.9 s (**+0.4 %**); the worst run, 38.6 s (+1.6 % over #365's worst run, 38.0 s; it started at load 57), is inside the **+2 %** flag. **Not flagged.** Per book (390 × 844, 3 runs, ms): `pg-1661` 233 / 212 / 210 (#365: 214 / 208 / 212), Moby-Dick 547 / 539 / 540 (544 / 536 / 544), Crime and Punishment 487 / 487 / 488 (494 / 486 / 486), `pg-2600` 1.24 / 1.17 / 1.17 s (1.18 / 1.16 / 1.18), `pg-100` 2.38 / 2.26 / 2.27 s (2.29 / 2.25 / 2.26), Mahabharata 3.02 / 3.02 / 3.01 s (3.09 / 3.02 / 3.06). Only run 1, the loaded pass, reads above 1.02×: `pg-1661` 1.09×, `pgimg-1342` 1.13× (345 against 305 ms), `pg-2600` 1.05× and `pg-100` 1.04×. Runs 2 and 3 are within 1.02× of #365 on every book.

### `just perf`

Once at `1a93a28` (keys unset, load 33 at start and end). The first-open, typography, theme and chat rows read like slice 14's (every first open 24–93 ms against < 300 ms; typography 35–40 ms against < 250 ms; `a11y_tree_after_turn` 37 nodes, 111–121 µs). The count rows, against #365:

| Row | #365 (`1cb6595`) | `1a93a28` | Ratio |
|---|---|---|---|
| `count_book_time_machine`, phone 390 × 707 (163 pages) | 95 / 84 / 83 ms | 96 / 84 / 84 ms | 1.0× |
| `count_book_time_machine`, Mac 1280 × 760 (86 pages) | 79 / 78 / 78 ms | 80 / 79 / 79 ms | 1.0× |
| `count_book_pg1661`, phone (547 pages) | 245 / 218 / 216 ms | 244 / 223 / 220 ms | 1.0× |
| `count_book_pg1661`, Mac (295 pages) | 201 / 199 / 199 ms | 203 / 200 / 201 ms | 1.0× |

**No row near the 1.2× flag.** The test book has a ToC; the per-entry resolve is below what the rows can see (spec §1: +0.09 % over the corpus).

### Headless frames at rest, with the ToC open

`ook-macos --features devtools --snap … --scene book-toc… --settle` at `1a93a28`, *War and Peace* at spine 100. **All 14 captures read `animating frames 0, at-rest frames 0`:** Mac 1280 × 900 and phone 390 × 844, landscape 844 × 390, each in Day, Sepia and Night; Reduce Transparency (Mac Day, phone Night); Increase Contrast (Mac Day, phone Night); Reduce Motion (phone Day). A `--script` run that waits 3 s and 8 s (480 forced frames) also reads 0 animating frames.

**The numbered ToC at rest is not measured by any snap.** A snap's clock never lets the counter land: in every capture, and in the 8 s script run (`--tree`), all 385 `toc-N-page` cells hold `""` at opacity 0 (the column is reserved and blank). No devtools-only way to land the count is cheap (the count runs on its own thread and its wake is a real-time event the snap's virtual clock doesn't wait for), so none was added. "Numbered and at rest" rests on #377's headless tests (`the_open_toc_rests_at_0_frames_after_the_numbers_land`, `the_toc_numbers_fade_in_together`, `reduce_motion_shows_the_toc_numbers_at_once`), which pass in `just check` at this commit; the device reading is #379's.

### The simulator (interim evidence; the simulator doesn't count for iOS)

`Ook iPhone 16 Pro` (iOS 27.2, **402 × 874 pt**), the unsigned Debug build of `1a93a28` (`just check-ios`, stamp `1a93a28`; the landscape runs used a throwaway, uncommitted `requestGeometryUpdate` in `SceneDelegate.swift`, reverted). Public-domain books only: *War and Peace* and Shakespeare's *Complete Works* imported with the `import` example into the app's `.dev` folder. Taps from `idb` in portrait and the tap probe in landscape. Screenshots kept locally, not committed. Shut down after.

- **Portrait, counted** (`1036 of 2982 · 4 left in chapter`): *War and Peace* in Day and Night, Shakespeare in Sepia. The numbers sit right-aligned in the quiet grey, tabular, on the title's first line, in an even column (`955`, `1002`, `1035`, 3 and 4 digits), and the current row keeps its tint and accent title with a quiet number.
- **Long titles:** Shakespeare's `The Complete Works of William Shakespeare` and `SCENE I. Rossillon. A room in the Countess's palace.` wrap to two lines in portrait and in landscape (874 × 402); the number is whole on the first line each time. Fragment entries have their own pages (`ACT I` 111, `SCENE II` 123, `SCENE III` 127; `THE SONNETS` 6, `THE END` 105).
- **Landscape,** *War and Peace* Day (`1523 of 4294`) and Shakespeare in Sepia and Night: numbers present, readable, the popover right of the page.
- **`SIMCTL_CHILD_RUNE_REDUCE_TRANSPARENCY=1`:** portrait Night and Day, landscape Day: the ToC and the header draw opaque, numbers readable.
- **The iOS tree** (`idb ui describe-all`, portrait, War and Peace): the rows are `Button | CHAPTER XV` … `Button | BOOK SIX: 1808 - 10`, `Button | CHAPTER VI`; the labels are the titles alone and no node carries a number. The ToC button reads `Table of contents | expanded`.
- **Not done in the simulator:** Increase Contrast (no setting to flip without touching Simulator's preferences; the headless `--prefer increase-contrast` captures stand in), Reduce Motion's fade (a fade can't be timed by screenshot), a real device's GPU blur and frames.

### The test loop

`cargo test -p ook-ui --test app` with the two commits' `app` binaries copied into empty folders and run alternately (base, head) 3 times, from each crate directory; and `cargo test --workspace` (the sum of the binaries' `finished in`), 3 alternating runs. `just prune-deps` first. **The machine was heavily loaded** (load 22–66 for the `app` runs, 5-minute 87–103 for the workspace runs), so every number is an upper bound.

| | `0fae874` (550 tests in `app`) | `1a93a28` (563 tests in `app`) |
|---|---|---|
| `app`, warm | 13.66 / 15.97 / 15.61 s | 15.84 / 16.00 / 16.07 s |
| Workspace total | 10.72 / 10.49 / 10.90 s | 10.86 / 10.75 / 11.05 s |
| `ls target/debug/deps \| wc -l` (after prune and build) | 8,640 | 8,337 |

The slice added 13 `app` tests and **+0.14–0.26 s to the workspace** (1–2.5 %; median 10.72 → 10.86 s): **10.5–11.1 s against decision 6's "about 10 s", with the base itself above 10 s at this load.** The `app` binary's own times are noisy at this load (13.7 s for the first base run, 15.6–16.0 s otherwise); the head is about 0.5 s above the base in the later pairs. Slice 14's quiet-machine reading was 10.3 s. **A re-read on a quiet machine should settle it before the next slice;** merging overlapping tests is left for that re-read (this ticket added none and removed none).

### Walk setup

`#379`'s "Before you start" was filled in on the issue: the commit, `just walk <ref> --library` over the seeded walk library (`docs/slice14-walk/seed-library.sh`), and the iPhone Debug build commands. **The two ToC device readings are in #366** (the user's answer 2: slice 15 has merged before #366 runs): (a) 0 frames with the ToC open and numbered, at rest, (b) frames stop within about 800 ms after the numbers fade in. #379's iPhone half points there.

## Slice 16 (without the phone) at `9d368ad` (#390)

Measured by an agent on 2026-12-22, 00:57–01:42. The commit is `main` at **`9d368ad`**: every slice-16 build ticket (#386–#389, PRs #393, #395, #397, #396), plus two PRs outside the slice (#399, the folio's wording; #400, a test fix). The "before" is **`ba416a8`**, the commit before #386. Rune is `47afa67` at both. Spec: #385, "Measurements".

- **Machine:** Apple M1 Pro (10 cores), macOS 26.6.2, two worktrees (`ook-390` on `9d368ad`, `ook-390-base` on `ba416a8`), each with its own `target/`, copied warm.
- **Load:** the 1-minute load average was **20–74** at the start and end of the Release builds, and **14–52** at the start of each test-loop run. One heavy build at a time, under `nice -n 10`; timed runs did not. **Timings are upper bounds: compare base with head.**
- **No real Mac window, no device, no key, no keychain, no user book, and no audio:** no synthesizer was made (below).

### Binary sizes (flag over 256 KiB per platform, ask at 1 MiB)

Release, #306's commands (`cargo build --release -p ook-macos`; `xcodebuild -configuration Release -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO`, `Ook.app/Ook`). Both commits built on this machine.

| Binary | `ba416a8` | `9d368ad` | Growth | vs 256 KiB |
|---|---|---|---|---|
| macOS `ook-macos` | 68,216,432 B | **68,374,144 B** | **+157,712 B (+154.0 KiB)** | under |
| iOS `Ook.app/Ook` | 63,506,976 B | **63,645,872 B** | **+138,896 B (+135.6 KiB)** | under |

**No flag.** The growth includes #399's. #386 alone, which turned `speech` on, read +112.9 and +113.8 KiB.

### The test loop

`cargo test -p ook-ui --test app` and `cargo test --workspace` (the sum of the binaries' `finished in`), in place, base and head alternating, 3 runs each (`app` after one warm-up round). `just prune-deps` before the builds.

| | `ba416a8` (563 tests in `app`) | `9d368ad` (584 tests in `app`) |
|---|---|---|
| `app`, warm | 9.54 / 9.28 / 9.29 s | 9.57 / 9.68 / 10.47 s |
| Workspace total | 11.49 / 10.43 / 10.52 s | 11.60 / 10.67 / 10.74 s |
| `ls target/debug/deps \| wc -l`, before → after the runs | 14,359 → 15,937 | 14,508 → 16,099 |

The slice added 21 `app` tests, and 30 in the workspace. By the medians that's **+0.39 s to `app` and +0.22 s to the workspace: 10.74 s against "about 10 s", 7 % over**, with the base itself at 10.52 s. #378 read 15.84–16.07 s and 10.75–11.05 s at `1a93a28`, under a heavier load. The loop is still over its limit, and still not read on a quiet machine.

### Headless frames while a passage is read

This rests on one test, `speak::speaking_draws_no_frames`, which passes at `9d368ad` with the other 20 `speak::` tests. It reads a line to `FakeSpeech` and steps 6 words, 30 frames apart:

| Reading | Result | Budget |
|---|---|---|
| Still animating 30 frames after each word | **no**, all 6 times | no |
| Wakes across the words | **0**, and no wake deadline | 0 |
| Wakes when the reading ends | **1** | exactly 1 |
| View runs, across the words and the end | **0** | 0 |

No `--snap` scene reads aloud, so there is no `at-rest frames` line for a passage being read. **The test doesn't count frames:** it shows that nothing asks for one (no wake, no deadline, no view run, not animating). The count of frames drawn over 10 s of reading is #366's.

### The simulator (interim evidence; the simulator doesn't count for iOS)

A throwaway iPhone 16 Pro (iOS 27.2, 402 × 874 pt), created and deleted for this. It ran an unsigned Debug build of `9d368ad` with an uncommitted patch: `ook-ios`'s speech factory returned `Speech::fake`, so **Speak could be picked with no sound**, and `[DEBUG]` lines read the audio session back. Touches came from `idb`. The page was *Candide* (below).

- **The five items don't fit in one row.** After a long press, the tree has `Copy | Look Up | Search Web | ›` (`idb` calls the "›" `Next Page`). Tapping "›" opens a column of all five: Copy, Look Up, Search Web, Ask AI, Speak. The spec allows the overflow. With four items they fitted at this width (#271), so **Ask AI has moved behind "›" at 402 pt**. The 390 pt phone already showed `Copy | Look Up | ›` then.
- **The software keyboard comes up with that column.** Each of the four times "›" was tapped, the keyboard (or, the first time, iOS's introduction to it) rose over the lower part of the page. It went away with the menu, on a pick and on a tap outside. The first row alone doesn't raise it. **The cause wasn't found**, and neither the commit before the slice nor a phone was tried. #391's iPhone step 1 will show whether a phone does it.
- **Stop Speaking** takes Speak's place in the column during a reading, over the same selection, and picking it stops the reading.
- **The session check from #389 holds, now through real menu picks** (#396 called the hook directly):

| When | Category | Mode | Options |
|---|---|---|---|
| Launch | `SoloAmbient` | `Default` | `0x0` |
| Speak picked | `Playback` | `SpokenAudio` | `0x13` |
| Stop Speaking picked (deactivated) | `Playback` | `SpokenAudio` | `0x13` |

No session call failed. Screenshots are kept locally (`docs/slice16-walk/sim-*.png`, ignored).

### The walk's books and voices

- ***Sous le vent* can't be used.** It's a fixed-layout book with each page inside one inline SVG, and **Ook doesn't draw the SVGs' text** ([#402](https://github.com/dimaportenko/ook/issues/402)). All 13 spine items were captured with `--snap` (1280 × 900) and their pixels below the header counted: 10 are blank, spine 7 and 10 show their illustration, and spine 2 shows only the publisher's logo. So there is nothing to select. It's also CC BY-SA 3.0, not CC0. The corpus's other French book, `idpf-page-blanche`, is page images.
- **Its replacement:** [`docs/slice16-walk/french-book.py`](slice16-walk/french-book.py) writes an abridged first chapter of *Candide* (public domain) as a small EPUB. Its language is only in `dc:language`, the last step of the voice's ladder. It imports, opens and selects in the simulator.
- [`docs/slice16-walk/seed-library.sh`](slice16-walk/seed-library.sh) adds *Crime and Punishment*, *Dracula*, *Candide* and *Sherlock Holmes* to a walk library, and leaves copies in `target/slice16-walk/` for the iPhone and the iPad. After slice 14's script (12 books) it adds two, *Dracula* and *Candide*, and a second run adds none.
- **The voices this Mac should use,** from `voice_for` run over its list of installed voices (nothing was spoken):

| Passage | Voice |
|---|---|
| *Sherlock Holmes* (`en`) | Samantha, en-US |
| *Crime and Punishment*, *Dracula* (`en-GB`), and their Latin and `x-local` phrases | Daniel, en-GB |
| French phrases, and *Candide* (`fr`) | Thomas, fr-FR |
| German phrases | Anna, de-DE |

Plain `fr` got a **Canadian** voice (Amélie, listed first) when this was measured. #405 changed that: with no region in the tag and none matching the default voice's (US), the language's home region wins, so Thomas reads it.

### Not measured: left for the devices

- **#366 (its "Speak readings"):** cold launch with `speech` linked, the first Speak's main-thread cost, Speak → first sound, frames while reading, frames stopping, and energy. Its rows match the spec's table, and none were added. One thing its probe needs: the tap probe's touches go straight into `RuneView`, and the edit menu is UIKit's, so the round needs its own way to pick Speak.
- **#391 (by ear and hand):** the sound, the voices heard, the Silent switch, ducking, leaving the app, and the Mac's latency.

## Slice 14. The device round at `6e01252` (#366)

Measured by an agent on 2026-12-22, about 19:30–20:35, on the lent iPhone, under `docs/agents/measuring-on-device.md`'s storage rule. The same round took the ToC's readings (#374) and Speak's (#385, with #407's popup), in the two sections below. **The verdicts for all three are in one table, at the end.** Baselines are #302's. No key, no keychain call (0 `REFUSED` lines in the runs checked), no network, no user book on screen.

- **Device:** iPhone 13 Pro (iPhone14,2), iOS build 24B156 (27.2.1), 390 × 844 pt, 120 Hz, charging, so power is impact scores and CPU time only. `devicectl` gave its transport as `localNetwork`.
- **Build:** `main` @ `6e01252` plus the probe stack ([`probe-stack-366.patch`](agents/probe-stack-366.patch)). Release, `OOK_PROBE`, `OOK_DEV_BUILD=1`. Stamp `ook: 9213da3`, a local commit never pushed. Four earlier runs (`s0`, `xa`, `xs`, `ea`) are on a second build, stamp `ook: 341d9ca`, also never pushed. It differs only in lacking the lines that time `stop` and the session's deactivation. Their Speak and launch timings are left out of the rows below, except the 554.5 ms first launch after an install (`s0`), which only that build has. **Rune:** `47afa67`.
- **Libraries:** one probe library a run, with fixture and corpus books only.
- **"A count in flight":** a real count ends in 0.6–8 s, too soon for 20 turns. For the turns, the typography change and one rest row, `OOK_PROBE_COUNT_LOOP=1` made the counter count again and again until cancelled.
- **"Last frame" and "last wakeup":** the last frame is Rune's last poll in the window. The last wakeup is the main thread's, and can come later with no frame behind it. Both are ms after the input unless stated.
- **Taps are synthetic** (straight into `RuneView`, held 80 ms). A finger is the walk's.

### Free space (the storage rule)

`S@` in GB, *important* / **available**. No stop fired.

| When | Before | After | Cost | Estimate | Cap |
|---|---|---|---|---|---|
| First launch after the install | 33.56 / **28.92** | | | | |
| `wh`: 20 turns (Hitches, 30 s) | 33.19 / 28.55 | 31.89 / 27.24 | **1.31** | 1.80 | 2.70 |
| `wz1`: scrub, glass (Hitches, 32 s) | 31.00 / 26.79 | 28.70 / 24.49 | **2.30** | 1.92 | 2.88 |
| `lt1`–`lt3`: App Launch, 15 s each | 29.56 / 24.90 | 29.56 / 24.90 | 0.00 each | 0.24 | 1.00 |
| Six Power traces, **discarded** (below) | 29.56 / 24.90 | 29.56 / 24.90 | 0.00 | 1.20 each | 1.00 |
| `wx1`–`wx3`: count energy (Power, 75 s each) | 29.56 / 24.90 | 29.52 / 24.86 | 0.00 / 0.04 / 0.00 | 1.20 each | 1.00 |
| `sx2`–`sx4`: Speak energy (Power, 75 s each) | 29.52 / 24.86 | 29.43 / 24.78 | 0.04 / 0.00 / 0.04 | 1.20 each | 1.00 |
| `wz2`: scrub, opaque (Hitches, 26 s) | 29.56 / 24.90 | 28.04 / 23.39 | **1.51** | 1.56 | 2.34 |
| `wx4`: the ToC (Hitches, 20 s) | 28.05 / 23.39 | 27.35 / 22.69 | **0.70** | 1.20 | 1.80 |
| `sx5`: Speak (Hitches, 34 s) | 27.35 / 22.69 | 25.34 / 20.68 | **2.01** | 2.04 | 3.06 |
| End of the round | 25.34 / **20.68** | | | | |

- **Five Hitches traces of the six allowed,** 142 s and 7.83 GB in all (0.055 GB/s). Each trace was deleted from the Mac after its export.
- **Discarded:** two batches of three Power traces were started at the same time by mistake, and each ended the other's app. Nothing was read from them; all six were taken again, one at a time.

### Launch, first open, typography

| Row | Three runs | Budget |
|---|---|---|
| First open, pg1661 | 92.8 / 92.5 / 94.6 ms | < 300 |
| … opened just after closing a book mid-count | 90.8 / 99.2 / 90.5 ms | < 300 |
| First open, an illustrated book (`pgimg-1342`) | 121.8 / 113.0 / 111.9 ms | < 300 |
| First open, a book with embedded fonts (`idpf-wasteland-otf-obf`) | 72.3 / 75.7 / 79.9 ms | < 300 |
| Typography change on Eliot, a count in flight (9 steps over 3 runs) | 53.2–59.8 ms | < 250 |

The cold launch is in Speak's section. The counter starts only after a page is drawn and 1 s of quiet, so a first open never runs beside its own book's count. The "just after closing" row is the nearest case.

### The count

From the counter's start to its landed message, at utility QoS:

| Book | Pages | Three runs | Flag |
|---|---|---|---|
| pg1661 | 547 | 600 / 600 / 771 ms | a median-sized book over 1 s |
| SE Moby-Dick | 1,119 | 1.55 / 1.52 / 1.84 s | recorded (not median-sized) |
| *War and Peace* | 3,145 | 3.28 / 3.13 / 3.66 s | recorded |
| pg-100 (Shakespeare) | 7,317 | 7.48 / 7.54 / 8.08 s | over 15 s |

- **Every chapter started on cores 0–3, the efficiency cores.** Times are inside #365's estimate (×2 to ×3.5 of the Mac), except pg1661's third run (0.77 against 0.75 s) and pg-100's third (8.1 against 7.9 s).
- **Memory, pg-100:** before 149.8 / 149.8 / 148.2 MB; the process's peak 159.8 / 161.5 / 157.5 (**+9.3 to +11.7 MB**; the flag is +30); 2 s after 152.8 / 145.2 / 145.6 (**+3.0 / −4.6 / −2.6**; the flag is +5).
- **Energy** (*War and Peace*, counted once inside a 60 s window): Ook's CPU **3.12 / 3.66 / 3.67 s**, nearly all of it the count. CPU impact mean 0.13–0.17, max 3.0; GPU 0.0. Once it lands the page reads 0–1 ms of CPU a second. #302's still page read 1–3 ms over its 60 s.

### Frames at rest, and frames stopping

| Row | Three runs | Then | Budget |
|---|---|---|---|
| During a count (12 s) | 0 frames, 0 wakeups | | 0 / 0 |
| After it lands | last wakeup 94 / 94 / 86 ms after the landing | 0 for ~22 s | 0 / 0 |
| The scrubber shown | last frame 725 / 724 / 724, last wakeup 800 / 809 / 810 | 0 to 16 s | ~800; 0 / 0 |
| The scrubber hidden | last frame 707 / 707 / 710, last wakeup 792 / 791 / 794 | | ~800 |
| A jump by a tap on the track | last frame 79 / 91 / 81, last wakeup 152 / 177 / 177 after the release | 0 to 14 s | ~800; 0 / 0 |
| A drag's release | last frame 82 / 82 / 83, last wakeup 178 / 177 / 166 | | ~800 |
| A VoiceOver step (the accessibility host on, VoiceOver off) | last frame 39 / 34 / 33, last wakeup 116 / 111 / 110 | | ~800 |

The traces agree: a folio tap's last present comes 717–734 ms after the release, and a drag's 81–87 ms after it. **A hardware key's step wasn't read:** the phone had no keyboard.

### Edge-tap turns with a count in flight

- **`wh`, 20 turns 1 s apart: 0 hitches during the turns** (one of 12.5 ms at launch), and 0 presents in any wait.
- **Release → the first slide present: 503.0–508.2 ms, 20 of 20 within 516.7 ms** (#302: 16 of 20; #329: 14 of 20).
- The console's release → slide start: 507.3, 507.9 / 500.6, 500.4 / 504.4, 504.8 ms.

### The folio tap's first present

Eight taps that show the scrubber, over four traces. The press's view run comes 0.3 ms after the press (console), so the scrubber is drawn by the next frame. The table reads the first present after the release (the tap's signpost + 80 ms; the error in that is below). In `wx4` a present 5 ms after the release may belong to the frame before, so the next one is taken, the later reading.

| | `wz1` | `wz2` | `wx4` | `sx5` |
|---|---|---|---|---|
| The launch's first show | **28.1 ms** | 13.4 | 16.4 | **22.2** |
| Later shows | 13.5, 14.7 | 10.6 | **17.9** | — |

**5 of 8 are within 2 frames (16.7 ms).** The three over are over by 1.2, 5.5 and 11.4 ms, and none was counted as a hitch. Two of them are the first show after a launch.

**The 80 ms is nominal.** In 118 console taps the real hold was 80.2 ms at least, 81.6 median, 86.8 at the 90th percentile and 90.4 at most. These traces don't record the release, so a figure can be overstated by up to about 10 ms. Only the 28.1 ms reading is clearly over budget. The flag stays.

### A 10 s scrub drag, glass against opaque

Five sweeps along the track, one trace each (not three runs: the trace budget).

| | Glass (`wz1`) | Opaque (`wz2`, Reduce Transparency) |
|---|---|---|
| Hitches in the drag | **0** | **0** |
| Presents over the 10 s | 1,190 | 1,193 |
| Gap between presents: p50 / p95 / max | 8.34 / 8.58 / 24.8 ms | 8.33 / 8.67 / 21.3 ms |
| Gaps over 17 ms | 4 | 3 |

The moving blur costs nothing these traces show.

## Slice 15. The ToC's device readings at `6e01252` (#374, taken in #366)

*War and Peace* from the corpus. The device, build and free space are in the section above.

| Row | Three runs | Budget |
|---|---|---|
| The ToC open and numbered, at rest | last frame 449 / 433 / 442 ms, last wakeup 535 / 518 / 526 ms after the tap, then 0 / 0 to 16 s | 0 / 0 over 10 s |
| The numbers land with the ToC open | last frame 208 / 192 / 192 ms, last wakeup 294 / 277 / 277 ms after the landing, then 0 | ~800 ms |

One trace (`wx4`) agrees: the ToC's opening ends 413 ms after the release, nothing is presented for 2.7 s, then the numbers' fade presents for 198 ms. It has 0 hitches.

## Slice 16. The device readings at `6e01252` (#385 and #407, taken in #366)

pg1661. The device, build and free space are in slice 14's device section.

**How Speak was picked.** The probe's touches don't reach UIKit's edit menu. So the probe asked Rune's own delegate for the menu, ran the Speak (or Stop Speaking) item's action, and dismissed the menu. The menu was really shown and dismissed, but no finger tapped the item, so UIKit's own delay between a tap and the action isn't in these numbers. **The popup's button was pressed by a synthetic tap.** "Started" is the synthesizer's own event, not sound at the speaker.

### Cold launch with `speech` linked

| | Three runs | #302 |
|---|---|---|
| Process start → the first view run | **89.6 / 97.5 / 93.5 ms** | 87.3–89.7 ms |
| App Launch traces: process start → Foreground - Active | **104.8 / 98.3 / 113.3 ms** | 106.9 ms |

The first launch after an install read 554.5 ms (`s0`, on the `341d9ca` build), and 111.7 ms after a second install. No launch is 20 ms over #302's.

### Speak, timed

| Row | Readings | Flag |
|---|---|---|
| **The first Speak's time on the main thread** (6 launches) | **251.0 / 175.4 / 173.9 / 172.1 / 184.0 / 177.6 ms** | over 16.7 ms: **flagged** |
| … of it, the passage's languages and making the synthesizer (193 voices listed) | 182.2 / 153.1 / 151.3 / 148.4 / 155.6 / 153.9 ms | |
| … of it, the audio session and `speak()` | 68.7 / 22.3 / 22.6 / 23.7 / 28.4 / 23.6 ms | |
| A later Speak's time on the main thread | 20.7 / 21.6 / 22.5 ms | recorded |
| Pick → `Started`, the first Speak | 265.5 / 185.5 / 184.6 / 182.2 / 195.4 / 188.8 ms | over 500 ms |
| Pick → `Started`, a later Speak | 28.5 / 27.3 / 30.0 ms | over 250 ms |
| The popup's Play, press → `Started` (9 presses) | 20.1–26.7 ms | over 250 ms |
| **Letting the audio session go** (`setActive(false)`), on the main thread, at every stop and every reading's end | **577–587 ms, 18 of 18** | no budget: **flagged** |

**Two first Speaks aren't in those six.**

- **`xs`,** on the earlier `341d9ca` build, 4 characters: **274.4 ms** on the main thread, above the 172–251 ms here, and **289 ms** from pick to `Started`. It's left out for its build. It was run before the round's build was made and it's in no three-run series, so it looks like a trial of the probe, but nothing in the output or the commits says so.
- **`sx1`,** on the round's build, 311 characters: 171.9 ms, just under the range.

### `setActive(false)` holds the main thread for 0.58 s

It is the round's worst finding. `ook-ios`'s `SpeechSession::deactivate` calls `setActive(false)` on the UI thread, from `speak::stop` and from the `poll` that finds a reading over. For about 580 ms after each stop and each end **Ook draws nothing and answers no touch**, and the popup turns from Stop to Play only afterwards:

- The popup's Stop pressed → Play drawn: 578.0 / 580.5 / 581.6 ms. In `sx5` it's **one 583 ms hitch**.
- The menu's Stop Speaking → Play drawn: 592 / 590 / 602 ms.
- A reading's end → Play drawn: 582–592 ms.
- The same call runs when a selection is dropped or the book closes mid-reading (from the code; those weren't timed).

### Frames while reading, and frames stopping

| Row | Three runs | Budget |
|---|---|---|
| Reading a passage longer than the window (10.5 s) | **0 frames, 0 view runs; 930 / 924 / 927 main-thread wakeups** | 0 frames: pass. 0 passes: **flagged** |
| The popup waiting on Play (13.4–13.8 s) | 0 frames, 0 wakeups | 0 / 0 |
| After a pick of Speak, until the reading's end: last frame | 262 / 181 / 179 (first Speak); 29 / 40 (later) | ~800 |
| After the popup's Play: last frame | 415 / 415 / 431 | ~800 |
| After a reading's end: last wakeup | 681 / 676 / 668 | ~800 |
| After the menu's Stop Speaking: last frame | 592 / 604 / 603 (last wakeup 1,107 / 1,107 / 1,101) | ~800 |
| **After the popup's Stop: last frame** | **986 / 984 / 990** (last wakeup 1,069 / 1,075 / 1,067) | ~800: **flagged** |
| After a menu is shown and dismissed with no pick | last frame 1–5, last wakeup 518 / 528 / 518 | ~800 |

- **The wakeups while reading aren't Ook's frames.** They come about 88 times a second, where words come about 3 times a second, so they aren't Rune's word callbacks either. The likely source is `AVSpeechSynthesizer`'s own work on the main queue. It wasn't traced.
- **The popup's Stop runs over because of `setActive(false)`:** 0.58 s of nothing, then the button's usual 0.4 s fade.
- **A later Speak has two runs:** the third launch was cut off before its window printed.
- **One stray:** in one of three runs, 24 wakeups with 2 frames came 8.1–9.2 s after the menu was dismissed (`sc2`). It wasn't traced, and no cause is known. [#341](https://github.com/dimaportenko/ook/issues/341) (closed) is about late wakeups at rest too, but its R6 reading was a single one.
- **Other small hitches in `sx5`:** 8.3 and 25.0 ms around the popup's Play; 8.3 ms at 9.0 s and 16.7 ms at 9.6 s, during the selection; two of 8.3 ms just before the 583 ms one at the popup's Stop.

### Energy while reading

Power Profiler, read over 42 s inside the reading (the passage was shorter than the 60 s asked for). #366 asked for several Speaks back to back in that case; one 42 s reading was used instead:

| | `sx2` / `sx3` / `sx4` | #302's still page |
|---|---|---|
| Ook's CPU | **112 / 76 / 88 ms a second** (8–11 % of a core) | 1–3 ms in 60 s |
| CPU impact, mean | 0.27 / 0.10 / 0.14 | |
| GPU impact, mean | 0.12 / 0.00 / 0.05 | |

This is Ook's process only. Any speech or audio work iOS does in its own processes isn't in it.

### Verdicts: slices 14, 15 and 16

| Reading | Budget | Result | |
|---|---|---|---|
| Cold launch | < 1 s; ≤ +20 ms on #302 | 90–98 ms; +8 ms at most | pass |
| First open | < 300 ms | 72–122 ms | pass |
| Typography change, a count in flight | < 250 ms | 53–60 ms | pass |
| 20 edge-tap turns, a count in flight | as #302 | 0 hitches; 20 of 20 within 516.7 ms | pass |
| **Folio tap → first present** | ≤ 2 frames (16.7 ms) | 10.6–28.1 ms; 3 of 8 over, but a figure may be up to ~10 ms high, so only 28.1 ms is clearly over | **flag** ([#413](https://github.com/dimaportenko/ook/issues/413)) |
| At rest: counting, landed, scrubber shown, after a jump | 0 / 0 | 0 / 0 | pass |
| Frames stop: scrubber, scrub release, VoiceOver step | ~800 ms | last frame ≤ 725 ms | pass |
| A key's step | ~800 ms | | not read (no keyboard) |
| 10 s scrub drag | flag any hitch | 0, glass and opaque (one run each) | pass |
| Count time | median book ≤ 1 s; pg-100 ≤ 15 s | 0.60–0.77 s; 7.5–8.1 s | pass |
| Count memory | +30 MB; back within 5 MB | +12 MB at most; +3 MB at most | pass |
| Count energy | record | 3.1–3.7 s of CPU, once a book | recorded |
| ToC open and numbered, at rest | 0 / 0 | 0 / 0 | pass |
| ToC numbers' fade | ~800 ms | ≤ 208 ms | pass |
| **First Speak on the main thread** | 16.7 ms | 172–251 ms (274 ms in `xs`, left out) | **flag** ([#411](https://github.com/dimaportenko/ook/issues/411)) |
| Speak → `Started` | 500 ms first, 250 later | 182–266; 27–30 ms | pass |
| Popup's Play → `Started` | 250 ms | 20–27 ms | pass |
| Frames while reading | 0 | 0 | pass |
| **Main-thread passes while reading** | 0 | 0 Rune passes; ~88 run-loop wakeups a second, over by slice 2's definition of a pass | **flag** ([#412](https://github.com/dimaportenko/ook/issues/412)) |
| Popup waiting on Play | 0 / 0 | 0 / 0 | pass |
| Frames stop: Speak, Play, a reading's end, Stop Speaking | ~800 ms | ≤ 681 ms | pass |
| **Frames stop: the popup's Stop** | ~800 ms | 984–990 ms | **flag** ([#410](https://github.com/dimaportenko/ook/issues/410)) |
| **The session let go, on the main thread** | none set | 577–587 ms, every time | **flag** ([#410](https://github.com/dimaportenko/ook/issues/410)) |
| Speak energy | record | 76–112 ms of CPU a second | recorded |

**Main-thread passes while reading.** #385 budgets 0 main-thread *Rune* passes, and those read 0 (0 view runs). It also names slice 2's definition, which counts main-thread run-loop passes. Only by that one are the ~88 wakeups a second over.

### After the round

- `OOK_PROBE_CLEAN` removed the probe's folder (`Ok(())`), and nothing named `probe` is left in the container.
- The phone has a **clean Debug build of `6e01252`** (stamp `ook: 6e01252`), installed over the probe build. Ook isn't running.
- The dev library had 15 books and has 18: *Crime and Punishment*, *Dracula* and *Candide* were added for #391's walk. *Sherlock Holmes* was there already.
- `com.dimaportenko.ook/` wasn't touched.
- The phone needs **a restart**, to free Instruments' data.

## Speak's session off the main thread (#410)

Measured by an agent on 2026-12-23 on #366's iPhone 13 Pro (iPhone14,2), iOS 27.2.1 (24B156), charging. Release probe build of `ac0549b` (PR #415) with #366's probe and #410's lines, stamp `ook: 743af4f`, a local commit never pushed. Rune `47afa67`. A probe library a run, three runs a reading. `REFUSED` 0, no failed step, no user book on screen.

| Reading | Budget | #366 | Now | Verdict |
|---|---|---|---|---|
| (a) Longest main-thread pass, reading's end | ≤ 16.7 ms | `setActive(false)` 577–587 ms on the main thread | 14.5 / 14.9 / 14.1 ms | pass |
| (a) Stop Speaking | ≤ 16.7 ms | same | 11.2 / 16.1 / **19.0** ms | **1 of 3 over** |
| (a) The popup's Stop | ≤ 16.7 ms | same | **36.8 / 41.5 / 36.4** ms | **fail** |
| (a) A tap that drops the selection | ≤ 16.7 ms | same | **249.7 / 191.3 / 266.5** ms | **fail** |
| (b) Frames stop after the popup's Stop | ≤ ~800 ms | 984–990 ms | 405 / 400 / 400 ms | pass |
| (c) Play 150–450 ms after a Stop, five a run | read once | — | 15 of 15 once | pass |
| (c) Stop, Play, Stop 150 ms apart | nothing read | — | 3 of 3 nothing | pass |
| (d) First Speak: main thread; pick → `Started` | against #366 | 172–251; 182–266 ms | 171–176; 181–182 ms | pass |
| (d) Later Speak: main thread; pick → `Started` | against #366 | 20.7–22.5; 27–30 ms | 17.8–24.2; **27.8–36.6** ms | **4 of 6 slower** |
| (d) Popup's Play ~170 ms after a deactivation ends → `Started` | against #366 | 20.1–26.7 ms | 24.4 / 10.6 / 13.3 ms | pass |
| (e) Leaving the app | let go, task ended, nothing read, same pid | — | 9 of 9 | pass |

- **Session calls:** none failed, no background task expired (54 begun, 54 ended). On the worker: `setActive(false)` 575–597 ms, activation 5.0–22.7 ms. Letting go cost the UI thread 0.05–3.1 ms.
- **(c) press → `Started`** falls as the gap grows, because Play waits out the deactivation: 435–469 ms at a ~150 ms gap, 344–351 at 250, 290–299 at 300, 190–197 at 400, 143–149 at 450.
- **(d) "main thread"** is the whole pick. Of it, the wait for the worker to activate was 11.5–12.3 ms on a first Speak and 16.7–23.3 ms on later ones.
- **(e)** "Home" was the probe opening Ook's page in Settings; the host then brought Ook back. Three runs each of: mid-reading; leaving 70 ms after a Stop; a Stop ~590 ms after asking to leave. The first and third had the app enter the background during the deactivation. In the second, backgrounding came ~850 ms after the request, so the deactivation had already ended.
- **Not read:** a real Home press and anything audible.

### What fails, raw

`(start, wall, CPU)` in ms from the stop, every main-thread pass over 16.7 ms from 100 ms before to 700 ms after:

```
a1 popup Stop   (-43.0,17.07,1.98) (7.2,18.29,2.25) (38.2,20.25,5.23) (63.2,36.39,6.26) (113.1,36.42,6.63) (163.3,36.22,6.39) (213.2,36.78,6.7) (263.1,36.51,6.88) (313.2,36.4,6.52) (382.2,17.33,2.51)
a2 popup Stop   (66.1,33.33,6.15) (166.2,33.55,6.67) (215.8,33.75,6.9) (349.6,41.5,8.74)
a3 popup Stop   (10.8,25.3,4.37) (60.5,25.76,4.23) (99.8,36.27,6.55) (168.8,17.07,2.12) (211.0,25.19,4.5) (260.7,25.4,4.57) (299.8,36.36,6.6) (349.8,36.16,6.62)
a3 Stop Speaking (-0.6,18.97,17.49)
a1 tap drops it (51.8,249.72,61.66)
a2 tap drops it (35.2,74.81,16.02) (110.0,191.26,45.38)
a3 tap drops it (35.5,266.46,67.81)
```

- In the popup-Stop and tap passes, wall time is far above CPU time: the main thread is waiting. **What it waits on isn't known.**
- **The control isn't clean.** A tap that clears a selection with nothing being read, so with no session call, had a longest pass of 14.9 / 116.6 / 32.8 ms.
- Frame polls over the popup's Stop had gaps of ~22 ms (8 each in a1 and a3, none in a2). Over the dropping tap they had none over 16.7 ms (max 10.8).
- One Animation Hitches trace (three popup Stops, two Plays between, told apart by the plan's order) had no gap over 17.2 ms between presents after any Stop, and gaps of up to 25.6 ms at the start of both Plays. It counted 8.33 ms hitches in runs after the first Stop and both Plays, and 3 and 1 after the other Stops. It didn't cover the dropping tap.

### Runs not counted, and the phone afterwards

- A first short trial, to check the scripts, which were then fixed. A first trace attempt that didn't record ("waiting for device to boot").
- `sum.py` first counted the launch's `entering-foreground` as the return and reported "read after return: 2". The raw lines show nothing read; fixed and re-run on the same logs.
- The phone has a clean Debug build of `ac0549b`; the probe folder is gone, the dev library still has 18 books, and Ook isn't running.

## The Rune bump to `6069225` (#417)

Measured by an agent on 2026-12-23 and 24. "Before" is `main` at **`e20be7b`** (Rune `47afa67`), "after" the bump on top of it (Rune `6069225`). Two worktrees on the same Mac, one heavy build at a time, timed runs with no other build. No device, no real Mac window, no user book, no real key.

### Binary sizes (flag over 256 KiB per platform, ask at 1 MiB)

Release, #306's commands.

| Binary | Before | After | Growth | vs 1 MiB |
|---|---|---|---|---|
| macOS `ook-macos` | 68,374,976 B | 73,695,344 B | **+5,320,368 B (+5.07 MiB)** | **over: the user's call** |
| iOS `Ook.app/Ook` | 63,651,248 B | 66,483,056 B | **+2,831,808 B (+2.70 MiB)** | **over: the user's call** |
| macOS, stripped | 57,500,408 B | 59,980,568 B | +2,480,160 B | |
| iOS, stripped | 52,238,136 B | 53,399,000 B | +1,160,864 B | |

Rune's own crates grew by more than dropping wgpu and naga saved. **Without `metal-wgsl-compiler`** (it compiles an app's own WGSL shaders; Ook has none) it builds at 72,481,648 B on macOS and 65,287,640 B on iOS, 1.2 MB less each. Only the size was read: nothing was run without it.

**resvg's `text` feature (#402), measured and not built in:** 75,621,360 B on macOS (+1,926,016 B) and 68,382,400 B on iOS (+1,899,344 B), over #418's `svg_options()`. At the old pin it was +1,939,392 and +1,915,008 B. It still brings a second `harfrust`, `skrifa` and `read-fonts`, now beside parley 0.12's.

### Timings

- **`just perf`:** layout, first open, theme and typography changes are level. The accessibility tree of a `pg1661` page takes about 125 µs, from 108. The chat's frame on a long reply, 3 alternating runs: median 0.49–0.50 ms from 0.57–0.61, p95 1.09–1.27 from 1.29–1.97, max 16–27 from 15–24. It still draws 31 frames a second on the modelled 120 and 60 Hz links.
- **`just corpus`:** the same page counts and missing glyphs on both sides. The book's parley and swash didn't change, so saved positions hold.
- **`cargo test -p ook-ui --test app`,** 3 runs: 11.89 / 11.44 / 11.37 s before (15,308 files in `deps`), 11.74 / 11.94 / 11.51 s after (20,309).
- **iOS stack guard** (Debug, limit 512 KB): `new_view` 48 KB; the app's part of the attach path 36 KB. Rune's `attach_layer` itself is no longer built in Ook's objects, so the guard follows `start_runtime` (#417).

### The simulator

A throwaway iPhone 17 (iOS 27.2), deleted afterwards. The library, the book, Aa, the Theme list and Night, the ToC, the scrubber, swipes, the selection menu, the Speak popup (not played), the chat and Settings all work. The app's CPU time over 10 s at rest rose by 0.00 s on the page, the ToC and after a scrub, 0.01 s under the selection menu, and 0.05 s with the popup, the chat or Settings open.

## Rune `6069225` on the iPhone (#417)

Measured by an agent on 2026-12-24, 12:07–12:41, on the iPhone 13 Pro (iPhone14,2), 390 × 844 pt, connected over Wi-Fi (`localNetwork`), under `measuring-on-device.md`'s storage rule (available space 29.49 → 23.63 GB; no stop fired). Release probe build of `main` @ `90c9635` plus [`probe-stack-366.patch`](agents/probe-stack-366.patch), `OOK_DEV_BUILD=1`, stamp `ook: 16573f2`, a local commit never pushed. Fixture and corpus books in probe libraries only, synthetic touches, no key, no keychain call, no chat. Six Animation Hitches traces.

**Old figures come from earlier rounds on Rune `47afa67`, on older app builds** (#302, #329, #366, #410's check), so a difference isn't necessarily Rune's. No old build was measured beside this one.

| Reading (three runs unless said) | Budget | Old | Now | Verdict |
|---|---|---|---|---|
| Cold launch, process start → first view run | < 1 s | 89.6 / 97.5 / 93.5 ms (#366) | 83.5 / 87.5 / 87.5; again 90.3 / 90.3 / 92.0 ms | pass |
| First open, pg1661 | < 300 ms | 92.8 / 92.5 / 94.6 ms | 97.0 / 88.2 / 88.3; again 92.2 / 92.1 / 93.0 ms | pass |
| First open, `pgimg-1342` | < 300 ms | 121.8 / 113.0 / 111.9 ms | 112.8 / 108.9 / 112.9 ms | pass |
| Footprint, pg1661 open | record | 163.2 / 152.6 / 163.3 MB (#302) | 165.4 / 148.0 / 165.3; again 160.0 / 160.1 / 165.3 MB | level |
| … after a memory warning | record | 151.3 / 145.8 / 151.4 MB (#302) | 160.6 / 147.3 / 160.5; again 157.7 / 157.8 / 160.3 MB | **higher** |
| 20 edge-tap turns, a count in flight (1 trace) | 0 hitches; first slide present ≤ 516.7 ms | 0; 503.0–508.2 ms, 20 of 20 (#366); 508.8–518.1 ms (#329) | 0; 508.0–509.6 ms, 20 of 20; no missed frame in any slide's first 340 ms | pass |
| 10 s scrub drag (1 trace) | flag any hitch | 0; 1,190 presents, p50 8.34, p95 8.58, max 24.8 ms | 0; 1,195, p50 8.33, p95 8.68, max 25.5 ms | pass |
| Folio tap → scrubber's first present (#413) | ≤ 16.7 ms | first show 28.1 / 22.2; later 13.5 / 14.7 ms | first show 7.1 (scrub trace), **212.7**, **26.9**; later 14.1 / 3.2 ms | **flag** |
| ToC flings, present gaps in each fling's first second (2 traces × 4) | flag any hitch | none | 0 hitches; **p50 12.8–13.3 ms**, p95 16.4–19.6, max 23.0 | **flag** |
| Acknowledgements flings (2 traces × 3) | flag any hitch | none | 0 hitches; p50 8.33–8.34, p95 9.0–10.2 ms | pass |
| First Speak, main thread (#411) | 16.7 ms | 171–176 ms | 167.0 / 167.3 / 168.0 ms | **flag**, as before |
| … pick → `Started` | 500 ms | 181–182 ms | 172.4 / 173.6 / 177.5 ms | pass |
| Later Speak → `Started`; popup Play → `Started` | 250 ms | 27.8–36.6; 10.6–24.4 ms | 29.5–39.0; 9.8–10.5 ms | pass |
| Longest main-thread pass, reading's end (6 runs) | ≤ 16.7 ms | 14.5 / 14.9 / 14.1 ms | 9.5–12.9 ms | pass |
| … popup Stop (#416, 6 runs) | ≤ 16.7 ms | 36.8 / 41.5 / 36.4 ms | 42.2 / 25.4 / 36.2; 10.8 / 7.4 / 68.1 ms | **over**, 4 of 6 |
| … Stop Speaking (6 runs) | ≤ 16.7 ms | 11.2 / 16.1 / 19.0 ms | 19.5 / 24.6 / 17.9; 17.2 / 25.6 / 23.1 ms | **worse**, 6 of 6 over |
| … tap dropping the selection (#416, 6 runs) | ≤ 16.7 ms | 249.7 / 191.3 / 266.5 ms | 41.8 / 8.7 / 9.8; 8.6 / 8.0 / 8.4 ms | **much better** |
| … the same tap's control, no session call (6 runs) | | 14.9 / 116.6 / 32.8 ms | 43.8 / 20.4 / 20.0; 35.3 / 19.7 / 19.8 ms | record |
| Frames stop after popup Stop (6 runs) | ≤ ~800 ms | 400–405 ms | 400–417 ms | pass |
| While reading, 10.5 s (#412) | 0 frames; wake-ups flagged | 0 frames; 930 / 924 / 927 wake-ups | 0 frames; 931 / 928 / 929 | as before |
| Scrubber shown: last frame / wake-up | ~800 ms, then 0 | 724–725 / 800–810 ms | 726–730 / 802–813 ms | pass |
| Scrubber hidden | ~800 ms | 707–710 / 791–794 ms | 707–714 / 784–799 ms | pass |
| Still page, 10 s from 8 s | 0 / 0 | 0 / 0 | 0 / 0 | pass |
| Library after Close: last wake-up | 0 / 0 | 176–179 ms (#329, from touch-down) | 85–93 ms from the lift | level |
| Aa panel opened: last wake-up | 0 / 0 | 596–607 ms (#329, from touch-down) | 502–526 ms from the lift | level |
| ToC open and numbered: last frame / wake-up | 0 / 0 after | 433–449 / 518–535 ms | 442–448 / 519–526 ms | pass |
| ToC numbers landing: last frame / wake-up | ~800 ms | 192–208 / 277–294 ms | 191–192 / 269–277 ms | pass |

Times after a tap count from the finger's lift unless the row says otherwise. The traces record only the touch-down, so their release is that + 80 ms.

### What isn't explained

- **The 212.7 ms first show** (`folio0`, the trial trace, pg1661): presents ran every ~8 ms from 9.7 to 79.7 ms after the touch-down, then none until 292.7 ms. A second trace on the same book read 26.9 ms. Three console runs showed the press → scrubber view run in 0.4 ms and polls every ~8 ms after it (no trace was running).
- **ToC flings** alternate between about 8.9 and 16.1 ms: `8.9 16.1 8.9 16.1 8.9 16.1 20.3 1.9 19.4 17.9`. One console run with `Q@` read main-thread passes of p95 5.55 and 6.29 ms (max 16.2 and 25.3) in two ToC flings. There is no reading of the ToC flings on the old Rune.
- **Stop Speaking:** the one long pass starts 0.6–0.7 ms before the stop and is nearly all CPU (wall / CPU ms): 19.47 / 18.24, 24.60 / 23.12, 17.93 / 16.63, 17.24 / 16.22, 25.56 / 23.33, 23.13 / 20.88.
- **The footprint after a warning** fell by 0.7–5.0 MB from the open book's; #302's fell by 6.8–11.9 MB.

### Runs not counted, and not read

- The first Speak and rest blocks were started at the same time by mistake and ended each other's app. All of them were discarded, the libraries reseeded and both blocks run again.
- A short trial (`s0`, the `folio0` trace, `folcheck1`–`3`) checked the logs and the trace first. `folio0`'s 212.7 ms is kept above.
- **Not read:** the chat (it needs Ask AI), the first launch after an install, power, anything audible, a real finger or Home press, the keyboard.

### After the round

The probe folder is gone and the plain Release app of `90c9635` is installed (SHA-256 of the copy that was installed begins `e244fec900d65cf9`). The user's library folder is there, the dev library too, and Ook isn't running. The phone needs a restart to free Instruments' data.

## Without `metal-wgsl-compiler` (after #420)

Measured by an agent on 2026-12-24, an Apple M1 Pro. "Before" is `main` at **`35dca7d`**, "after" the same with the feature off (Rune `6069225`). Release, #306's commands; "stripped" is `strip` on a copy.

| Binary | Before | After | Change |
|---|---|---|---|
| macOS `ook-macos` | 73,727,152 B | 72,513,472 B | −1,213,680 B |
| iOS `Ook.app/Ook` | 66,505,120 B | 65,309,696 B | −1,195,424 B |
| macOS, stripped | 59,997,264 B | 58,930,864 B | −1,066,400 B |
| iOS, stripped | 53,415,312 B | 52,406,808 B | −1,008,504 B |

- **Headless `--snap` draws through the Metal pipelines at this pin** (with `RUNE_DISABLE_METALLIB=1` it fails on the uber shader, before and after). 58 snaps (library, book, ToC, Aa, scrubber and its bubble, illustrated pages, delete dialog, selection, Settings; macOS and phone sizes) and 6 of the chat panel are pixel-identical before and after. The CPU-painter note in `running-the-app.md` dates from an earlier pin.
- **The simulator** (a throwaway iPhone 17, iOS 27.2, deleted afterwards), Debug and Release without the feature: the same screens, plus the selection menu and the Speak popup with a silent fake voice, drew with no shader error in the log.

### Other savings, looked at and not taken

Released binaries, against the "after" above (72,513,472 B and 65,309,696 B); MB is 10⁶ bytes. The feature rows are temporary edits of `Cargo.toml`; the profile rows a temporary `[profile.release]` (environment variables don't reach Xcode's cargo step).

| Change | macOS | iOS | macOS / iOS, both stripped | Confidence | Risk |
|---|---|---|---|---|---|
| Strip the shipped binary, keeping a dSYM | −13.58 MB | −12.90 MB | (this is the strip) | size measured; symbolication untried | Crash reports need the dSYM of that exact build. Rust has no line tables here (`debug` is off): add `debug = "line-tables-only"` and `split-debuginfo = "packed"`, run `dsymutil`, then strip, then sign. Xcode may already strip an archived iOS app (not checked). |
| `lto = "fat"`, `codegen-units = 1` | −18.65 MB | −14.02 MB | −12.35 / −9.38 MB | size measured | Never run. Much longer Release builds; timings must be re-read. (Thin LTO: only −0.47 MB on macOS.) |
| `panic = "abort"` | −13.41 MB | −12.04 MB | −10.93 / −8.76 MB | size measured | **Don't**: Ook's `catch_unwind` around image and cover decodes, the count and the layout worker would become crashes, and Rune uses it too. |
| Both of the above | −25.33 MB | −20.13 MB | −17.71 / −14.03 MB | size measured | As above. |
| Rune's `jpeg` `gif` `webp` `icc` `svg-raster` off (#309) | −0.44 MB | −0.44 MB | −0.41 / −0.41 MB | builds; never run | Low: Ook decodes its own images. Nearly all of it is `svg-raster` (0.40 MB); `jpeg`, `gif`, `webp` save nothing, `icc` 0.05 MB. |
| … and `svg` too | −1.16 MB | −1.12 MB | −1.05 / −0.99 MB | builds; never run | Medium: colour SVG icons would stop drawing. Needs snapshots. |
| `macos-standard-menus` off on iOS only (drops `desktop-shell`) | — | −0.49 MB | — / −0.29 MB | builds; never run | Medium: needs target-specific features; `rune-kit` and Ook must still draw the same. |
| System SQLite instead of bundled | up to ~1.0 MB | similar | — | symbol sizes only | Reverses ADR-0006. |
| Apple's TLS instead of rustls and ring | up to ~0.9 MB | similar | — | symbol sizes only | A code change in `ook-ai`. |

Nothing else reaches 0.3 MB: the duplicate crates (`base64`, `miniz_oxide`, `getrandom`) are small, the bundled book fonts (about 5.9 MB) and Inter are used, and Rune's copy of IBM Plex Mono is 0.16 MB.

## The `dist` profile: fat LTO and stripped binaries (after #425)

Measured by an agent on 2026-12-25, an Apple M1 Pro, Xcode 27.3, Rune `6069225`. "Before" is `main` at **`83a1c18`** (`release`), "after" the same with `[profile.dist]` (fat LTO, one codegen unit, line tables) and the binary stripped. `just bundle-macos` (signed ad hoc), and `xcodebuild -configuration Release -destination generic/platform=iOS CODE_SIGNING_ALLOWED=NO`. The load average swung from 3 to 230 with other apps, so build times are rough.

| Size | Before | After | Change |
|---|---|---|---|
| macOS `ook-macos`, shipped | 72,110,000 B | **46,330,816 B** | **−25,779,184 B** |
| iOS `Ook.app/Ook`, shipped | 65,309,928 B | **43,025,336 B** | **−22,284,592 B** |
| macOS, not stripped | 72,110,000 B | 56,512,264 B (53,859,248 B without line tables) | |
| iOS, not stripped | 65,309,928 B | 51,424,848 B | |
| macOS / iOS `release`, stripped only | | 58,632,704 / 52,406,808 B | |
| `Ook.app`, sum of files, macOS | 73,837,553 B | 48,058,369 B | |
| `Ook.app`, sum of files, iOS | 66,699,998 B | 44,415,406 B | |

A dSYM is ~235 MB, kept zipped at 62 MB (macOS) and 66 MB (iOS).

| Build (macOS unless said) | `release` | with fat LTO |
|---|---|---|
| Clean `-p ook-macos` | 149 s | 386 s (448 s through `just bundle-macos`) |
| After touching `ook-ui` | 8 s | 268 s |
| Clean `-p ook-ios`, device | 137 s | 350 s |
| After touching `ook-ui`, iOS | 7 s | 248 s |
| `just perf`'s build, after touching `ook-ui` | 25 s | 513 s |

That's why it's a profile of its own: `just perf`, `just corpus` and `just walk` stay on `release`.

**Speed.** `just perf` three times under each profile, alternated, nothing else building. Over 29 readings (layout, restyle, count, raster, decode, first open, theme and typography change, chat frame, accessibility tree, saves) the median ratio after / before is 0.93. Layout, restyle and the page count are 5–10 % faster. None is slower beyond its own run-to-run spread. `just corpus`: the `corpus …` result lines are identical in all six runs; the test itself took 121 / 121 / 114 s before and 113 / 110 / 106 s after. Shipped macOS process load (exit on a bad flag, 40 alternated runs): 7.5 → 7.1 ms median. Simulator footprint, three alternated launches: library 45–58 MB and a book open 93–134 MB, in both.

**Stack.** The iOS launch path, on the linked app: 154 KB before and after (budget 512 KB; the largest frame 64 → 80 KB). A deeply nested book on a 2 MiB thread (the layout worker's and the count's) overflows above ~729 nested elements on `release` and ~704 on `dist`: **no limit guards either**.

**Same output.** 60 `--snap` scenes (macOS and phone sizes) and 15 chat-panel snapshots are byte-identical between the two profiles (both built with debug assertions, which `--snap` needs). `cargo test --workspace --profile dist`: 1151 passed, 34 ignored, and two `missing_glyph*_log*` tests failed, as they do on `release` (they assert a debug-only log).

**Crash reports.** A temporary `abort()` in `ook-ui`, on a stripped macOS build (no window) and a stripped simulator build: `atos` on the saved dSYM gave the function, file and line of each frame, the inlined one included (`running-the-app.md`). Not tried on a phone's report.

## The Rune bump to `f45386f` (#440)

Measured by an agent on 2026-12-28 and 29. "Before" is `main` at **`301bfd8`** (Rune `6069225`), "after" the bump on top of it at `4f8b550` (Rune `f45386f`, 862 commits on). One Mac, one heavy build at a time. No device, no real Mac window, no user book, no real key, no speech aloud. Two small commits came after the sizes and timings and weren't measured: the chat's selection reset, and where Speak's popup sits.

### Binary sizes (shipped `dist`, stripped)

| Binary | Before | After | Growth |
|---|---|---|---|
| macOS `ook-macos` | 46,699,280 B | 48,635,696 B | **+1,936,416 B (+1.85 MiB)** |
| iOS `Ook.app/Ook` | 43,140,200 B | 44,781,280 B | **+1,641,080 B (+1.57 MiB)** |
| macOS, not stripped | 56,658,152 B | 59,046,280 B | +2,388,128 B |

Both are over the 1 MiB at which Ook asks. **The user accepted the growth on 29 December 2026.** It's spread over Rune's own crates (runtime +295 KB, UI kit +268, core +197, painting +113, text +90); no single feature was found to switch off.

### Timings

`just perf`, medians, before → after:

| Reading | Before | After |
|---|---|---|
| Page count, `pg1661`, phone / Mac size | 220 / 204 ms | 221 / 208 ms |
| First open, `pg1661` | 48.8 ms | 46.5 ms |
| First open, humanist at 150 % | 46.1 ms | 46.4 ms |
| First open, Waste Land | 27.5 ms | 30.5 ms (within its spread) |
| First open, Eliot | 80.9 ms | 81.9 ms |
| First open, `pgimg`, fresh / illustration | 70.6 / 73.1 ms | 70.4 / 73.9 ms |
| Theme / typography change | 4.05 / 35.45 ms | 3.95 / 35.25 ms |
| Chat frame, long reply | 1.11 ms | 1.07 ms |
| Accessibility tree, `pg1661` page | 124.7 µs | 122.5 µs |

- **`just corpus`:** the same page counts, so saved positions hold.
- **`app` tests,** 3 runs: 613 in 12.73 / 11.16 / 11.66 s before (114,900 files in `deps`), 620 in 12.69 / 11.61 / 11.38 s after (149,804).
- **iOS stack guard** (Debug, limit 512 KB): 38 and 51 KB.
- **Screens:** 86 scenes differ only by the build stamp, 2 stray pixels in each of two scenes, and grain of up to 6 levels in 256 round the chat's and the selection's shadows (Rune's headless capture ignores Ook's `.dither(false)`). 56 scenes draw 0 frames at rest.
- **Glass:** the ToC's and Aa's shadows are now eight bands round the panel, none across its middle; before, two full boxes. What that does to the ToC's flings is the phone's to say (#422).

### The simulator

A throwaway iPhone 13 Pro (iOS 27.2, 390 × 844 pt), deleted afterwards, at `734de76` plus the local probe: Rune's silent fake voice, a scripted chat reply, probe libraries of `pg1661`.

| Check | Result |
|---|---|
| Selection menu up, tap Aa | one tap: menu and selection gone, Aa open |
| Selection menu up, tap Speak's button | one tap: Stop becomes Play, the selection stays |
| Double tap at the page's edge, 250 ms apart | no turn; the nearest text selected, menu up |
| Two taps there, 1 s apart | two turns |
| Double tap on a word | the word selected, menu up |
| Chat, text selected, tap a link | the selection goes, the link isn't followed; the next tap opens it |
| 16 s at rest: page, reading, Play shown, Aa open | 0 polls, 0 view runs in each |

**Found there:** iOS's selection menu now always opens over the text (Rune `42be950b`), where before it opened under a selection in the upper half of the page. It covered Speak's button on those lines. So the user chose, on 29 December, to have the button under the selection on iOS, 28 pt off the text.

**The button with the real menu up,** at `d6dee40` plus the probe, on throwaway simulators (iPhone 13 Pro and iPad Pro 11-inch, iOS 27.2), each upright and on its side. The menu opened over the text every time, the first line included, and one tap on the button closed it and worked the button.

| The selection | The button | Room between the menu and it |
|---|---|---|
| a word on the first line, mid-page, and low on the page | 28 pt under the text | 65 pt |
| a word on one of the last two lines | 66 pt over the text, past the menu | 7 pt |
| the whole page | at the page's side, halfway down | 115–510 pt |

**Not checked off the phone:** the main thread's hold at the first Speak (#411), the ToC's flings (#422), the Silent switch, other apps' audio, a real call, VoiceOver itself.

### The iPhone round (#411, #422)

iPhone 13 Pro, 2026-12-29, at `3d06ca9` with the local probe (`aa951ad`), fixtures only.

| | Rune `6069225` | Rune `f45386f` |
|---|---|---|
| First Speak: longest hold on the main thread, pick to `Started` | 144–163 ms (#436, 5 launches) | **18.0–38.0 ms** (8 launches); mark 16.7, missed by a little |
| … pick → `Started` | 200–205 ms | 179–190 ms |
| ToC fling, time on screen, p50 | 12.5 ms | **8.33 ms** (16 flings) |
| … GPU per frame, p50 | 12.6 ms; 10.6 with #439 | 8.3 ms, so no room to spare |

The first launch after installing held once for 223 ms, and none of the eight after it did. After a restart, on the old Rune, there was no longer hold than usual (154 s and 315 s after boot). By hand, all as expected: Speak with the Silent switch on and music playing, Stop, leaving the app, an alarm, and the button's place.

## Rune's unused image decoders, SVG icons and spellcheck (#309)

Measured by an agent on 2026-12-30, an Apple M1 Pro, Rune `f45386f`. "Before" is `main` at **`07338d5`**, "after" the same with `jpeg`, `gif`, `webp`, `svg`, `svg-raster`, `icc` and `spellcheck` off. No device, no simulator, no real Mac window, no user book, no key.

### Binary sizes (shipped `dist`, stripped)

| Binary | Before | After | Change |
|---|---|---|---|
| macOS `ook-macos` | 48,635,696 B | 47,709,664 B | **−926,032 B** |
| iOS `Ook.app/Ook` | 44,781,280 B | 43,911,864 B | **−869,416 B** |
| macOS, not stripped | 59,046,152 B | 57,970,376 B | −1,075,776 B |

iOS is `xcodebuild -configuration Release -destination generic/platform=iOS CODE_SIGNING_ALLOWED=NO DEBUG_INFORMATION_FORMAT=dwarf` (the last so no dSYM is added to `ook-dsyms`).

### Each feature (macOS, `release`, stripped, so not the `dist` figures)

Against a base with the five image features and `svg` off, 60,509,024 B:

| Feature | Saves | Kept or dropped |
|---|---|---|
| `jpeg`, `gif`, `webp`, `svg-raster`, `icc` together | 414,624 B | dropped: nothing in Ook decodes through Rune |
| `svg` | 566,480 B | dropped: neither app links an icon naming its own colours |
| `spellcheck` | 85,776 B | dropped: no field asks for it |
| `aat` | 33,280 B | kept: under 50 KB |
| `autohint` | 16,848 B | kept: under 50 KB |
| `tt-hinting` | 82,960 B | kept: small CJK text blurs without it |
| `partial-damage` | 502,864 B | kept: speed and battery |
| `retained-paint` | 1,854,032 B | kept: speed and battery |
| `layer-effects` | 1,955,184 B | kept: the glass |
| `virtual-list`, `text-selection` | 0 | kept: `rune-kit` and `text-edit` turn them on |

**Not taken:** `macos-standard-menus` on iOS. It brings `desktop-shell` there, which the table after #420 put at about 0.29 MB stripped. Dropping it needs per-target features and a device or simulator check: it also gates the iOS view's native menu methods.

### Same output

71 pictures at a macOS and a phone size are byte-identical before and after: 57 `--snap` scenes (library, the book in each theme, `fixtures/images.epub`'s pages, ToC, Aa, the scrubber, Settings) and 14 from a temporary headless test (selection, the Speak popup, and a chat reply with code, a table, image alt text and colour emoji, in each theme).

### What's left in the iOS binary

Code (`__TEXT,__text`, 30.5 MB) by the crate in each symbol's name, from an unstripped `dist` build. With fat LTO, inlined code counts for its caller, so read these as rough.

| Crate | Code |
|---|---|
| `rune_runtime` | 5.89 MB |
| `core` (generic instantiations) | 2.50 MB |
| `rune_runtime_paint` | 2.14 MB |
| `rune_text` | 2.06 MB |
| `rune_kit_core` | 1.46 MB |
| `rune_el` | 1.12 MB |
| SQLite (C) | 0.85 MB |
| `rune_render_core` | 0.78 MB |
| `rune_render_fx` | 0.75 MB |
| `std` | 0.70 MB |

Data is mostly `__TEXT,__const` (8.7 MB), where the bundled fonts are (about 5.6 MB of TTF).

## A mounted page held once on iOS (#233)

Measured by an agent on 2026-12-30, on a throwaway simulator (iPhone 14, 390 × 844 pt at 3×, iOS 27) and the Mac. **No iPhone reading yet**: the round is prepared, not run. One Release probe build held both variants (`OOK_PROBE_CPU=1` keeps the old copies), run in turn, each launch on its own fresh library. Sizes are MiB, written "MB".

**What holds a page's pixels while reading** (1170 × 2085 px in the headless run, 9.3 MB; 10.2 MB for the 1170 × 2289 page of #186):

| Copy | Before | After | How known |
|---|---|---|---|
| `Pixels`' bytes, five mounted pages | 5 pages | the ones with no texture yet: 1 after a turn, 2 after an open | headless probe on a GPU-backed atlas; `MALLOC_LARGE` below |
| Textures: the page on screen, one each side, one more just after a turn | 3–4 pages | the same | headless probe; four seen on the iPhone in #186 |
| Packed copies, five | none | 0.04–2.8 MB each, 0.4–1.0 for text | the probe's lines |
| Rune's atlas, CPU side | none | none | read 0 in the headless probe |
| The worker's raster | moved into `Pixels` | the same | source |
| The upload's staging | one page, for a frame | the same | source, not measured |

**Which screens it's for.** Only pages of up to 12 MB are packed: the four a key's or a tap's turn has then fit in the 48 MB of textures Rune keeps. A larger page keeps its bytes, as before. Each was opened upright on its own throwaway simulator (iOS 27.2), pg1661 at spine 3, and turned nine or ten times (the 13" iPad's taps missed: no turns).

| Page | px | MB | Packed |
|---|---|---|---|
| iPhone Duo, as it starts (its other screen not measured) | 1146 × 1764 | 7.7 | yes |
| iPhone 13 Pro | 1170 × 2121 | 9.5 | yes |
| iPhone 17 Pro | 1206 × 2166 | 10.0 | yes |
| iPhone Air | 1260 × 2262 | 10.9 | yes |
| iPhone 15 Pro Max | 1290 × 2349 | 11.6 | yes |
| iPhone 14 Plus | 1284 × 2367 | 11.6 | yes |
| iPad mini (A17 Pro) | 1488 × 2050 | 11.6 | yes |
| iPhone 16, 17 and 18 Pro Max | 1320 × 2412 | 12.2 | no |
| iPad (A16) | 1640 × 2144 | 13.4 | no |
| iPad Pro 11" (M5) | 1668 × 2204 | 14.0 | no |
| iPad Pro 13" (M5) | 2064 × 2536 | 20.0 | no |

**When a page is unpacked** (headless, 120 Hz):

- **After a memory warning or the background,** in the next frame, the page on screen and its neighbours.
- **When Rune evicts the page two back,** 90 drawn frames after a turn, unless another turn comes first. Ten **key** turns 6 to 200 frames apart unpacked none during a slide, 51 frames long, at four sizes from 9.5 to 20 MB. Swipes differ (below). Without the 12 MB limit, a page just over it was unpacked in every slide from 60 frames apart on, and a 20 MB page in every slide at any pace.
- **In swipes, on pages over 9.6 MB.** Once a finger drags, all five mounted pages on an iPhone have textures. Eight swipes a run of 18 frames, 75 or 96 frames apart, after ten key turns, at each device's page size:

  | Page | Five textures | Forward | Back | Forward and back in turn |
  |---|---|---|---|---|
  | 13 Pro, 9.5 MB | 47.3 MB | none | none | none |
  | 17 Pro 10.0, Air 10.9, 15 Pro Max and 14 Plus 11.6 | 49.8–58.0 MB | none | one a swipe from the second on, in the drag's 3rd frame | none |
  | iPad mini, 11.6 | at most four, 46.5 MB | none | one in the first swipe's slide, then none | one a swipe from the second on, 13 or 14 frames into the slide |

  The iPhones' is the page two ahead, over the 48 MB; the iPad mini's is the 90-frame rule. (With frames drawn only while something moves, as on a device. The run that also drew them at rest changed only the iPad mini's: with swipes 96 frames apart, one a swipe in every direction, 9 frames into the drag. #444's review saw it in a slide's 18th frame.) After swipes forward the iPhones' starts later: after six, from the third swipe back. **The line stays at 12 MB all the same:** a strict five-page line, 9.6 MB, would take the saving from every iPhone in the second row to spare about 2 ms when paging back, and nothing is ever blank.
- **Under a finger, if it drags for long:** a drag held after a turn isn't a new turn, so the 90 frames can run out during it. With the drag begun 45 frames after the turn, two pages were unpacked in its 102nd frame; begun after 60, one in its 30th; after 80, one in its 10th. At rest no frames are drawn on a device, so there it's a drag of more than about 40 frames after a finished slide.

**Footprint in the simulator** (an iPhone 14, before the 12 MB and 40 % limits, which don't touch its pages), medians of three runs, old → new. The simulator doesn't count textures in it, so these are the CPU side only.

| | pg1661 spine 3 | `pgimg-1342` spine 2 |
|---|---|---|
| Book open | 89.4 → 61.0 | 93.0 → 69.3 |
| After 20 turns | 84.2 → 47.0 | 93.1 → 47.5 |
| After a memory warning | 98.9 → 61.9 | 98.2 → 73.1 |
| `MALLOC_LARGE`, open / after 20 turns | 47.3 / 47.3 → 18.9 / 9.5 | 47.3 / 47.3 → 22.8 / 11.6 |

- **No turn landed on a page that wasn't drawn**: 21 turns in each of the 12 runs, 0.8 s apart.
- **A memory warning, and coming back from the background**, unpack three pages in the next frame, 2.0–5.0 ms each in the simulator. On the two returns recorded, the last was in 25 and 15 ms after `entering-foreground`. No frame of either recording was blank.
- **Packing** takes the worker 0.5–2.4 ms a page (median 1.9), unpacking 0.6–2.0 (median 1.5), over 44 pages of four books on the Mac in release. Every packed page's raster comes that much later. A page that would pack to over 40 % of its raster isn't packed; noise packs to 75 %. In the simulator packing's median was 2.2–2.8 ms beside rasters of 9–13.
- **`just perf`, `main` against this change**: the raster's median is 7.6 ms in both. It never takes the iOS path, so it only shows that the Mac's didn't move; `main`'s run was the noisier.
