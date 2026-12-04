# Async streaming inside Rune's event loop

Ticket: dimaportenko/ook#16. Parent map: #1.

**Question.** `ook-ai` (reqwest + tokio + SSE) is the only async crate. How does a tokio runtime run next to Rune's loop on macOS and iOS, how does a background task wake Rune and hand it state, and does that keep "no frames at rest"? Also: how does Rune or rune-kit render markdown, and can streamed tokens be appended cheaply?

**Source.** Rune `dev` at `e9233e3881e2eb7e6de2e6f54c9b84bc637bf68b` (2026-11-28), the same revision as the audit and spike. Read only. **Nothing was executed**: the claims below come from source and docs. Where a claim rests on inference rather than a read line, it says so. Paths are relative to the Rune repo root. Prior work: `research/rune-book-view-audit.md` (section 9) and the spike branch `prototype/rune-book-spike` (`spike/ios/Host.swift`, `spike/book-ios/src/lib.rs`).

---

## 1. Verdict

1. **Tokio runs fine beside Rune, on its own threads. Rune has no tokio dependency and no conflict.** Rune's only contract with a background thread is a `Waker`, which is `Arc<dyn Fn() + Send + Sync>` (`crates/rune-core/src/lib.rs:54`), plus either `AppHandle::update_if` (desktop) or state-owned channels drained in `AppSpec::poll`. Neither needs an async executor.
2. **The handoff pattern is the same on macOS and iOS.** Put an `mpsc` receiver (or a `Mutex<Vec>`) in app state. Get the `Waker` from `AppSpec::setup`. The tokio task sends a delta, then calls `waker()`. `poll` drains the receiver and returns `true` only if something changed.
3. **No frames at rest holds on macOS. On iOS it holds only if we coalesce wakes.** On macOS a `poll` that returns `false` does not redraw (documented; evidence in 3.2). In the embed host (iOS) every `LayerHost::frame()` always acquires and presents a drawable, because the gate is hard-wired to `Gate::Draw` (`crates/rune/src/platform/embed_frame.rs:105-114`). So a wake with nothing to show still costs one drawn frame on iOS. We must therefore wake only for a real delta, and throttle wakes (30 Hz).
4. **Rune-kit already renders markdown, built for token streaming.** `rune_kit::Markdown` (feature `markdown`) is pulldown-cmark → Rune rich text, with incremental append, syntax-coloured code fences, selection and copy, GFM tables, links and a per-code-block frame hook for a Copy button. **There is nothing to build** except theming, link handling and a copy button. No webview.

**Recommendation.** Run a tokio runtime in `ook-ai`, owned by the app on its own threads. Bridge it to `ook-ui` with an `mpsc` channel plus the Rune `Waker`. Drain in `poll`. Throttle wakes to ~30 Hz and accumulate text in the message buffer. Render chat with `rune_kit::Markdown::new(&text).streaming(true).selectable(true)`. Details and open risks are in sections 4 and 5.

---

## 2. Running tokio next to Rune

### 2.1 Rune's side has no async runtime

- `grep tokio|reqwest` over every `Cargo.toml` in the Rune repo finds nothing (also stated in the earlier audit, 9.1). Rune says it has no HTTP client (`crates/rune/README.md:3099-3101`: "fetch remote bytes yourself").
- Rune's own background work is plain threads: `rune_core::task::spawn` (a pool of a few shared threads), `serve` (a dedicated thread on an `mpsc::Receiver`), and `queue` (a serial service that borrows a worker only while it has messages) (`crates/rune-core/src/task.rs:96-150`, `crates/rune-core/src/task/queue.rs`). `rune::Latest<T>` is a latest-wins request over the same pool (`crates/rune-core/src/latest.rs:105`). None of these run futures, so we use them for short sync jobs only (e.g. layout) and not for SSE.
- The repo's own example for network results, `examples/fetch/src/lib.rs`, uses `Latest` natively and `spawn_local` + `AppHandle::update_if` on web. Its header says it "draws nothing when idle".

