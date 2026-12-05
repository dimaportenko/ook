# Coding standards

## Tests and the dev loop

Keep the loop **tight**: quick enough to run on every change, reliable enough that a red result always means a real bug. Every test has to earn its place. Code review checks each rule below. The test kinds, recipes and CI jobs these rules refer to come from [Define the test strategy](https://github.com/dimaportenko/ook/issues/21).

**Fast**
- On a warm build, `cargo test --workspace` (not counting compile time) finishes within about 10 s, and any single test within about 1 s. Why: `just check` runs before every push, so whatever it costs is paid on every change.
- If a test can't fit that budget, it's `#[ignore]`d and runs from a `just` recipe: corpus sweeps (`corpus_*`) from `just corpus`, timings from `just perf`, deep property runs from `just soak`. None of them run in `just check` or CI. Why: the slow checks still matter, but they run when their area changes, not every time.
- Use small fixtures, the smallest one that shows the behaviour. Property tests run at the default case count. Why: the size of the input is what usually makes a test slow.

**Reliable**
- Tests are deterministic. Time comes from Rune's virtual clock (`frame(dt)`, `settle_all()`), services are the fakes in `ook_ui::testing`, the database is a tempfile, AI replays recorded transcripts, fonts are bundled, and any randomness uses a fixed seed. Why: a flaky test teaches everyone to ignore red.
- Tests never call `sleep`, read the wall clock, use the real network, depend on system fonts, or rely on another test's state. Live smoke tests stay `#[ignore]` and read their keys from the environment.
- If a test flakes, fix it or delete it in the same change. Why: a retry just hides the flake.

**Valuable**
- Each test pins down one of three things: a behaviour a user notices, a behaviour a later slice builds on, or a decided invariant from an ADR or a ticket. Its name says which (`commit_on_40pt`, `page_of_anchor_of_is_identity`). Why: those are what break silently.
- Tests sit at the seams the slice spec names (the `ook-layout` snapshots and properties, the headless `ook-ui` runtime, pure-logic units) and assert through public interfaces. Why: one test at a high seam covers many internals and survives refactors.
- Don't write tests for trivial getters, constructors, derive output, or behaviour Rust, Rune or a dependency already guarantees. Don't write tests that restate the implementation. Why: they cost run time and upkeep and never catch a bug.
- When a test overlaps another one, merge or delete it. That includes ported ook-reader tests: port the ones that still pin a behaviour, and when you drop one, say why in the commit message. Why: every test is code someone has to read and run.

**Fast CI**
- CI caches cargo and builds each target once per job. Run checks in parallel jobs, not one after another, and add a job only when it catches something the existing jobs miss. Why: slow CI makes merges pile up and weakens the gate.
