---
id: 01
title: Inventory ook-reader for the port
labels: [wayfinder:research]
status: open
assignee:
blocked_by: []
---

## Question

What exactly must the native app reproduce, and what ports as-is? From `~/work/home/ook-reader`:

- Feature inventory (user-visible behaviours, incl. keyboard/gesture/iOS specifics) with the file that owns each.
- Per-module portability: UI-free (ports to `ook-core` nearly unchanged) vs Dioxus/webview-entangled (must be rewritten), with rough line counts.
- Everything the in-webview JS does (`src/web/assets`: reader controller, pagination, anchors, selection, swipe) — behaviour the native book view must now own.
- SQLite schema and migrations (`src/db`), data dir location, keychain usage.
- Existing tests that encode behaviour worth keeping.
