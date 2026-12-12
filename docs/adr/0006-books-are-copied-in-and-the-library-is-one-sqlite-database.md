---
status: accepted
---

# Books are copied into the app's data folder, and the library is one SQLite database with forward-only migrations

> **Accepted by the user.** The agent drafted it with approval delegated while writing the slice-4 spec (#102); the user reviewed and accepted it, and decided the dev-build data folder (below).

Importing a book **copies** the picked EPUB into the app's own data folder as a **managed copy** (`books/<uuid>.epub`, with its cover beside it), and the app never reads the source again. The data folder is `<home>/Library/Application Support/com.dimaportenko.ook/` on both platforms; on iOS `<home>` is the app's container, so the folder is invisible in Files and kept out of Documents. Everything about the books lives in one SQLite database there, `library.sqlite3` (rusqlite, SQLite bundled, WAL, foreign keys on), whose rows hold bare file names, never paths. The schema moves only forward: numbered migrations, each in one transaction, with the version in `PRAGMA user_version`; a database newer than the app is refused and left untouched. The **reading position** is a row per book holding the spine index and the text anchor as ADR-0003 serializes it, written each time navigation moves it.

We chose copying because it makes file access a non-problem on both platforms. The macOS app is not sandboxed (personal builds; the App Store is on the never list), and on iOS Rune's document picker hands us the file with its security scope open, so a copy taken then is ours to keep. No security-scoped bookmark is stored anywhere, so none can go stale, and moving, renaming or deleting the original never breaks the library. We chose `user_version` migrations because ook-reader had none (it re-ran `CREATE TABLE IF NOT EXISTS` and tolerated old shapes in code), and slices 8, 10 and 12 each add tables. Decided in [Spec: Slice 4, library and reading position](https://github.com/dimaportenko/ook/issues/102).

## Considered options

- **Open books in place through security-scoped bookmarks** (no copy): saves disk space. Rejected: every open becomes a resolve-and-start-access that can fail (stale bookmark, the file moved, iCloud evicted it), it needs the sandbox entitlements on macOS to mean anything, and the library would break whenever the user tidies their files. ook-reader copied too.
- **Pick with `asCopy: YES` on iOS** (the system copies into our Inbox): rejected because Rune's picker opens in place, and the in-place path is a stable upsert key for "this file again", where an Inbox copy's path isn't.
- **A content hash as the upsert key** instead of the source path: it would catch the same book picked from two places. Rejected for now: ook-reader keys on the source path (its tests and slice 12's importer assume it), and opening in place makes the path stable on iOS too.
- **sqlx with `migrate!`** (ook-reader's ADR-0006, never built): async, and blocked there by a `libsqlite3-sys` conflict. `ook-core` is synchronous (#10), so rusqlite with a small migration list is enough.
- **The system SQLite** on iOS instead of the bundled one: smaller, but two SQLite versions to reason about. Bundled keeps both platforms identical.
- **Documents on iOS**: would show the books in Files and invite edits under the app's feet. Application Support doesn't.

## Consequences

- The library costs disk: each book is stored once more. Deleting a book in the app frees it.
- One connection, on the UI thread; every query is one row. Slow file work (copying, reading metadata, writing and decoding covers) runs on a library worker thread in `ook-ui`, as layout does on its worker.
- Because every change of position is written as it happens, killing the app loses nothing and no lifecycle hook is needed. A stored anchor that no longer resolves falls back to its chapter's start (ADR-0003).
- The connection runs WAL with `synchronous = NORMAL` (#111): a commit doesn't wait on fsync, which on the iPhone cut a position save from a 1.65 ms median (8.7 ms max) to 0.67 ms. A kill loses nothing; a power loss can drop the last commits but leaves the database consistent. It's a per-connection setting, not stored in the file.
- The iOS container path changes on reinstall; bare file names make that harmless.
- RuneView keeps the scopes of the 64 most recently picked files open, across picks (a FIFO), so more than 64 picked files not yet staged fail the oldest: one pick of more than 64, or a second pick made while the first is still staging (pick 40, then 30 more: the scopes of the first batch's first 6 close, and those fail if the worker hasn't staged them yet). They count as failed imports; nothing hangs (#107's review).
- Dev builds (debug and `just walk` builds, the same rule as the build stamp) default to a separate folder, `~/Library/Application Support/com.dimaportenko.ook.dev/`, so testing never touches the user's real library (decided by the user). Release builds use the real folder. `--data-dir` overrides either and points agents, walks and snapshots elsewhere. Slice 12's import fills a freshly created database only.
- If the macOS app is ever sandboxed, the open panel still grants access for the session, which is all a copy needs.
- Migration 2 (#203) adds `settings`: one row holding the six **reading settings** as ook-reader's `settings` table does (the theme and font as slugs, the rest as integers), so slice 12's import maps it one to one. Each field is read on its own: one this build can't read (an unknown slug, a number outside its setting's limits, a missing value) is that field's default, never the row's. It's saved on each change, on the UI thread, as a position is. A loose book opens the database at launch whenever there's a data folder (`ook-macos <path>` always has one), for the settings alone, so it opens in the saved theme and a change there is saved (#211's review); only with no data folder are the settings kept in memory.
