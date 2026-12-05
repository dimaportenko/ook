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

To fill in on the device walk ([#46](https://github.com/dimaportenko/ook/issues/46)). The budgets and their fallbacks come from [#40](https://github.com/dimaportenko/ook/issues/40), [#20](https://github.com/dimaportenko/ook/issues/20) and [#24](https://github.com/dimaportenko/ook/issues/24).

- **Device:** _model_, iOS _version_, ProMotion: _yes / no_
- **Build:** _release / debug_, `main` @ _commit_
- **Rune pin:** _rev_

| Measurement | Value | Budget | Tool |
|---|---|---|---|
| Cold launch to first frame, no prewarm | | < 1 s (otherwise file a Rune issue for a `RuneView` prewarm) | Instruments App Launch |
| Frames over 10 s at rest | | 0 | Core Animation / Animation Hitches track |
| Display-link ticks over 10 s at rest | | 0 | Core Animation / Animation Hitches track |
| CPU at rest | | ~0% | Power Profiler |
| Time for frames to stop after a tap turn | | ≤ ~800 ms | Core Animation track |
| Power Profiler figure, 60 s of reading with a tap turn every 10 s | | baseline, no budget | Power Profiler |
| Rune chrome font setup on the launch path | | ≤ ~150 ms (otherwise a follow-up for `set_system_fonts(false)` plus a bundled fallback face) | Time Profiler, cold launch |
| GPU work in the background | | none | Instruments |

**Simulator watchdog:** _whether Rune's 60 Hz fallback watchdog ticks at rest in the simulator, and confirmation that it doesn't on the device._