So a tokio runtime is just another set of threads from Rune's point of view. The Rune loop owns the main thread (winit on macOS, our Swift `CADisplayLink` on iOS), and tokio never runs on it. Create the runtime (`tokio::runtime::Builder::new_multi_thread().worker_threads(1 or 2)`) once at startup and keep it in a `static` or in app state. Because it is a separate thread set, blocking inside a Rune handler does not stall the SSE stream and vice versa.

### 2.2 How a background task wakes Rune

There are two Rune-side wake paths, and which one is available depends on the host:

| | Desktop (macOS, winit `App::run`) | Embedded (iOS `LayerHost`) |
|---|---|---|
| How you get a handle | `App::handle() -> AppHandle<S>` (cloneable, `Send`) | none: no `App`, no `AppHandle` |
| Wake | `AppHandle::wake()` (`crates/rune/src/app.rs:1363`) or implicitly via `update`/`update_if` | the `Waker` you pass to `LayerHost::from_core_animation_layer(.., wake)` (`crates/rune/src/platform/embed.rs:380-398`) and receive in `AppSpec::setup` |
| Hand state over | `AppHandle::update_if(f)`: `f(&mut S, &mut Tx) -> bool` runs on the UI thread in call order (`app.rs:1472-1488`); or a channel drained in `poll` | channel (or `Arc<Mutex<..>>`) held in state, drained in `poll` |
| What the waker does | `Arc` closure: sets an `app_woken` `AtomicBool` and `proxy.send_event(WakeEvent::App(slot))` on the winit `EventLoopProxy` (`crates/rune/src/window/host.rs:210-216`) | your closure. In the spike it calls a C function pointer; Swift does `DispatchQueue.main.async { kick() }` which un-pauses the display link (`spike/book-ios/src/lib.rs:62-63`, `spike/ios/Host.swift:10-14,75-79`) |

Mechanics worth knowing:

- **`AppSpec::setup(&mut S, Waker)`** runs once when the runtime is built, with the same waker for both hosts (`crates/rune/src/tooling.rs:33,197-200`, called from `runtime_for_configured`, which both the desktop host (`window/host.rs:372`) and the embed host (`embed.rs:392,436`) use). It is the one place that works on both macOS and iOS to hand the waker to `ook-ai`. Store the waker and a `Receiver` in state there.
- **`AppSpec::poll(&mut S, clock, &mut Tx) -> bool`** runs "at the start of a frame … so background data and timers can update the tree before input routes" (`crates/rune/README.md:672-688`; the call site is `crates/rune/src/runtime/frame.rs:328-338`). Its return value says whether state changed. If `true`, the view re-runs (`CommitWhy::POLL`).
- `Latest` already does the same dance internally: it holds an `Option<Waker>` and wakes when a result lands (`crates/rune-core/src/latest.rs:130-131`), so the pattern is the one Rune uses itself.

Suggested shape for `ook-ui` (sketch, not tested):

```rust
struct ChatState {
    rx: std::sync::mpsc::Receiver<ChatEvent>, // or crossbeam; ook-ai owns the Sender
    messages: Vec<Message>,
}

fn setup(s: &mut AppState, wake: rune::Waker) {
    let (tx, rx) = std::sync::mpsc::channel();
    s.chat.rx = rx;
    s.ai = ook_ai::Client::new(tokio_handle(), Box::new(move |ev| { tx.send(ev).ok(); wake(); }));
}

fn poll(s: &mut AppState, _clock: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(ev) = s.chat.rx.try_recv() { s.chat.apply(ev); changed = true; }
    changed
}
```

`ook-ai` keeps zero knowledge of Rune: it takes a plain `Fn(ChatEvent) + Send + Sync` sink, and `ook-ui` supplies the closure that sends on the channel and calls the waker. This preserves the crate layout from #10 (`ook-ai` ← `ook-ui`).

On desktop, `AppHandle::update_if(|s, _| { s.chat.append(delta); true })` is an alternative that skips the channel (the audit, 9.1). Prefer the channel + `poll` form because it is the only one that works on iOS, and one code path is better than two.

### 2.3 macOS vs iOS differences

