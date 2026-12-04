# PROTOTYPE: VoiceOver on a paginated page (throwaway)

Answers [Spike VoiceOver reading of a paginated page](https://github.com/dimaportenko/ook/issues/23).
Built on the Rune book spike (`prototype/rune-book-spike`, ook #7). Never merged.
Rune is bumped from `e9233e3` to `dev` at `74dbc7f9f` (2026-12-04), which added
`positioned_text` TextRuns (#3242) and an iOS accessibility bridge on `RuneView` (#3353).

## What changed in the view (`book-view/src/lib.rs`)

- Each page's text layer is split into one `positioned_text` per block, with role `heading`
  (level) or `paragraph`, inside the page element, which is a `selection_group` with
  `caret_browsing` (turn that off with `OOK_NO_CARET=1`).
- The current page is `role("document")`, labelled "Page n of m", with "Next page" and
  "Previous page" custom actions. Off-screen mounted pages and the raster are `a11y_hidden`.
- The turn zones are labelled buttons. A turn announces "Page n of m" (polite) and focuses the
  new page.

## Run

```sh
cargo test --release -p book-view -- --nocapture --test-threads=1   # headless AccessKit checks
OOK_AXPROBE=1 cargo run --release -p book-view                      # macOS NSAccessibility probe
ios/build-a11y.sh                                                    # iOS sim, RuneView + UIAccessibility walk
```

The outputs are in this folder: `tree-before.json` (unchanged view on the new Rune),
`tree-after.json`, `macos-nsaccessibility.txt` and `ios-out.txt`.

## What was run vs. not

- **Run:** the headless AccessKit tree and actions (`tests/a11y_dump.rs`); the NSAccessibility
  protocol called in-process on the main thread of the real macOS window
  (`src/axprobe.rs`); and the UIAccessibility elements of `RuneView` in the iOS 27
  simulator, walked from Swift, plus `accessibilityScroll`, custom actions and
  `accessibilityActivate` (`ios/A11yHost.swift`).
- **Not run:** VoiceOver itself, on either platform. No speech, no rotor, no read-all by
  ear. An external AX client needed an Accessibility permission this session did not have, so
  macOS was probed in-process instead.
