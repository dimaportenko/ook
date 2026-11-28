# Inventory of `ook-reader` for the native port

Source: `~/work/home/ook-reader` at HEAD `549b83d` (482 commits; read-only). All paths below are relative to that repo. Line counts are `wc -l` of the file, with the `#[cfg(test)]` tail split out where it matters (`prod` / `test`).

Stack today: Dioxus 0.7 desktop/mobile (`Cargo.toml:9`), `rbook 0.7` for EPUB, `rusqlite 0.40` (bundled), `keyring-core` + `apple-native-keyring-store`, `reqwest` (rustls) for AI, `pulldown-cmark` for chat markdown, `directories`, `uuid`. Targets: macOS desktop and iOS (Simulator).

The key structural fact: **the EPUB is rendered by WebKit, not by Rust.** Each chapter is served as XHTML through a custom asset handler, with CSS and JS injected into it, into one of two sandboxed `<iframe>`s. About 1,300 lines of JS/CSS implement pagination, anchors, gestures and theming inside those iframes. A native rewrite has to replace the *renderer* (XHTML+CSS layout, column pagination, text hit-testing, selection), not just the shell.

---

## 1. Feature inventory (with owning files)

### Library (`src/ui/library.rs` 359, `src/library/mod.rs` 951 [prod 233], `src/library/files.rs` 56, `src/db/books.rs` 109)
- Cover grid of books, sorted `COALESCE(last_opened_at, added_at) DESC, title` (`db/books.rs`, `list_books`). Opening a book "floats it to the top" (`touch_opened`).
- Import one or many `.epub` files: desktop uses a hidden `<input type=file accept=.epub multiple>` (`ui/library.rs:~320-340`); iOS uses `UIDocumentPickerViewController` via objc2 (`src/document_picker.rs`, 77, `cfg(target_os="ios")`).
- Import copies the file into the app dir as `<uuid>.epub` (`library/files.rs:22`). It reads title, author and cover through `rbook` (`epub.rs:264 read_metadata`) and writes the cover as `<uuid>.cover.<ext>` (jpg/png/gif/svg only, `epub.rs:112`). Re-importing the same canonical source path upserts: it keeps the row id, `added_at` and position, replaces the file and cover, and does not leak the old files (`library/mod.rs:67-115`, tests at ~331-500).
- A batch import continues past a bad file and reports "Imported N books[, M failed]" in a popover status (`ui/library.rs:60-100`, `add_all`).
- Edit mode toggles per-book delete buttons, with a confirm dialog (`ui/library.rs:101-260`). Remove deletes the row (cascade to position and book prompt template) plus the file and cover; a missing file is tolerated (`library/mod.rs:118`).
- Placeholder cover with title/author when a book has none (`ui/library.rs:260-290`, `assets/books/placeholder-2.jpg`).
- Covers are served over a `covers` asset route that accepts bare filenames only (path traversal guard, `epub.rs:199-233`).
- Settings button → settings screen.

### Reader (`src/ui/reader.rs` 779 [prod 474], `src/nav.rs` 305 [prod 211], JS in `src/web/assets/**`)
- Paginated, column-based reading. Pages are CSS columns, one page = one viewport width. The page count is per chapter. The page label is "N of M", or "…" until the count is known (`reader.rs:146`).
- Page turns: next/prev buttons (`NavRow`, `reader.rs:363`), ArrowLeft/ArrowRight keys both on the host div (`reader.rs:234`) and inside the iframe (`key-listener.js`), touch swipe, and desktop horizontal trackpad/wheel.
- Page turns roll over chapter boundaries. Next on the last page goes to the next chapter's first page. Prev on page 0 goes to the previous chapter's *last* page (`nav.rs:on_next/on_prev`, `Seek::Last`). Nothing happens at book start or end.
- Chapter transitions slide the incoming iframe in over the outgoing one (240–300 ms). The next chapter is preloaded into the standby iframe once the current one is ready (`reader.rs:212`, `reader-controller.js`).
- Dragging a page finger-follows, then settles (animated) or cancels. At a chapter boundary the drag reveals the preloaded neighbouring chapter.
- Tap (single, with no double-tap or long-press) toggles the chrome (title/chapter label vs. buttons) (`BridgeMsg::Tap`, `reader.rs:462`). A loading spinner shows until the first `ready:` (`reader.rs:339`).
- Internal links: a click on `<a href>` inside the book resolves against the spine and navigates, including to a fragment. External links are ignored (`epub.rs:157 resolve_internal_link`; TODO "External links support" is open).
- Table of contents popover. It is a flattened, depth-tagged list in reading order; entries naming no spine item are dropped; the current entry is the first one naming the current spine doc (`src/toc.rs` 171, `src/ui/toc.rs` 93). Picking an entry follows the link, fragment included. The chapter label in the header is the TOC label, or "Chapter N of M" as a fallback (`reader.rs:118`).
- Reading position: saved on every settled page turn as `(spine_index, anchor)` (see §3), restored on open. The page number is *not* stored; it is recomputed after layout.
- Reading settings drawer (`src/ui/drawer.rs` 334, `src/ui/settings.rs` 440): theme (Day/Sepia/Night), font family (Publisher/Old Style/Modern/Sans/Humanist), font size 75–250% step 25, line height 1.00–2.00 step 0.10, page margins 0.50–2.00 step 0.25, max line length 45–100ch step 5. All are persisted globally (`settings` table). Changing a value live-reflows the open chapter while keeping the reader on the same anchor.
- A "Reading settings" drawer also edits the *per-book* prompt template ("This book", "Following global" / "Custom template", "Use global").
- Safe-area handling for iOS: viewport `viewport-fit=cover`, 4× `env(safe-area-inset-*)` padding on `body`, and the theme background painted on `html` so the inset strip matches the theme (`main.rs:50`, `assets/main.css`, tests `main.rs:175-234`).
- macOS only: window frame autosave through `NSWindow.setFrameAutosaveName("ook-reader-main")` (`src/window.rs`, 34). The ordering matters under `dx serve`; see the file's doc comment.