- **macOS.** `proxy.send_event` is thread-safe and wakes the winit loop; the loop sleeps in between ("Every call wakes the event loop; nothing polls", `app.rs:1347-1349`). The loop then runs a frame that includes `poll`.
- **iOS.** Our Swift host owns the loop. The waker is called on the tokio thread, so the Swift trampoline **must hop to the main thread** (the spike already does: `DispatchQueue.main.async`). `LayerHost` itself is not thread-safe and `frame()` must be called from the main thread (`spike/ios/Host.swift` calls it from the `CADisplayLink` target). After the hop, `kick()` sets `link.isPaused = false`; the next `tick()` calls `ook_frame`, which runs `poll`.
- **Waker called during teardown.** `Latest` clears its waker on drop ("None once the `Latest` drops, so nothing wakes after", `latest.rs:130`). Our own sink should likewise hold a weak/`Option` context so a late token after the Swift view controller is deallocated does not call into a dead pointer. In the spike `WakeCtx` is a raw pointer that Swift has `takeUnretainedValue()`d; for the real host retain or invalidate it explicitly. This is our host's job.
- **Background suspension on iOS.** Tokio threads keep running only while the app is foregrounded (or has background time). An in-flight reqwest stream may be killed by the OS when the app is suspended, so `ook-ai` must treat a dropped connection as a normal error and the chat UI should show "interrupted" and offer retry. This is general iOS behaviour, not a Rune matter. Not tested here.
- **TLS on iOS.** reqwest's default `native-tls` uses Security.framework on Apple targets; `rustls` is the alternative. Either works, but this is outside Rune and not verified in this ticket. Note it for the slice that adds `ook-ai`.

### 2.4 No frames at rest

Evidence by host:

**macOS (winit).**
- `AppHandle::update_if` docs: on a `false` return "the view doesn't re-run and the window doesn't redraw (a hidden one doesn't refresh)" (`app.rs:1476-1488`). The same is the contract for `poll`'s return ("whether it changed state the view reads").
- Resting windows woken only by a due timer take no drawable "when it draws what's on screen" (`Gate::QuietTimer`, `crates/rune/src/frame/host_step.rs:54-56`; `window/host/draw.rs:~417-430`).
- Rune's `fetch` example advertises "Draws nothing when idle".
- The timer API `tx.wake_after(..)` has the shell "sleep until the earliest deadline without a timer thread" (`README.md:680-684`).
- I did not read the full desktop wake path to confirm that an app wake with no state change skips presentation, only that the docs say so.

