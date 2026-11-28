---
title: Native rewrite of Ook Reader
labels: [wayfinder:map]
status: open
---

## Destination

A hand-off-ready spec for rewriting [`ook-reader`](../../../ook-reader) as a webview-free,
fully native Rust app: UI framework chosen (Rune on trial), book-content rendering approach
chosen and proven by spike, crate/module layout, slice order to full feature parity, and an
explicit cut list. Done when the native app's first slice could start with nothing left to decide.

## Notes

- **Domain:** EPUB reader. Vocabulary: `ook-reader/docs/glossary.md` (publication, spine,
  content document, ToC, fragment, override layer). Theming model: `ook-reader` ADR-0003.
- **Skills:** `grilling` + `domain-modeling` for grilling tickets; `research` for research
  tickets; `prototype` for prototypes. Rune docs: github.com/anomalyco/rune
  (`crates/rune/README.md`, `examples/`, `crates/rune-kit/README.md`).
- **Standing decisions from charting (2026-11-28):**
  - "Native" = Rust GPU-drawn UI, one codebase, no webview, no platform widget toolkits.
  - Rune is **on trial**, judged by a spike against explicit fit criteria; fallbacks
    (gpui / Makepad) only if it fails.
  - Scope = **full feature parity** with `ook-reader`, sequenced reading-first, AI chat later.
  - Platforms: **macOS first**, **iOS a hard constraint**, Linux + Android later (tiebreaker,
    not veto). Core and book-layout engine must be **pure Rust, platform-free**.
  - Book rendering: **reader-owned typography** (XHTML → block model + allowlisted book CSS,
    ADR-0003 layering USER > author > RS over that subset), with a seam for a future
    full-fidelity engine.
  - `ook-core` crate (UI-free, ported from existing modules) + separate UI crate.
  - One-time **import** of `ook-reader`'s SQLite data; schema free to evolve after.
  - Position = spine index + layout-independent text anchor; page numbers always derived.
  - **Paginated** reading only; page-turn **behaviour parity** (gestures, chapter-boundary
    turns, reduced motion) via Rune springs.
  - Agent writes the code (no hand-writing rule in this repo).
- New repo: `~/work/home/ook`. `ook-reader` stays untouched as reference.

## Decisions so far

<!-- one line per closed ticket: - [title](NN-slug.md): gist -->

- [Assess Blitz as a future full-fidelity rendering path](04-blitz-full-fidelity-path.md): viable later with caveats (beta, no fragmentation, we paginate); embeddable via anyrender; not for v1
- [Inventory ook-reader for the port](01-inventory-ook-reader.md): only the webview renderer (~1,150 lines of JS/CSS) must be rebuilt; about 2.9k lines of logic port; anchors are `nth-child` DOM paths plus a character offset
- [Survey Rust building blocks for XHTML and a book-CSS subset](03-xhtml-css-building-blocks.md): roxmltree (+ entity pre-pass), simplecss behind a trait, own cascade, parley; hyphenation and pagination are ours
- [Audit Rune's capabilities for a native book view](02-rune-book-view-audit.md): selection, justify, images, runtime fonts and Android all fine; spans lack family and small caps; no hyphenation; pagination only through hidden parley internals; iOS is a bare host; battery manageable if our Swift host pauses CADisplayLink
- [Define the fit criteria Rune must pass](05-rune-fit-criteria.md): must draw our own parley layout with selection, run in the iOS sim through our Swift host, draw no frames at rest, select within a page, lay out a chapter in under 200 ms; needing a fork of Rune fails it

## Not yet specified

- **Pagination & locator mapping** — how laid-out lines split into pages, how a text anchor
  maps to/from a page, re-pagination on resize/theme change, per-chapter/per-book page counts. Must stay compatible with
  the existing `nth-child`-path + char-offset anchors (or define the new anchor format).
  Hangs on who owns layout.
- **Selection → chat** — selection model in the native book view, the chat panel, streaming
  markdown rendering, prompt templates UI.
- **Page-turn & gesture mapping** — how `ook-reader/docs/page-transitions.md` behaviour
  (two-slot chapter turns, preloading, swipe vs selection drag, trackpad) maps onto Rune.
- **Theme & typography application** — themes, fonts, sizes, margins applied to native layout;
  settings screen.
- **Book resources** — images, SVG covers, embedded fonts, internal/external links, footnotes.
- **Accessibility of book text** — AX tree for paginated native text (iOS VoiceOver, macOS).
- **Platform plumbing** — async runtime/network (reqwest, SSE) inside Rune's loop, keychain,
  window-frame autosave, iOS build/packaging without `dx`. iOS needs our own Swift host
  (Rune ships only `LayerHost`): pausing CADisplayLink when idle, Low Power/ProMotion pacing, native
  text input. Battery measured with Instruments.
- **Test strategy** — headless rendering/element-tree checks, ported unit tests.
- **Slice order for the spec** — the walking-skeleton sequence to parity.
- **Fallback framework evaluation** — only if the Rune spike fails the fit criteria (i.e. a
  must-have needs a Rune fork).
- **Scroll reading mode** — maybe, later; not part of parity.

## Out of scope

- Google Drive sync (ADR-0005) — never built in `ook-reader`; not part of parity.
- Page-curl / skeuomorphic turn effects.
