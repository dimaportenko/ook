---
id: 01
title: Inventory ook-reader for the port
labels: [wayfinder:research]
status: closed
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

## Resolution

**The renderer is the only part that has to be rewritten from scratch. Roughly 2,900 production lines and 5,000 test lines port.**
- WebKit does the rendering today: two sandboxed iframes with about 1,150 lines of injected JS/CSS handle column pagination, anchor save/restore, gestures, theming and the two-slot chapter transition. The native book view must take all of that over.
- These port with no Dioxus references: settings, db, library, toc, ai, chat, secrets. These port once their HTTP and signal edges are cut: the pure parts of `epub.rs` and `nav.rs`. These must be rewritten: `ui/*`, `main.rs`, `window.rs`.
- **Position anchor = DOM selector path plus optional character offset** (for example `body > p:nth-child(23)@1042`). A native engine must produce the same `nth-child` paths over the same XHTML, or imported positions fall back to the top of the chapter.
- Data: `~/Library/Application Support/com.dimaportenko.ook-reader/` holds `library.sqlite3` (6 tables, no `user_version`, only `CREATE TABLE IF NOT EXISTS`) and `books/<uuid>.epub` plus cover files. The ADR-0006 move to sqlx is not landed.
- Keychain service `com.dimaportenko.ook-reader` holds `gemini-api-key` and `openai-api-key`.
- Tests worth keeping: the library, db, nav, epub, toc, ai and chat suites, the Sherlock fixture, and the `tests/webkit/` `giant-paragraph.xhtml` check that every page's anchor reopens on the same page.

Findings: branch `research/inventory-ook-reader` (d5eaa53), `research/inventory-ook-reader.md`.