### AI chat (`src/ai/*` 1,078 total, `src/ai_client/mod.rs` 68, `src/chat/*` 1,149, `src/ui/chat.rs` 289, `src/ui/markdown.rs` 109, `src/ui/settings_screen.rs` 125)
- Chat panel opened from the reader's message icon. If text is selected in the active page, it is taken (and the selection cleared) via JS `takeSelectedText()` and sent as an "ask" message built from a prompt template with `{title} {author} {chapter} {selection}` (`reader.rs:125 ask_message`, `ai/prompt.rs`). With no selection the panel just opens.
- Prompt template: global (Settings → AI) and per-book override, with a hard-coded **Ukrainian** default (`ai/prompt.rs:5-12`), `{selection}` is blockquoted, and the passage is capped at `MAX_PASSAGE_CHARS = 4000`. The effective template falls back book → global → default (`library/mod.rs:153-230`).
- Streaming replies over SSE. Providers: Gemini (`FlashLite`, `Flash`) and OpenAI Chat Completions (model `gpt-6-luna`). Thinking vs. text deltas, stop/cancel, reset, Enter sends (not Shift+Enter; not during IME composition, `ui/chat.rs:261`). Replies are rendered as markdown (`chat/markdown.rs`, a UI-free `pulldown-cmark` → block model; `ui/markdown.rs` → rsx).
- Model picker. The pick is persisted (`chat_model` table); if the saved model is no longer offered, it falls back to the first offered one (`main.rs:123`).
- API keys are held in the OS keychain (see §4). The settings screen shows "Key set / Not set / Secret store unavailable", plus Save/Forget (`ui/settings.rs:100-190`).
- Settings screen has sections "Reader theme" and "AI" (`ui/settings_screen.rs`).

### Not implemented (don't port yet): per-book/overall progress, external links, hide macOS title bar, spine navigation UI. Sync is designed but unbuilt (`docs/adr/0005`, `docs/milestones/05-sync/`). Annotations/search/bookmarks do not exist.

---

## 2. Per-module portability

Legend: **CORE** = UI-free, ports to `ook-core` nearly verbatim. **ADAPT** = pure logic with a thin Dioxus/webview/platform edge to cut. **REWRITE** = Dioxus/webview-entangled.

