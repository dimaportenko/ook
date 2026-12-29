# Coding standards

## Tests and the dev loop

Keep the loop **tight**: quick enough to run on every change, reliable enough that a red result always means a real bug. Every test has to earn its place. Code review checks each rule below. The test kinds and recipes these rules refer to come from [Define the test strategy](https://github.com/dimaportenko/ook/issues/21).

**Fast**
- On a warm build, `cargo test --workspace` (not counting compile time) finishes within about 10 s, and any single test within about 1 s. Why: `just check` runs before every push, so whatever it costs is paid on every change.
- If a test can't fit that budget, it's `#[ignore]`d and runs from a `just` recipe: corpus sweeps (`corpus_*`) from `just corpus`, timings from `just perf` (which skips the `live_*` provider tests, `just smoke`, and the `snap_*` snapshot writers, and unsets the provider keys, so it never sends a request), deep property runs from `just soak`. None of them run in `just check`. Why: the slow checks still matter, but they run when their area changes, not every time.
- A test's time is read in a `deps` folder of a size like the one it's compared with: report `ls target/debug/deps | wc -l` beside any per-test time, and time main and head with similar counts (or both after `just prune-deps`). Why: macOS font fallback lists the test binary's folder, so 60,000+ stale entries made one test ~10× slower than the same binary in an empty folder (#337, `docs/agents/delegating.md`).
- Use small fixtures, the smallest one that shows the behaviour. Property tests run at the default case count. Why: the size of the input is what usually makes a test slow.
- Each crate has one integration-test binary: a new area is a module under `tests/<binary>/` (`ook-ui`'s `app`, `ook-layout`'s `layout`, `ook-testkit`'s `testkit`), not a new `tests/*.rs` file. No crate runs doctests (`[lib] doctest = false`) until one has a doc example. Why: on macOS every newly linked binary is scanned on its first launch (1–20 s each, #151), `cargo test` runs binaries one at a time, and rustdoc's doctest pass costs ~1.7 s a crate with nothing to run. The cost: a compile-only build after an `ook-ui` edit (`cargo test -p ook-ui --no-run`) is ~1 s slower, since its four modules build in one rustc; any test run pays that back.
- When a test is over budget because the code under it is slow unoptimized, raise that crate's dev `opt-level` (as `ook-layout` has) before cutting cases or coverage, and say so in the PR. Why: it keeps the coverage and speeds up every test that crate serves.

**Reliable**
- Tests are deterministic. Time comes from Rune's virtual clock (`frame(dt)`, `settle_all()`), services are the fakes in `ook_ui::testing`, the database is a tempfile, AI replays recorded transcripts, fonts are bundled, and any randomness uses a fixed seed. Why: a flaky test teaches everyone to ignore red.
- Tests never call `sleep`, read the wall clock, use the real network, depend on system fonts, or rely on another test's state. Live smoke tests stay `#[ignore]` and read their keys from the environment.
- Headless runtimes start with the window focused, as the app's is (`ook_ui::testing::headless`): Rune blinks carets and runs some focus-only work only in a focused window. A test of an unfocused window says so in its name. Why: #84's blinking caret passed every headless test because a headless window starts unfocused.
- If a test flakes, fix it or delete it in the same change. Reproduce it first with `just stress` (one test, many parallel runs, under CPU load) and show the before/after failure counts. Why: a retry just hides the flake, and a fix nobody saw fail is a guess.
- A test helper that waits on another thread (like `settle`) waits only for what that thread owes, and on a timeout panics with the state it saw. Why: #52's `settle` waited on a worker that owed nothing, and only under load.

**Valuable**
- Each test pins down one of three things: a behaviour a user notices, a behaviour a later slice builds on, or a decided invariant from an ADR or a ticket. Its name says which (`commit_on_40pt`, `page_of_anchor_of_is_identity`). Why: those are what break silently.
- Tests sit at the seams the slice spec names (the `ook-layout` snapshots and properties, the headless `ook-ui` runtime, pure-logic units) and assert through public interfaces. Why: one test at a high seam covers many internals and survives refactors.
- A test of a user action drives it the way the platform does (⌘C as `Key::Command('c')`, a phone tap as touch, not mouse) and asserts what the platform receives (`copy_request`, pixels), not internal state (`selected_text()`). A user-visible look (a colour, a highlight, a scale) gets a pixel assertion, and one Rune picks by default counts as a decision to make. Why: #32's copy test read `selected_text()` while the real path went untested, and Rune's default 20 % white highlight was invisible on white paper.
- A fix's regression test goes red when any line of the fix is removed. Review checks this by deleting the fix's lines one at a time (wiring included) and reports which tests went red. A line no headless test can reach (Rune keeps the API crate-private) is named in the PR and in the comment beside the test seam, with the by-hand check that covers it. Why: #81's test fed the window position straight into `State`, so deleting the `on_screen_layout` wiring left it green.
- Don't write tests for trivial getters, constructors, derive output, or behaviour Rust, Rune or a dependency already guarantees. Don't write tests that restate the implementation. Why: they cost run time and upkeep and never catch a bug.
- When a test overlaps another one, merge or delete it. That includes ported ook-reader tests: port the ones that still pin a behaviour, and when you drop one, say why in the commit message. Why: every test is code someone has to read and run.

**The gate is local**
- There's no CI: `just check` on the PR's head is the gate (`docs/agents/delegating.md`). Add a step to it only when it catches something the others miss. Why: hosted macOS runners were often unavailable, and repeated what had already run here.

## Input on the page

- Page input goes through ADR-0005's gesture arbiter: a change adds a row (a rule and its unit test) and leaves the page's Rune handlers translating only. The PR names every existing input the new one overlaps (tap, edge zone, drag selection, window move, keys with a surface open) and the rule that decides each. Why: #78's window drag and the margin-drag turn were each found alone, by hand, because each handler checked only what it knew about.

## Hosts and upstream workarounds

- A change the headless runtime can't see (the iOS host, `ook-ios`, the display link, scale, safe areas, the macOS window or pasteboard) lists a by-hand check in its PR, on a device for iOS, and the check lands in the slice's by-hand walk. The simulator doesn't count for iOS. Why: Rune's simulator fallback drew a white-screen bug and hid a 1× scale bug that the device showed at once (#46). See `docs/agents/running-the-app.md`.
- A workaround for a bug in Rune or another dependency names the upstream issue and when to remove it, in the code comment beside it. Why: without the link nobody knows when the workaround can go, so it stays forever.
