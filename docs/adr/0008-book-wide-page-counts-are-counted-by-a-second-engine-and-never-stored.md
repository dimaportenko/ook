---
status: accepted
---

# Book-wide page counts are counted by a second engine and never stored

> **Accepted by the user** in [Spec: Slice 14](https://github.com/dimaportenko/ook/issues/359), whose §1 and answer 4 (2026-12-19) decide it. Written in #360, the slice's tracer. **Approval delegated:** the agent answered the skill check-ins "yes".

A book's **page count** is real screens: every spine item laid out at the window's page under the reading settings, its `LayoutKey`, with only the number of pages each one has kept (`Vec<u32>`, one entry per spine item). The **book counter** does it: one thread per open book (`crates/ook-ui/src/counter.rs`), separate from the layout worker, at utility QoS (`pthread_set_qos_class_self_np`). It has its own `Publication` handle on the same managed copy, its own `ReaderEngine` with the book's fonts registered (#183: one font set per book, so both engines see the same faces) and its own `StylesheetCache`. The two threads share only the source, a cancel flag and Rune's `Waker`: no locks.

- **When:** once the page on screen has been drawn under the current key, and the key has been still for **1 s** (a wake on the app's clock, `book::COUNT_QUIET`). It never competes with the first open, a typography change or a live resize.
- **How:** `ook_layout::count_pages` styles then restyles each spine item in order, under the key, and drops it once counted, so one chapter is held at a time. A chapter that fails to parse counts as the page the strip shows for it (`ReaderEngine::style_or_failed`, which the worker uses too); `linear="no"` items count, as the strip turns through them.
- **Cancellation:** the flag is checked between chapters. A new key or closing the book drops the counter, which stops after the chapter in progress (≤ ~80 ms on the Mac; 120–270 ms estimated on the iPhone).
- **One message:** the whole count, one wake, one view run; no per-chapter progress (each would be a frame). Then the engine and the publication are dropped and the thread ends.
- **A panic** is caught (as the worker's is, #129) and logged once. The book stays readable, the folio shows the chapter part only, and the book isn't counted again under that key.
- **A key change drops the total at once**, so a total from another size or setting is never drawn; the theme isn't in the key (#203), so a theme change keeps it.

**The count is never stored.** A reading position stays a text anchor (ADR-0003). The page number is derived each time, `sum(counts[..spine]) + page + 1` of `sum(counts)` (`ook_core::BookPage`), and nothing new is written to `positions` or anywhere else. A book is counted again each time it opens (the user's answer 4): no migration, no stale counts after a layout change, and the layout code can change freely. Saved page counts are on the cut list.

## Considered options

- **Counting in the layout worker between jobs.** One engine, no second font registration. Rejected: a chapter's layout can't be interrupted, so a 120–270 ms phone chapter would sit in front of a typography change (250 ms budget, #207), a jump or a raster.
- **Parallel counting across cores.** Nothing waits on the count; it would spend more peak power and memory to finish sooner.
- **An estimate from bytes or characters.** It isn't a real screen, and "380" has to mean 380 turns at this size and setting (story 3).
- **Keeping each chapter's styled blocks (#204)** for a faster recount: a recount after a font-size step is only 10–20 % faster, and the footprint grows to 25–168 MB (#359 §1).
- **Storing the counts** (per book and key, in the library's database): instant totals on reopen, but a migration, invalidation whenever layout code changes, and page numbers that look stored. Rejected by the user (answer 4).

## Consequences

- The two engines must agree: the layout is deterministic, so the counter's count is the pages the strip turns through under the same key. `a_count_equals_the_laid_out_chapters` (`ook-layout`) pins it against the worker's way (a kept styled document restyled under another key first). Ticket 1 (#361) adds a debug cross-check: a window chapter whose laid-out count differs from the counter's for the same key logs and asserts.
- A count costs CPU each time a book opens or the key changes: 0.07–3.2 s on the Mac per book (#359 §1), an estimated 2–3.5× that on the iPhone. Ticket 6 (#366) measures it on the device.
- Headless tests hold the counter by default (`Services::count_hold`, closed in test builds), so the ~480 `app` tests never count a book; counting tests opt in (`testing::counting`) on small fixtures and wait for its one message (`testing::land_count`), never the wall clock.
- **The cache (#361):** a book keeps the counts of its last 4 layout keys, least recently used dropped first, in memory (`Book::counts`; 8 KB at most per key), and drops them all when it closes. A new key looks itself up: a hit shows its total at once and starts no counter (rotating back, undoing a font step); a miss is counted after the quiet second. The quiet second already holds a live resize back: every key change starts it again, and a count in flight stops at its next chapter.
- **A memory warning (#361)** cancels a count in flight (the cached totals stay) and counts again after the quiet second. A counted book has nothing to restart.
- **The debug cross-check (#361):** in debug builds, a window chapter laid out under a key the book has a count for, and the chapters held when a count lands, must have the pages the count says (`book::cross_check`); a mismatch is logged and `debug_assert!`ed. Release builds skip it.
- `just perf` prints `count_book_pg1661` and `count_book_time_machine` (phone and Mac pages, three runs each); `just corpus` runs `corpus_count_every_book` (every book at two viewports, naming the slowest book and chapter).

## Addendum: slice 15, the ToC's pages (#375)

> **Approval delegated.** Written with #375 under the user's "yes" to the slice-15 check-ins ([Spec: Slice 15](https://github.com/dimaportenko/ook/issues/374), decision 1). It widens what the count holds; the decision above (a second engine, in memory only, never stored) is unchanged.

- **The count also holds each ToC target's page in its chapter.** `Counter::start` is given the ToC's targets (`spine_index`, `fragment`) in entry order, from the book's own ToC, so entry indices are the panel's rows. While `count_pages` holds each chapter, every entry naming it gets its page there (0-based), and the result is one value, `ook_layout::Count { pages, toc }`: 4 bytes an entry, 8 KB a key for the corpus's longest ToC (2,014 entries). Still one message, one wake, cancellable between chapters, panic-safe, at utility QoS.
- **By the navigator's own rule.** `Chapter::target_page` (no fragment: page 0; a fragment: `page_of` its anchor; a fragment the document doesn't have: page 0, unlogged) is the one place the rule lives: `book::resolve` calls it for a ToC jump and the counter for the ToC's pages, so the number shown is where a tap lands. The landing keeps logging a missing fragment (`Book::go`, #17).
- **In memory only, derived into book-wide numbers.** The 4-key cache and the book's count keep the whole `Count`; entry *i*'s number is `sum(pages[..spine]) + toc[i] + 1` (`ook_core::toc_pages`), worked out each time and shown only behind the folio's gate (`Book::toc_pages`, behind `page_counts_on_screen`). Nothing new is written to the database.
- **The cross-check covers it.** `book::cross_check` also checks, for each ToC entry naming a chapter laid out under a counted key (or held when a count lands), that the shared rule on that chapter lands on the page the count recorded; a mismatch is logged and `debug_assert!`ed, as a page-count mismatch is.
- Its cost was measured below the corpus sweep's noise: +0.09 % over every corpus book at both viewports (#374 §1).
