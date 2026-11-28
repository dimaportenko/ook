---
id: 04
title: Assess Blitz as a future full-fidelity rendering path
labels: [wayfinder:research]
status: closed
assignee:
blocked_by: []
---

## Question

Is Blitz (DioxusLabs/blitz: stylo + taffy + parley + vello) a viable later path for full publisher-CSS fidelity inside a native app?

- Current status/maturity, CSS coverage, XHTML handling.
- Can it render into an externally owned wgpu surface/texture or offscreen, so a non-Dioxus UI (e.g. Rune) can embed it?
- Pagination support (CSS columns / fragmentation) or how we'd paginate its output.
- Text selection, hit testing, accessibility; iOS/Android support; binary size.

## Resolution

**Viable with caveats, as a later path only. v1 stays on reader-owned typography.**
Blitz is beta (0.3.0-beta.6). It parses XHTML through xml5ever (`from_xml`) and can embed headlessly via `blitz-dom` → `blitz_paint` → any `anyrender::PaintScene`, so it could paint into Rune with a small adapter. The parley and taffy versions currently differ from Rune's. It has **no multi-column, fragmentation or `hyphens`**, so we would paginate one laid-out flow ourselves. Selection, hit-testing and accessibility exist but are basic. iOS is unverified. Licence is MIT/Apache, with Stylo under MPL-2.0.

Findings: branch `research/blitz-full-fidelity-path` (436fc5d), `research/blitz-full-fidelity-path.md`.
