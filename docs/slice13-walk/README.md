# Slice 13's walk captures (#328, for #330)

Headless `--snap` captures of `01a1dcc` (the last slice-13 build ticket, #327), Rune `47afa67`. Each one shows the build stamp `01a1dcc`. They're the native captures #318's "Visual walk" asks for, to compare with the approved overviews by eye. **They aren't pixel baselines, and no test reads them.**

- **They're drawn on the CPU.** `--snap` uses Rune's CPU painter, so the backdrop blur under the ToC, Aa, the listboxes and the delete dialog is the CPU's version, not the Metal one. The GPU glass was checked in the simulator (`docs/measurements.md`, "Slice 13 (without the phone)"). The Mac's GPU glass is left to the walk (#330): this round opened no Mac window.
- **The library:** a temp `--data-dir` seeded with the import example from `fixtures/` (*The Adventures of Sherlock Holmes*, *The Time Machine*, *Images*, *Links*, *Embedded fonts*) and `just corpus` books (`pgimg-1342` and the Standard Ebooks titles except *The Time Machine*, which `fixtures/` already has): 17 books, all public domain or CC0. *Images* has a plain orange cover. *Links* and *Embedded fonts* have no cover, so they show the placeholder. The theme was set in the data folder's `settings` row (`day`, `sepia`, `night`), so every scene reads its theme as a saved setting would.
- **The book scenes:** `library-book-panel` opens the library's first book (*Crime and Punishment*, its title page) with Aa open. The prompt template in its This book group is the app's built-in default (`ook-core/src/ai.rs`). `book-toc` opens `fixtures/pg1661.epub` at spine 3 with the ToC open.

## The set

`mac-*` are 1280 × 900 at 1×, `phone-*` 390 × 844 at 2×, and `landscape-*` 844 × 390 at 2× (compact landscape). Every scene was run with `--settle`, and each read `animating frames 0, at-rest frames 0`.

| Scene | Day | Sepia | Night |
|---|---|---|---|
| The library (`library`) | `mac-day-library`, `phone-day-library` | `mac-sepia-library`, `phone-sepia-library` | `mac-night-library`, `phone-night-library` |
| The delete confirmation (`library-delete`) | `mac-day-delete`, `phone-day-delete` | `mac-sepia-delete`, `phone-sepia-delete` | `mac-night-delete`, `phone-night-delete` |
| Aa over a library book (`library-book-panel`) | `mac-day-aa`, `phone-day-aa` | `mac-sepia-aa`, `phone-sepia-aa` | `mac-night-aa`, `phone-night-aa` |
| The ToC over a page (`book-toc`, `book-toc-sepia`, `book-toc-night`) | `mac-day-toc`, `phone-day-toc` | `mac-sepia-toc`, `phone-sepia-toc` | `mac-night-toc`, `phone-night-toc` |
| Settings, as it opens (`settings`: the Reader theme wide, the list narrow) | `mac-day-settings`, `phone-day-settings` | `mac-sepia-settings`, `phone-sepia-settings` | `mac-night-settings`, `phone-night-settings` |
| A listbox open in Aa (a `--script` click on the trigger, captured at 3 s) | `mac-day-aa-listbox` (Theme) | | `phone-night-aa-listbox` (Font) |
| Compact landscape | `landscape-day-library`, `landscape-day-aa` | | `landscape-night-toc` |
| Reduce Transparency (`--prefer reduce-transparency`) | `rt-mac-day-delete`, `rt-mac-day-aa` | `rt-mac-sepia-toc`, `rt-mac-sepia-aa-listbox` | `rt-phone-night-aa`, `rt-phone-night-delete` |

To make one again (in a worktree at the commit, with no local changes so the stamp has no `-dirty`):

```sh
cargo build -p ook-macos --features devtools
DIR="$(mktemp -d)"; cargo run -p ook-core --example import -- --data-dir "$DIR" fixtures/*.epub corpus/pgimg-1342.epub …
sqlite3 "$DIR/library.sqlite3" "INSERT INTO settings (id, theme) VALUES (1, 'sepia') ON CONFLICT(id) DO UPDATE SET theme = excluded.theme"
target/debug/ook-macos --snap out.png --scene library-delete --settle --data-dir "$DIR" --size 1280x900 --scale 1 [--prefer reduce-transparency]
```

The listbox captures add `--script` with `[{"t": 0.4, "type": "move", "key": "theme-trigger", "wait_s": 5}, {"t": 0.5, "type": "click", "key": "theme-trigger"}]` (or `font-trigger`) and `--at 3`.

## Against the reference overviews

The approved overviews (the user's local files, not in the repo) are composition references, not baselines. #318 says **native behaviour wins over the mocks**. Each row compares the arrangement on screen, not the pixels.

| Screen | Matches the reference | Differs, and why |
|---|---|---|
| The library, wide and narrow | Six columns at 1280 and two at 390. The heading is on the left, with Add, Edit and the gear as pills on the right. Covers are 2:3 with rounded corners and a soft shadow, and nothing sits under them (no captions) | The dev build's stamp sits in a small line above the heading (release builds have none). The fixtures bring placeholder covers and one flat-colour cover, where the overview shows only illustrated covers |
| Edit and the delete confirmation | The trash badge is at each cover's top-right corner, and Add, Done and the gear stay in the header. A dimmed backdrop sits behind a centred glass card. "Delete book?" is the title, with one line naming the book. Cancel and Delete are matching pills, Cancel with the focus ring and Delete solid red | On the phone the card spans nearly the whole width, as in the reference. The CPU snap's blur behind the card is softer than the GPU's (see the simulator) |
| Reading: the chrome | A floating glass bar holds Close on the left, the chapter label centred, and Aa then Ask AI on the right. The folio is centred under the page | Native adds the **ToC button** (the overview shows none) and **Ask AI is an icon-only button** (#339; the overview has a labelled pill). The dev stamp sits under the chapter label |
| Reading settings (Aa) | The rows are the same, in the same order: Theme and Font listboxes with an accent chevron, then the four steppers with − and + | The overview shows a centred, titled sheet with a close button. Native has a **popover anchored under Aa**, with no title, over the page on both sizes, and it adds the **This book** prompt group below the steppers (#249). Walk step 3 and #330's added step (bottom sheets on the iPhone) judge this |
| The ToC | — (no overview) | A glass popover under the chrome, with the current entry tinted in the accent and set in stronger type |
| Settings › Reader theme | The back button and serif "Settings" heading, the section's serif heading, then one grouped card with the same six rows and controls as Aa | Wide, native keeps the sidebar of sections. The overview shows only the narrow drill-down |
| Settings › AI and the chat | (from the simulator; not in the snap set) The AI groups are cards with the key field and a Save pill, and Forget is red once a key is saved. The chat has its title, a model picker and Close on top, with the composer on paper at the bottom | Native's chat composer has Reset and Send beside it (decision 5 as amended for the chat, #318). The overview shows the field alone |