**iOS (embed).**
- `EmbedFrameHost::gate()` returns `Gate::Draw` unless the surface is suspended (`embed_frame.rs:105-114`). There is no `QuietTimer` path in the embed host, so each `LayerHost::frame()` acquires a drawable, steps, renders and presents. `EmbedFrame::drew` is documented as "Whether a drawable was acquired and presented" (`embed.rs:~105`).
- After a frame, `animating` is `animating || stale || has_pending_input || live_pending` (`embed_frame.rs:~330`). The Swift host pauses the link when `animating` is false (`Host.swift:`tick`), which is the spike's measured idle behaviour.
- Consequence: a wake that leads to `poll` returning `false` still draws **one** frame, then pauses. That is bounded (one frame per wake), not a leak, but it is not "zero frames". A token stream producing 100 wakes/s would draw ~100 frames/s on iOS even with nothing visible changing.
- Mitigations, all in our code:
  1. Only call the waker when `ook-ai` has a real delta (never for keep-alive/ping SSE events).
  2. **Coalesce**: the producer pushes deltas into the channel at token rate, but calls the waker at most every ~33 ms (an `AtomicBool "wake pending"` flag the UI clears in `poll`). 30 Hz also matches `App::reveal_fps(30.0)`, which Rune recommends for streaming (`README.md:650-657`).
  3. Make `poll` return `true` only if the text actually grew.

While a reply is streaming, frames are expected (text is changing, and a word-fade `reveal` animates). When the stream ends, Rune "clears its wake deadline and draws nothing at rest" (`README.md:~655-657`, about reveal). So the rest state is preserved once the stream finishes. This is the same rule as typing in a text field.

---

## 3. Markdown in Rune

### 3.1 It exists: `rune_kit::Markdown`

- Feature `markdown = ["syntax", "dep:pulldown-cmark"]` (`crates/rune-kit/Cargo.toml:18,38`). `Markdown::new(src).build(&kit)` or `.render(&MarkdownStyle::neutral(dark))` (`crates/rune-kit/README.md:490-492`; `crates/rune-kit/src/markdown.rs`).
- Parser: pulldown-cmark event walk to blocks, with maps from source bytes to rendered text (`crates/rune-kit/src/markdown/parser.rs:1-4`). Output is Rune rich text (`rich()` spans), so there is no webview and no HTML. This is exactly the "pulldown-cmark → Rune rich text" bridge we might have built ourselves.
- Features that chat needs: CommonMark + GFM tables (`README.md:490-492`, 509-520), lists and block quotes, inline code, links (`on_link`, link hover rects, default Open/Copy Link context menu), images (via your own `Pixels`), task lists, hard breaks for user-typed text (`Markdown::hard_breaks(true)`, `README.md:~583-588`).
- **Code fences are syntax-coloured** for Rust, JS/TS, JSON, Python, Go, Swift, shell, SQL, HTML, CSS, YAML, plus 80 more lexers (`README.md:521-558`). A `code_frame(|card, frame| ..)` hook wraps each code block and gives `index`, `source` and `open` state, which is where a **Copy button** goes (`markdown.rs:199`, `README.md:~575-578`). `.copy_source(true)` makes copy return the Markdown source instead of the rendered text.
- Mermaid and math are optional features; we do not need them.

### 3.2 Streaming is a first-class path

Doc line: "built for streaming: re-render with the longer source each time, and earlier blocks stay mounted" (`README.md:492-493`).

The implementation matches the claim:

- **Incremental parse.** `cache.rs` keeps parsed documents across commits and "grows a stream's parse from its last block": it re-parses only the trailing block and reuses everything before it (`crates/rune-kit/src/markdown/cache.rs:1,239-381`, `extend` / `try_extend` / `extend_eof_deep_tail`; the `eof_deep_tail` field lets tokens inside a deep nested tail update just that block). Block starts are cut points (`Cut`).
- **Incremental build + layout.** `memo.rs` memoises settled blocks, list items, code cards and table rows with 128-bit content digests "so appending to the open trailing block rebuilds and lays out only what is still arriving" (`crates/rune-kit/src/markdown/memo.rs:1-9`). Digests are carried across `extend`, so settled blocks are not even re-hashed per token.
- **No markup flash.** With `.streaming(true)` the open tail is parsed "as what it is about to become": an unclosed `**`/`_`/code span draws already styled, a half-typed link draws as a link, trailing marker runs and a half-arrived table row are held back (`crates/rune-kit/src/markdown/stream.rs:1-21`).
- **Code blocks while streaming.** An unclosed fence is a code block that keeps growing (`markdown.rs:7`). Highlighting is incremental: "a block streaming in costs only its new lines", "a fence streaming in draws its newest line plain and colours it in place when the line ends, with nothing moving" (`README.md:521-558`). The highlighter runs 0.1–0.6 ms per thousand lines and colours the first 128 KiB of a block, drawing the rest plain.
- **Selection while streaming.** "A selection stays while the source streams on after it" (`README.md:~552-555`, and `crates/rune/README.md:2468-2469`).
- **Reveal.** `Markdown::reveal(seconds)` fades newly arrived words (`markdown.rs:380-383`; `README.md:~640-657`). Optional; set 0 for plain appends. When on, use `App::reveal_fps(30.0)` so it does not run at display rate.
- **Cache key caveat.** `can_cache` is `false` while `streaming` is on (`markdown.rs:628`), meaning the whole-document cache is bypassed for the streaming message and only the incremental `extend` path is used. That is intended. Once the message finishes, render it with `.streaming(false)` so the finished document is cached and the tail heuristics stop applying.

We did not benchmark. The crate ships headless benches (`markdown_resize`, `markdown_large_bench`, `required-features` in `crates/rune-kit/Cargo.toml:62-79`) that we can run before the chat slice to size long answers. Chat answers of a few KB are far below what the incremental path is designed for.

### 3.3 Selection and copy in chat text

- `Markdown::selectable(true)`: one selection across paragraphs, lists, tables and code blocks; double/triple click, Shift-click, Cmd+A, Cmd+C; copy "as drawn, as a web browser does" (newline between blocks, tab between table cells, no list markers or `**`) (`README.md:547-553`).
- Programmatic: `tx.text_selection()`, `on_selection_change`, `selection_copy` (`crates/rune/README.md:2524-2554`), if we ever want "quote this reply".
- Search highlight: `markdown::find` (`README.md:559-561`), a free in-chat search later.
- **iOS gap.** Touch selection handles, magnifier and a copy toolbar exist for Android (`platform/android/selection.rs`) but not for iOS (audit, section 4). On iOS our Swift host must supply it, as for the book view (#7: long-press then drag arrives as pointer events). The same host mechanism covers the chat text, but "copy" on iOS needs our own menu or a `UIMenu` over `ook_selected()`. This is host work, same as the book view.

### 3.4 What we would still build

Small and all in `ook-ui`:
- Theme: `MarkdownStyle` from our reader theme, per the reading settings (`MarkdownStyle::neutral(dark)` or `Markdown::build(&kit)`).
- A `code_frame` with a Copy button (and language label).
- `on_link`: open external URLs via the host (iOS `open_url` is "isn't wired yet (winit owns the scene delegate)", `README.md:1013`, so on iOS this goes through our Swift host).
- Chat message list: a virtualised column (`virtual_rows`) with `Markdown` per assistant message and plain `text()` (or `Markdown` with `hard_breaks(true)`) for user messages. Follow-the-end scrolling while streaming is a built-in ("growth stacks, follow-the-end", `crates/rune/README.md:~640`).
- Persisting and resuming: store the raw Markdown string only; there is no layout state to persist.

---

## 4. Risks and unknowns

1. **iOS: each wake draws one frame** (2.4). Bounded and mitigated by coalescing, but it needs a small test in the `ook-ui` slice: log `EmbedFrame.drew` over a 10 s stream and over the 3 s after it ends, expecting zero drawn frames after the last token plus the reveal tail.
2. **Not executed.** No tokio-beside-Rune build, no streaming run, no benchmark was done here. The mechanism follows from API and source, which is strong for the waker/poll path (it is the path Rune's own `Latest` and `fetch` example use) and weaker for iOS idle behaviour (the embed gate is read from source).
3. **iOS touch selection and copy** in chat text is host work (3.3).
4. **iOS waker lifetime and main-thread hop** is host work (2.3).
5. **Rune is pre-release.** The `poll`/`Waker`/`Markdown` APIs are public and documented but may move; we are pinned to a rev (as in the spike). Needing a fork would fail the fit criteria in #6, and nothing here needs one.
6. **Markdown dependency on `pulldown-cmark 0.13`** is internal to rune-kit; our own markdown use (if any, e.g. in `ook-ai` for export) should not assume a shared version.

## 5. Recommendation

- **Runtime.** `ook-ai` exposes an async API and takes a sink `Fn(ChatEvent) + Send + Sync`. The app creates a small multi-thread tokio runtime on its own threads at startup (1–2 workers). No tokio on Rune's thread, no Rune types in `ook-ai`.
- **Handoff.** `ook-ui` calls `AppSpec::setup` to get the `Waker`, creates an `mpsc` channel, passes `ook-ai` a sink that sends then wakes, and drains in `poll`, returning `true` only when something changed. Same code on macOS and iOS. Do not use `AppHandle::update_if` (desktop-only).
- **Wake discipline.** Coalesce wakes to ~30 Hz; never wake for non-content events; set `App::reveal_fps(30.0)` if word-fade is on; the iOS host keeps pausing `CADisplayLink` when `animating` is false.
- **Rendering.** Use `rune_kit::Markdown` with `.streaming(true)` while a reply is arriving and `.streaming(false)` once finished, `.selectable(true)`, and a `code_frame` Copy button. Do not build a markdown renderer and do not use a webview. This removes the old webview markdown rendering from parity work.
- **Slice note.** The AI chat slice should start with a small spike on the macOS and iOS-sim hosts that streams a canned SSE response at 60 tokens/s through the channel + waker, and records frames drawn at rest (the pass criterion), before wiring reqwest.
