---
id: 04
title: Assess Blitz as a future full-fidelity rendering path
labels: [wayfinder:research]
status: open
assignee:
blocked_by: []
---

## Question

Is Blitz (DioxusLabs/blitz: stylo + taffy + parley + vello) a viable later path for full publisher-CSS fidelity inside a native app?

- Current status/maturity, CSS coverage, XHTML handling.
- Can it render into an externally owned wgpu surface/texture or offscreen, so a non-Dioxus UI (e.g. Rune) can embed it?
- Pagination support (CSS columns / fragmentation) or how we'd paginate its output.
- Text selection, hit testing, accessibility; iOS/Android support; binary size.