| Module | Lines (total / prod) | Class | Notes |
|---|---|---|---|
| `src/settings/{mod,theme,font,choice}.rs` | 774/8 + 62/53 + 70/58 + 43/14 | **CORE** | Pure data and steppers. 766 lines of `settings/mod.rs` are tests that assert on *generated CSS strings*. The numbers and clamp logic port. The `css_vars()/user_layer()/vars()/bootstrap_js()` code exists only to feed the webview and is dead in a native renderer. Replace it with direct style resolution. |
| `src/db/*.rs` | 254/97, 109, 93/37, 97/40, 73, 117/52 | **CORE** (swap the lib) | No Dioxus. `rusqlite::Connection`, single-threaded. ADR-0006 plans a move to sqlx; **not landed at this HEAD** (`Cargo.toml` still has rusqlite). |
| `src/library/{mod,files}.rs` | 951/233, 56 | **CORE** | Depends on `Rc<Db>`, `rbook`, `uuid`, `epub::{read_metadata, extension_for}`. 718 lines of tests, which are the most valuable behaviour spec in the repo. |
| `src/config.rs`, `src/clock.rs` | 70/31, 6 | **CORE** | App dir resolution (see §4). |
| `src/toc.rs` | 171/44 | **CORE** | Only needs `rbook`. 127 lines of tests. |
| `src/epub.rs` | 840/308 | **ADAPT** | Pure: `read_metadata`, `spine_hrefs`, `open_with_spine`, `link_target`/`resolve_internal_link` (percent-decode, fragment split, spine lookup), `extension_for`/`content_type_for`. Webview-only (drop or replace): `serve_epub_resource` (injects the CSS/JS bundle and rewrites resource paths to `dioxus://index.html/epub/…` via rbook's `PathRewrite::prefix`), `epub_response`, `use_register_*_handler` (5 `dioxus`/`wry` refs), `chapter_url`, `insert_{before,after}_head*`. A native renderer needs its own resource resolver, not an HTTP handler. |
| `src/nav.rs` | 305/211 | **ADAPT** | Page/chapter state machine is pure (`on_next`, `on_prev`, `Seek`, `Nav`, `restored_data`, `Pending`, `Phase`). It is wrapped in a Dioxus `Store`/`Signal` (`ReaderState`, 1 dioxus ref + `#[derive(Store)]`). Lift the transitions into a plain struct. |
| `src/ai/*` (completions, gemini, prompt, sse, mod) | 313, 318, 171, 82, 314 | **CORE** | `reqwest` + `serde` only. Includes SSE parsing, request bodies, `ChatProvider` trait, `AnyProvider`. Needs a tokio runtime. |
| `src/ai_client/mod.rs` | 68/17 | **CORE** | Builds a provider from `SecretStore` + `ChatModel`. |
| `src/chat/mod.rs`, `src/chat/markdown.rs` | 305/80, 844/314 | **CORE** | `Conversation` state machine (Idle/Thinking/Replying/Failed) and a markdown→block model. 755 lines of tests. |
| `src/secrets/*` | 109/1, 102/55, 76/40 | **CORE** (+platform) | `SecretStore` trait; `Keychain` impl is cfg(macos/ios); `Memory` test double. |
| `src/ui/reader.rs` | 779/474 | **REWRITE** | The bridge protocol (`BridgeMsg`, string wire format), the two-iframe plumbing, `document::eval` calls. The bits worth lifting: `Turn::of_swipe`, `ask_message`, `chapter_label`, `page_label` (pure, ~60 lines). |
| `src/ui/{library,settings,settings_screen,drawer,toc,chat,markdown}.rs`, `ui/components/*` | 359, 440, 125, 334, 93, 289, 109, 109+68+49+3 | **REWRITE** | All rsx and CSS (`ui/*.css` 711 lines + `assets/main.css` + `assets/dx-components-theme.css`). Component behaviours (popover, drawer, dialog, switches, Enter-to-send) are the spec; the code is not reusable. |
| `src/main.rs` | 235/52 | **REWRITE** | Context wiring. The load order is worth keeping: Config → Db → Library → settings → books → chat model → secret store. |
| `src/window.rs`, `src/document_picker.rs` | 34, 77 | **REWRITE** (platform) | AppKit frame autosave; iOS file picker (objc2). A native framework supplies its own. |
| `src/web/assets.rs` + `src/web/assets/**` | 293/52; ~1,150 JS+CSS | **REWRITE as native view code** | See §3. |

Rough totals: **~12,200 lines of Rust/JS/CSS** under `src/`. Of the roughly 8,500 Rust lines outside `ui/` and `web/`, **~3,500 are production and ~5,000 are tests**. The `ook-core` candidate (everything CORE plus the pure parts of ADAPT) is about 2,900 production lines. The Dioxus UI layer is about 2,600 production Rust lines plus about 900 lines of CSS. The webview JS/CSS is about 1,150 lines.

Dioxus-reference count per file (grep `dioxus|renderer::|document::|use_signal|use_context|rsx!`): zero for `settings/*`, `db/*`, `library/*`, `toc`, `ai/*`, `chat/*`, `secrets/*`, `config`, `clock`, `web/assets.rs`; 5 in `epub.rs`; 1 in `nav.rs`; 1 in `document_picker.rs`.

---

## 3. Everything the in-webview JS/CSS does

Architecture: a **host page** (the Dioxus webview) holds two `iframe.reader-frame` slots. A **chapter document** is served (XHTML) with an injected bundle. The two sides talk by `postMessage`; the host forwards to Rust via `dioxus.send(string)`, and Rust talks back via `document::eval`.

Injection order for each served chapter (`epub.rs:62-90`, `web/assets.rs:21-43`):
1. `reading-system.css` right after `<head …>` (lowest priority: `--RS__pageGutter: 24px`, `--RS__maxMediaWidth: 100%`, `img/svg/video{max-width;height:auto}`).
2. The publisher's own CSS (from the book).
3. Before `</head>`: `pagination.css`, then the JS bundle (below), then the **user layer** (`:root{--USER__*…}` + `user-layer.css`, wrapped in CDATA), then a bootstrap script that pre-sets `--USER__fontFamily` when a font is chosen. ADR-0003 "Readium cascade" is the design; test `the_three_cascade_layers_are_served_in_priority_order` (`epub.rs:823`) pins it.

JS bundle order (`web/assets.rs:21-37`): warn → page-geometry → page-listener → link-bridge → key-listener → pointer-listener → pointer-gesture-listener → page-count → fragment-scroll → page-position → reanchor → theme-listener → settle → boot. The files share globals; order matters (a test pins `whenSettled` before `boot`).

### 3.1 Pagination (`presentation/pagination.css` 40, `navigation/page-count.js` 8, `page-geometry.js` 15, `page-listener.js` 13)
- `html`: 100vw×100vh, `overflow:hidden`, `touch-action: pan-y`. `body`: 100vw×100vh, margin 0, padding `RS__pageGutter` vertically and `(100vw − column)/2` horizontally, `column-width: var(--ook-column)`, `column-gap: 100vw − column`, `column-fill: auto`. This makes **one page advance exactly 100vw**.
- `--ook-column = min(100vw − 2·pageGutter·USER__pageMargins, USER__maxLineLength)`: the measure caps the column only (a test forbids using it anywhere else).
- Page is shown via `transform: translate3d(calc(var(--ook-page) * -100vw + var(--ook-drag-x)), 0, 0)`. `html.ook-page-settling body` adds a 240 ms `cubic-bezier(0.22,1,0.36,1)` transition (0 ms under `prefers-reduced-motion`).
- `page-count.js`: `count = max(1, ceil(body.scrollWidth / innerWidth))` → `ook-pages {count}`; also stored as `window.ookPageCount`.
- `pageOf(el) = round(el.offsetLeft / innerWidth)`; `pageOfRect(rect) = round((rect.left − body.left)/innerWidth)`; `currentPage()` reads `--ook-page` back from computed style.
- `ook-set-page {page, animate}` handler (`page-listener.js` + `settlePage` in the gesture file): sets `--ook-page`; when `animate`, it preserves the current drag offset (`dragX + (page − before)·innerWidth`), forces a reflow, adds `ook-page-settling`, and eases drag to 0 over 260 ms.

### 3.2 Anchors / reading position (`navigation/page-position.js` 166, `reanchor.js` 50, `fragment-scroll.js` 31)
- **Anchor format** stored in SQLite (`positions.selector`): a structural CSS selector `body > div:nth-child(1) > p:nth-child(215)` built by walking `parentElement` and recording `localName:nth-child(i)` (`selectorFor`). **Or** a *text anchor* `selector@charOffset` (separator `@`) when no element *starts* on the page (a long paragraph spanning pages; the most recent commit, `549b83d`). The offset counts UTF-16 code units across all text nodes under the parent.
- `anchorOnPage(page)`: the first element, in document order, that has client rects and whose `pageOf` equals the page; otherwise `textAnchorOnPage` finds the first *character* on that page by walking text nodes and measuring each character's `Range.getClientRects()` (`pageOfChar`, `firstCharOnPage`).
- `pageOfAnchor(anchor)`: the inverse. `querySelector(selector)`, then `pageOf(el)`, or for text anchors `pageOfTextAnchor`, the page of the first measurable char at or after the offset.
- Saving: `reportPosition(page)` runs on every `ook-set-page` (except a "reflow echo", see below), remembers the anchor locally and posts `ook-position {selector}`. If no anchor can be found, it posts `ook-warn` and the position is **not** saved. Rust ignores `Position` messages while a navigation is "settling" (`reader.rs:441-452`).
- Restoring: Rust turns the stored locator into `Pending::Fragment("ook-sel:" + selector)` (`nav.rs:66-77`), and the controller loads the chapter URL with `#<encoded fragment>`. On boot, `reportFragmentPage` decodes the hash, and if it starts with `ook-sel:` it resolves via `pageOfAnchor`, otherwise via `getElementById`. It resets `scrollLeft = 0` (undoing the browser's native anchor scroll) and posts `ook-scroll {page}`. If the fragment doesn't resolve it **still** posts the current page, plus an `ook-warn`. This is load-bearing, because that message is what clears `Pending::Fragment` on the Rust side. `hashchange` re-runs it (used for same-chapter link jumps: the controller sets `location.hash = ""` and then the real value).
- Reflow (`reanchor.js`): `reanchor(mutate)` captures the anchor of the current page, runs the mutation (the theme/typography change), re-measures with `report()`, finds the anchor's new page, and posts `ook-reflow {page}` when it changed. A debounced (150 ms) `resize` listener does the same from the *last remembered* anchor (not the current page, which could be stale because the page number is derived from the old width). `pendingReflowPage`/`isReflowEcho` stops the echoed `ook-set-page` from re-deriving the anchor.
- `runtime/boot.js`: on `load`, wait for fonts (`whenSettled`: `document.fonts.ready` or a 2 s timeout with a warning that includes geometry), then `report()` (page count), `reportFragmentPage()`, `reportPosition(currentPage())` if there is no hash, and finally post `ook-ready`.

### 3.3 Links, keys, taps, selection, gestures (`input/*`)
- `link-bridge.js`: any click on `a[href]` is `preventDefault`ed and posted as `ook-link {raw}` (raw attribute value, so `epub.rs::resolve_internal_link` must understand the rewritten `dioxus://…/epub/` prefix, bare `#frag`, and percent-encoding).
- `key-listener.js`: ArrowLeft/ArrowRight → `ook-key` (iframe owns the keyboard once clicked).
- `pointer-listener.js`: `ook-pointerdown`; the host re-dispatches a synthetic `pointerdown` on the iframe element so the host's popovers/drawers dismiss on outside click.
- **Selection** is entirely the browser's native text selection inside the iframe. The reader only (a) detects it (`getSelection().isCollapsed`) to suppress swipes and taps, and (b) extracts it on demand (`takeSelectedText()` in `reader-controller.js:377`: reads `contentWindow.getSelection().toString()` then **clears the ranges**, so reopening the chat doesn't resend the same passage). **A native renderer must supply its own selection model, hit-testing and drag-handles.**
- `pointer-gesture-listener.js` (218 lines) is the gesture state machine. Constants: `LONG_PRESS_MS=500`, `DOUBLE_TAP_MS=300`, `DOUBLE_TAP_DISTANCE_PX=24`, `DRAG_SLOP_PX=6`; Rust's `SWIPE_MIN_PX=40` (`ui/mod.rs:10`).
  - Swipes apply to non-mouse pointers only (`pointerType !== "mouse"`), with pointer capture. The mouse uses native selection.
  - Horizontal drag starts when `|dx| ≥ 6`, `|dx| > |dy|`, and it is under 500 ms from pointerdown (past that it's a long-press/selection, so swipes are disabled for that gesture). A selection at pointerdown, or one appearing mid-drag, aborts the swipe (`abortSwipe`).
  - While dragging mid-chapter the page follows the finger via `--ook-drag-x` (painted once per `requestAnimationFrame`). At a chapter boundary (`dx>0` on page 0, or `dx<0` on the last page), it stops painting locally and posts `ook-drag {dx}`, so the **host** drags the whole iframe and reveals the preloaded neighbour chapter.
  - On release: `|dx| < 40`, or `|dx| ≤ |dy|`, or a selection ⇒ cancel (local settle, or `ook-drag-cancel` at a boundary). Otherwise it posts `ook-swipe {dx, dy, selected}`. Rust's `Turn::of_swipe` is the decision (`dx<0` ⇒ Next), and replies with an accepted/rejected flag. If it is rejected (e.g. at the end of the book), the host calls `resolveGesture(false)` → `cancelDrag` + `ook-cancel-swipe` to snap back.
  - Tap = pointer up with no movement (>2 px), no selection at start or end, not a double-tap, and under 500 ms. It is *deferred 300 ms*, so a second tap within 24 px (a double-tap/word-select) cancels it; otherwise `ook-tap` fires. `pointercancel` finishes/cancels the drag.
  - Desktop wheel: only on `(hover:hover) and (pointer:fine)`, and only when `|deltaX| > |deltaY|`. It accumulates `deltaX` (×16 for line mode), and at `|accum| ≥ 40` fires **one** synthetic `ook-swipe` (`dx = ±40`) and ignores the rest until 160 ms of quiet, which debounces trackpad inertia. It calls `preventDefault` (non-passive listener).
- `theme-listener.js`: `ook-set-theme {vars:[[name,value]]}` → `reanchor(() => set/removeProperty)`. **An empty value must remove the property** (`setProperty(name,"")` is a no-op), which is how "Publisher font" works; tests pin this.

### 3.4 User layer (`presentation/user-layer.css` 24)
Forced (`!important`) overrides driven by `--USER__*`: `html{font-size}`; all descendants except h1–h6/sub/sup/small `font-size: inherit` (so headings keep relative sizes); `body` background and text colour; `line-height` on `body, body *`; `font-family` on everything except `code/kbd/samp/pre/var`, **gated on `:root[style*="--USER__fontFamily"]`** so "Publisher" (empty) applies nothing. Palette: Day `#ffffff/#121212`, Sepia `#faf4e8/#5b4636`, Night `#121212/#cfcfcf` (`settings/theme.rs:14`). Stacks: `settings/font.rs:22`.

### 3.5 Two-iframe chapter controller (`host/reader/reader-controller.js` 461, + `frame-bridge.js` 13, `blob-cleanup.js` 6, `theme-push.js` 2, `host/root-theme.js` 11; documented in `docs/reader-controller.md`)
- State: 2 `ChapterSlot`s `{frame, blobUrl, url, spineIndex, generation, ready, pageCount, page}`, `active` index, `pending` navigation transaction `{slot, spineIndex, direction(-1/0/1), seekLast, awaitScroll, finishing}`, `dragX`.
- `load(command, url, fragment, spineIndex, seekLast)`, with commands `"navigate"` / `"preload"` sent from Rust effects (`reader.rs:202-222`):
  - navigate to the active URL + fragment ⇒ re-set `location.hash` (hashchange) and stop; navigate to an already-pending spine ⇒ ignore; preload ⇒ only if the standby slot isn't already holding that URL and nothing is pending.
  - Otherwise pick the target slot (reuse a slot already holding the URL, else the standby, else the active one on first load) and set `pending`. Fetch the chapter, **make a Blob URL and assign it as `iframe.src`** (+ `#fragment`), revoking the previous blob. `generation` guards against stale fetches.
  - **Transition gate**: `finishNavigation()` requires `incoming.ready` (`ook-ready`) and, for fragment loads, the `ook-scroll` report (`awaitScroll`). It then sends `pages:N`, calls `setPage` (last page if `seekLast`), and either commits immediately (initial load, or the same slot) or runs the slide: incoming starts at `±100% + dragX`, double-`requestAnimationFrame`, adds `reader-frame--settling`, and animates to 0 while outgoing goes to `∓100%`; it completes on `transitionend` or a 300 ms fallback, then `setActive`, sends `ready:`, and re-sets the page without animation.
  - `setActive` toggles opacity, `pointer-events`, `aria-hidden`, `inert` and the active/standby classes.
- `handleMessage(source, data)` routes frame messages by `contentWindow` identity (`slotForSource`), so messages from a hidden slot don't leak. While `pending` is set, nearly all input from the active frame is dropped (only `ook-pages`, `ook-ready`, `ook-scroll` and `ook-warn` from the target pass through).
- Host→Rust wire format is **string-prefixed**: `pages:N`, `scroll:N`, `position:<selector>`, `reflow:N`, `key:<Name>`, `swipe:dx,dy,selected`, `tap:`, `link:<raw href>`, `ready:`, `warn:<msg>`. Parsed in `BridgeMsg::parse` (`reader.rs:85`).
- `root-theme.js`: Rust pushes `:root{--USER__*…}` CSS, and a single `<style id="ook-theme">` in the **app** document is rewritten, so the app chrome (and the safe-area strip) takes the reader theme too.

### 3.6 Behaviour a native book view must now own
1. XHTML+CSS layout of arbitrary publisher markup (the cascade in §3, `!important` overrides, `column-*` pagination, images capped at 100% width, SVG/video).
2. Page model: `page = round(x / viewportWidth)`; page count recomputed after fonts settle and on any resize or style change; a font-load settle gate.
3. Anchors that **survive reflow**: store (spine index, structural path, optional char offset). Both directions (page→anchor, anchor→page) need per-element and per-character geometry from the layout engine. A native engine that doesn't hold a DOM will need an equivalent: a stable node path and UTF-16 offset in the XHTML, with the layout giving back a page for any (node, offset).
4. Fragment/`id` → page, with a fallback to the current page + warning (and the Rust-side pending flag must always be cleared).
5. Internal-link hit-testing; external links are currently dropped.
6. Text selection (native handles, double-tap word selection, long-press) that interacts correctly with swipe/tap gesture arbitration (see 3.3), plus "take selection and clear it".
7. The gesture state machine: finger-follow, boundary drag across chapters, snap-back when a turn is rejected, tap-vs-double-tap deferral, wheel debounce.
8. Double-buffered chapters with preload, a slide transition (240–300 ms, reduced-motion aware) and a loading spinner until ready.
9. Theming (3 palettes, 5 font stacks, size/leading/margin/measure) with live reflow that preserves position.
10. Keyboard: Left/Right turn pages, including when the book view has focus.
11. Accessibility today: `aria-hidden`/`inert` on the standby frame, aria-labels on all icon buttons, `role="status"` on import status. The close-book button has no label (TODO).

---

## 4. Persistence, data dir, keychain

**Data dir** (`src/config.rs:20-28`): `directories::ProjectDirs::from("com","dimaportenko","ook-reader").data_dir()`, i.e. `~/Library/Application Support/com.dimaportenko.ook-reader/` on macOS (the app sandbox's equivalent on iOS). A unit test pins the substring `com.dimaportenko.ook-reader`. The bundle identifier in `Dioxus.toml` is `com.dimaportenko.ook-reader`. **Keep these identifiers if existing users' data (library, positions, keychain items) should carry over to the native app.**

Layout:
```
<data_dir>/library.sqlite3
<data_dir>/books/<uuid>.epub
<data_dir>/books/<uuid>.cover.<jpg|png|gif|svg>
```
`books_dir` is created on startup. A DB stores **only file names, not absolute paths**, so the dir can move (test `books_reopen_after_the_app_directory_moves`, `library/mod.rs:920`). Window geometry lives in `NSUserDefaults` under the autosave name `ook-reader-main` (macOS only).

**SQLite** (`src/db/mod.rs:374-440`): `Connection::open`, `PRAGMA foreign_keys = ON`, then `CREATE TABLE IF NOT EXISTS` on every open. **There is no `user_version` and no real migration system**; migrations are "make the tables exist" plus one `DROP TABLE IF EXISTS ai_models`. Schema:

```sql
books(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE,        -- managed file name (<uuid>.epub)
      source_path TEXT NOT NULL UNIQUE,                         -- canonical import path; upsert key
      title TEXT NOT NULL, author TEXT, cover_path TEXT,        -- cover file name
      added_at INTEGER NOT NULL, last_opened_at INTEGER)        -- unix seconds
positions(book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
          spine_index INTEGER NOT NULL, selector TEXT NOT NULL, -- "css path[@charOffset]"
          updated_at INTEGER NOT NULL)
settings(id INTEGER PRIMARY KEY CHECK (id=1), theme TEXT, font_family TEXT,
         font_size INTEGER, line_height INTEGER, page_margins INTEGER, max_line_length INTEGER) -- all NOT NULL; slugs for enums; ints are percent/hundredths
chat_model(id INTEGER PRIMARY KEY CHECK (id=1), provider TEXT NOT NULL, model_id TEXT NOT NULL)
global_prompt_template(id INTEGER PRIMARY KEY CHECK (id=1), template TEXT NOT NULL)
book_prompt_templates(book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE, template TEXT NOT NULL)
```
Legacy shapes the code still tolerates (all pinned by tests in `db/mod.rs`): a `settings` table that still has an `ai_model` column (inserts omit it, relying on its default); DBs from before `chat_model`, `global_prompt_template` and `book_prompt_templates` existed; a leftover `ai_models` table (dropped). Settings and chat model are written back on every change by Dioxus effects (`main.rs:107-121`). Saving blank or default-equal template text means "unset", which deletes the row (`library/mod.rs:166-190`).

**Compatibility note for the port:** the `selector` column holds a DOM-structural selector, and the `spine_index` is the index into the rbook spine. If the native engine does not produce identical `nth-child` paths over the same parsed XHTML tree, old positions will not resolve. They degrade to the top of the chapter (since a bad fragment resolves to the current page), they don't crash.

**Planned, not built:** ADR-0006 (accepted) migrates rusqlite → sqlx with `sqlx::migrate!`, blocked by a `libsqlite3-sys` version conflict (rusqlite 0.40 uses 0.38.1; sqlx-sqlite 0.9 needs `<0.38`). ADR-0005 plans backendless sync via per-device shards on Google Drive (content hashes, device ids, tombstones, clock stamps would be new schema). ADR-0004 explains the original rusqlite choice.

**Keychain** (`src/secrets/*`):
- `trait SecretStore {get,set,forget}` (`secrets/mod.rs`); `open_native()` returns `Some(Keychain)` on macOS/iOS and **`None` elsewhere** (UI shows "Secret store unavailable").
- `Keychain` = `keyring-core::Entry` with service `com.dimaportenko.ook-reader` (`keychain.rs:5`). macOS uses `apple_native_keyring_store::keychain::Store`; iOS uses `::protected::Store` (data-protection keychain). A missing entry maps to `None`, and any other error is `SecretError::Unavailable`. `forget` is idempotent.
- Account names: `gemini-api-key`, `openai-api-key` (`api_key.rs:6-7`). Keys are trimmed on save.
- Only API keys are stored in the keychain. Nothing else is secret. There is no auth, no account and no network use besides the AI calls.

---

## 5. Tests worth keeping (behaviour specs)

Totals: ~330 `#[test]`s. Roughly 2,200 lines of the test code are behaviour specs for the CORE modules and port nearly as-is; another ~1,000 are *string-grep tests of JS/CSS* that die with the webview.

**Port with the CORE modules (keep as-is or nearly so):**
- `library/mod.rs` tests (27, lines 235-951, 718 lines): import/list round-trip; idempotent re-import preserving `id`, `added_at` and position; managed copy survives deletion of the source; re-import replaces the file and cover without leaking; repair of a missing managed copy; remove cascades (position, template, files) and tolerates a missing file; batch import continues past failures; open floats a book to the top; position upsert (latest wins); the whole prompt-template fallback matrix (default → global → book, blank/default text ⇒ unset, reset); non-EPUB import yields a matchable error; library reopens after the app dir moves.
- `db/mod.rs` (4) legacy-schema tests, `db/{settings,chat_model,positions}.rs` round-trips and injected-clock stamp. These are the migration contract (§4); if the native app reuses the existing DB they must stay green.
- `nav.rs`: `page_nav_rolls_over_chapter_boundaries` (the full on_next/on_prev table, including `page_count == 0` ⇒ go to the next chapter), `a_stored_position_seeds_the_chapter_and_a_selector_fragment` (stale spine index ⇒ start of book; page deliberately not restored), the text-anchor variant.
- `epub.rs` pure tests: link resolution (percent-decoding, trim, bare fragment, external ignored), spine hrefs in reading order, `open_with_spine`, metadata and cover extraction, `extension_for`/`content_type_for` case-insensitivity, covers route only serves bare filenames. Fixture: `book/pg1661-adventures-of-sherlock-holmes.epub` (15 spine items; TOC label `"I. A SCANDAL IN BOHEMIA"` at spine 2). **Keep this fixture.**
- `toc.rs` (6): flatten with depth, many entries per spine item, "current entry = first naming the document", skipped docs keep the preceding entry, link targets, drop unresolvable entries.
- `settings/mod.rs` stepper/clamp tests (font size 75–250/25, measure 45–100/5, line height, margins, default 100%/1.40/1.00/70ch). Rewrite the CSS-string assertions as assertions on the resolved native style.
- `ai/*` (completions 11, gemini 12, sse 6, mod 10, prompt 8): request-body shape, SSE chunk decoding (role-only opening chunk, null content, usage chunk, refusal as text, reasoning as thinking, `[DONE]`, invalid JSON), prompt rendering (placeholders, unknown braces kept, `{selection}` blockquoted and appended when absent, 4000-char cap), "chat offers every Gemini model then Luna", `Provider::from_slug("opencode-zen") == None`.
- `ai_client`: a model needs *its own* provider's key; Luna posts to `https://api.openai.com/v1/chat/completions`.
- `chat/mod.rs` (16): Conversation state machine. `chat/markdown.rs` (37): the markdown block model.
- `secrets/*`: store contract (`Memory` double); keychain absent⇒`None` mapping; one `#[ignore]` real-keychain round trip.
- `reader.rs` pure tests: `Turn::of_swipe` (only a long mostly-horizontal non-selecting drag; `i32::MIN` doesn't overflow), `ask_message` (blank ⇒ no message, `{chapter}` empty when there is no TOC entry), `chapter_label`, `page_label`, `BridgeMsg::parse` (malformed ⇒ `None`). The swipe/tap/arrow semantics are worth keeping; the string wire format is not.
- `ui/chat.rs`: Enter sends, Shift+Enter is a newline, IME-composing Enter doesn't send. `ui/drawer.rs` (13) and `ui/settings.rs` tests: check what they cover before discarding. They encode drawer/key-status/label behaviour.

**Spec-only (behaviour is worth keeping, the assertions are JS-source greps and won't port):**
- `web/assets.rs` tests (10) and `epub.rs` injection tests: the page formula is defined once; the measure caps the column *alone* and is referenced exactly once; the reflow handler reuses the position helpers; a resize measures from an anchor that predates the reflow; a reflow echo does not re-derive the anchor; the first measurement waits for fonts to settle; CSS must be CDATA-wrapped in XHTML. These all describe **invariants of the native pagination/anchoring design**.
- `main.rs` tests: safe area on all four edges, theme paints the strip outside the inset box, no `100vh`.
- `reader.rs` "survives all three hops" tests: they exist only because of the JS/Rust string protocol and disappear with it. Their *intent* is the gesture semantics in §3.3.

**The one real end-to-end layout test: `tests/webkit/` (`runner.swift` + `giant-paragraph.xhtml`, invoked by `just test-webkit`; the Rust wrapper is `web/assets.rs:~247`, `#[ignore]`, macOS-only).** It drives a real WKWebView through *every page* of a chapter whose single paragraph spans many pages, and asserts that each page's saved anchor reopens on the same page. This is the regression test for the text-anchor bug and is the best candidate fixture for the native engine's "every page round-trips through anchor" property test. Reuse `giant-paragraph.xhtml`.

**Docs that hold design intent** (read before designing): `docs/reader-controller.md`, `docs/page-transitions.md` (+ `-review`), `docs/milestones/02-basic-reader/03-reading-position/position-across-a-reflow.md`, `.../01-epub-rendering/phase-5-pagination.md`, `docs/adr/0003` (cascade), `docs/glossary.md`, `docs/milestones/02-basic-reader/performance-review-2026-07.md`.

---

## 6. Bottom line for the rewrite

- **Reusable as `ook-core` almost unchanged:** settings model, DB layer, Library (import/cover/delete/prompt templates), TOC, EPUB metadata/link resolution (minus the HTTP handler and injection), nav state machine (minus Dioxus signals), AI providers and SSE, chat conversation + markdown model, secret-store trait + keychain impl, config. About 2,900 production lines and about 5,000 lines of tests.
- **The hard part is the book view**, not the app chrome. Everything in §3 (XHTML/CSS layout with a publisher+user cascade, column pagination, per-char geometry for anchors, selection, gesture arbitration, a double-buffered slide transition) currently comes free from WebKit and about 1,300 lines of JS/CSS. It has no Rust equivalent in the repo.
- **Keep the data contract** (dir name, `library.sqlite3` schema, anchor format, keychain service and account names) if upgrading in place matters; otherwise decide on a migration path for `positions.selector`.
- No sync, no annotations, no search; the feature surface is small enough that the chrome rewrite (library grid, TOC popover, settings drawer/screen, chat panel with markdown) is routine next to the book view.
