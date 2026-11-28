---
id: 02
title: Audit Rune's capabilities for a native book view
labels: [wayfinder:research]
status: closed
assignee:
blocked_by: []
---

## Question

Can Rune (github.com/anomalyco/rune, `dev` branch) host a paginated EPUB book view and the rest of the app? From primary sources (README, `crates/rune/README.md`, `rune-kit`, examples, source):

- Rich text: italic, size, weight, family, letter-spacing, small caps, colour, underline per span; paragraph alignment/indent/justification; hyphenation.
- Text measurement: can we get line boxes / line breaks / glyph positions to split text into pages? Is parley exposed?
- Inline and block images; custom drawing.
- Text selection across multiple paragraphs in app-drawn text; reading the selected string; link hit-testing.
- Runtime-loaded fonts (fonts embedded in an EPUB).
- Accessibility (accesskit) for long text.
- Platform status: macOS, iOS (simulator + device, packaging), Linux, **Android**.
- Async/background work (tokio, reqwest, streaming) integration with the app loop.
- Text input, scrolling lists, drawers/popovers, markdown rendering for chat.
- Maturity: pre-release risk, API churn, headless testing.
- Energy efficiency on mobile: on-demand rendering / idle at zero frames, animation settling, damage tracking, frame caching, present mode and ProMotion, background throttling — battery risk for a mostly-static reading app.

## Resolution

**Rune is good enough to put through the spike, but it has real gaps for book text and iOS. This comes from reading the source at `dev` e9233e3881e2; nothing was run.**
- **Strong:** cross-paragraph selection (`selection_group`) with the string readable back; justify and `text_indent`; link hit-testing; inline and block images; runtime fonts (`rune_text::add_font`); headless testing; Android has a Kotlin host and a CI-built APK.
- **Gaps:** `Span` has no per-span family, letter-spacing or small caps. There is no hyphenation. Pagination would go through `rune_text::TextSystem` and parley `Layout<Ink>`, which are public but mostly `#[doc(hidden)]` and pinned to parley 0.12. rune-kit has no drawer, only `on_edge_drag`.
- **Maturity:** pre-release, no releases, closed-PR policy, and an 8-crate `[patch.crates-io]` block that consumers must carry. Patching rune-text means maintaining a fork.
- **iOS:** only an embedding `LayerHost` on a `CAMetalLayer`. There is no in-repo app or packaging, and native iOS text input looks missing.
- **Battery: moderate, manageable, unmeasured.** The runtime rests once springs settle, with no caret-blink or ambient timers. But on iOS the host owns the `CADisplayLink` and every `frame()` is a full draw and present, so **we must write a Swift host that pauses the link when `animating == false`**. Low Power Mode, thermal and ProMotion pacing are macOS-only. There are no power measurements; §13 has an Instruments spike plan.

Findings: branch `research/rune-book-view-audit`, `research/rune-book-view-audit.md`.
