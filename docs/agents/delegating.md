# Delegating a ticket to a subagent

For a coordinator that hands tickets to implementer subagents.

## Which model

Set the subagent's `model` every time; never rely on the inherited default. **Start on Sonnet.** Move to Opus only when it gets stuck or a result can't be explained. A ticket's suggested model wins unless the brief says why not: #366 suggested Sonnet for the device round, and it ran on Opus for no stated reason.

| Task | Model |
|---|---|
| Building from a detailed ticket; fixing a reviewer's findings that say what to change | Sonnet |
| Tests, measurements and device rounds that follow a written procedure (`measuring-on-device.md`) | Sonnet |
| Simulator checks and screenshots; merging, building and installing; specs' and walks' text edits; docs | Sonnet |
| Reviewing a small or docs-only PR | Sonnet |
| A prototype whose design is already clear; a bug with a known way to reproduce it | Sonnet first |
| Reviewing a larger or riskier PR: layout, gestures, audio, threads, saved data | Opus |
| Specs and design decisions; a bug nobody can explain; a number over budget with no known cause | Opus |
| Anything that could delete the user's books or touch real keys | Opus |

Sonnet needs the thinking done first: the ticket names the design, the rules and the acceptance criteria, and the brief says to stop and report rather than guess.

## Review runs at the coordinator

The `code-review` skill spawns two parallel reviewer subagents, and implementer subagents have no subagent tool. In slices 1 and 2 every implementer ran both axes itself, inside the context that wrote the code: the reviewer with the most context pressure and the most bias. So:

1. The implementer opens the PR and stops there. Its brief says: skip `code-review`; list in the PR body what you checked by hand, what you couldn't check, and every deviation from the ticket.
2. The coordinator runs `code-review` on the PR branch against `main`, with the ticket as the spec, and sends findings back to the implementer (or fixes them in a follow-up subagent).
3. Before merging, the coordinator runs `git fetch` and then `git log origin/main..<branch> --format='%an <%ae> / %cn <%ce>'`, and sends back any commit that isn't the user's (see "Never set a git identity" below).

Claims a reviewer re-checks rather than reads (slice 4 caught all three kinds stated but untrue):

- **The line-change table.** The PR body lists each changed line, the edit (change its output, not just delete it) and which test went red. Implementers claimed rows they hadn't run (#95, #98, #99), and #109 only deleted lines. The reviewer re-runs at least one row itself.
- **"Unreachable" / "can't happen".** The reviewer tries to reach it, with a test if it can. Reviews of #121, #123 and #126 each found one that was reachable.

## When CI is stuck

A macOS job cancelled at ~15 min with no steps run means GitHub had no runner, not a failure. So is a job still **pending** (queued, 0 steps run) several minutes after the push: it's starved too, it just hasn't timed out yet. (A job pending for seconds right after a push is only being scheduled.) Don't wait on re-runs: run the same commands locally at the PR's head (in its worktree), then merge on that and say so in the PR (`CI <job> starved; ran locally on <sha>: …`).

Never wait on CI: no `gh pr checks --watch`, no `gh run watch`. They block until the job ends, and a starved one ends only at its timeout (one blocked an agent for 25 minutes in slice 6). Check once (`gh pr checks <pr>`); if `macos` or `ios-sim` haven't run, run `just check` locally at the head and note it on the PR as above.

`just check` covers all three jobs (`linux`, `macos` and `ios-sim`'s `cargo build -p ook-ios --target aarch64-apple-ios-sim`); add `just check-ios` when the PR touches `apps/ios`.

A job that ran steps and failed is a real failure: fix it, never merge past it.

A PR that changes only `*.md` or `docs/**` doesn't run CI (`paths-ignore` in `ci.yml`): merge it after review, without waiting or running `just check`. `docs/agents/probe-rust.patch` is under `docs/` too; it's never built, so the same holds.

## What every implementer brief carries

- The ticket number, and `docs/agents/running-the-app.md` for anything that needs the real app (window, clipboard, simulator, device).
- Wrap long or interactive commands in `timeout`.
- Leave machine-wide settings alone (`defaults`, Simulator and Xcode preferences, global git config). If a check seems to need one, report it instead.
- Never set a git identity: no `git config user.name`/`user.email` (local or global), no `-c user.*`, no `GIT_AUTHOR_*`/`GIT_COMMITTER_*`. Commits use the user's global identity. If git asks for one, stop and report it. In slice 11 a repo-local `x <x@x>` (shared by every worktree) authored most of the branch commits of #276–#278; GitHub's squash merge added `Co-authored-by: x <x@x>`, which credited a stranger's account as a contributor, and `main` had to be rewritten.
- Commit (a WIP commit is fine) before any git command that rewrites the working tree: `checkout`, `restore`, `reset`, `stash`, `rebase`. A #87 implementer wiped its own uncommitted tests with `git checkout` and rewrote them.
- Branch from `origin/main` after a `git fetch`, never from the local `main` (`git worktree add -b <branch> ../<name> origin/main`), and before pushing check `git diff origin/main --stat` for deletions you didn't make. A slice-9 branch cut from a stale local `main` reverted #235's tests and fix in its commit tree; the reviewer caught it and it was rebuilt on `origin/main` (#236).
- Build in your worktree's own `target/`. To start warm, clone the main checkout's (`cp -c -R <main>/target .`); never point `CARGO_TARGET_DIR` at another checkout's. Cargo reuses a crate built from another checkout without rebuilding it, so `env!("CARGO_MANIFEST_DIR")` keeps that checkout's path: in #67, 15 tests failed looking for fixtures in a removed worktree until `cargo clean -p ook-testkit`.
- Once your PR is open and CI is green, remove your worktree (`git worktree remove`) and with it its `target/`. Fix-ups after review get a fresh worktree.

## Time tests in `deps` folders of similar size (#337)

A test binary's own folder slows macOS font fallback: CoreText lists the executable's folder, so a long-lived worktree's `target/debug/deps` (60,000+ entries, mostly loose `*.rcgu.o` objects) makes a test that falls back slower. It isn't CJK-specific: the same test with Latin text slowed too. #337 measured `ai_settings::committed_input_method_text_is_saved` at 0.38–0.57 s in place against 0.04 s for the same binary copied to an empty folder (~10×; ~1.4 s at ~140,000 entries in #334's review). After `just prune-deps` (69,778 → 9,879 entries) it took 0.08 s. Across the whole `app` binary the difference is small (9.15 s at 63,800 entries against 8.71 s in an empty folder, #354's review), so in practice it's this one test.

- **When you report a test's time, or compare main with a head, say each side's entry count** (`ls target/debug/deps | wc -l`) and time both in `deps` folders of similar size, or both pruned or fresh. A main-vs-head timing taken in worktrees of different ages measures the folders, not the change.
- **`just prune-deps`** (`scripts/prune-deps.py`; `--dry-run` only counts) prunes your own checkout's `target/debug/deps`. It deletes every library's loose `*.rcgu.o` (an executable's debug map points at the copies inside the `.rlib`), loose objects whose unit is gone, and each executable (test binary or bin, with its `.d` and objects) linked more than `--hours` (default 24) before the newest executable of the same name. It keeps every `.rlib`, `.rmeta`, `.dylib` and library `.d`, proc macros, and every executable within the window, so variants built in one session (`--workspace` and `-p ook-ui`, `ook-macos` with and without `devtools`) all stay. In #337, after building every cargo step of `just check` plus `cargo build -p ook-macos --features devtools` and `cargo test -p ook-ui --no-run`, a prune and a rerun of all of them rebuilt nothing, and every kept executable's debug map still resolved. An executable older than the window is relinked on its next run and pays macOS's first-launch scan.
- It holds cargo's build lock (`target/debug/.cargo-lock`), so it refuses to run during a build in that target. It refuses a path that isn't `…/target/debug/deps` or that goes through a symlinked `target`, `debug` or `deps`. Run it only on your own checkout's `target/`.
- Run it before timing tests in a worktree that has lived through many builds (`just tidy` removes whole finished worktrees; this is for the ones you keep).

## Budgets say how they're measured

A spec's budget names the reading, not just the number. Slice 5's "the tail is at most 2 frames" read as 2–3 frames (distance from rest) or 6–8 (per-frame motion), and #139 had to report both (#147). Write the definition next to the budget ("frames drawn ≥ 0.5 device px from rest"), so the implementer's test and the measurement agent measure the same thing.

A budget that ends on a timed wake is written from the frame clock of the poll that heard the input, not from the wake's deadline, and says whether it ends at the view run or at the present (#241: "interval + one frame" couldn't be met by an on-time wake).

A budget times what the reader waits for, end to end, not one call inside it. Slice 6's 500 ms layout budget timed `paginate` alone, so the heading-level pass beside it (12 → 45 ms on Eliot) went unbudgeted until #161 timed it on the side (#174). Slice 7 budgets a book's whole first open, from `Book::open` to the first frame that draws the page (#180), and records beside it, as sub-spans, the worker's own work and the waits between its steps (for the view's next job, for the next frame).

## Rune gaps: post early, bump at the next slice

When a ticket needs a workaround for a Rune gap, post the Rune issue (after the user's OK) while the ticket is in review, not at the end of the slice; the workaround's comment names it. In slice 5 all five issues were fixed upstream within a day. Don't bump Rune mid-slice to pick the fixes up: file one bump ticket for the start of the next slice (#146) that drops every workaround, so the slice's measurements and walk judge one Rune pin.

After every Rune bump, read what `scripts/ios-stack-frames.py` prints in `just check` against its 512 KB budget: the iOS Debug launch path overflowed the main thread's 1 MB stack on a bump, and only a Debug device build showed it (#239).

Before drafting any upstream issue (Rune, parley, fontique), search that tracker, open and closed, for the same ask and for nearby ones, and cite them in the draft. In slice 7 both memory drafts (#186) asked for things Rune already half had (`frame_latency`, `with_gpu_only`); the reviewer found the issues and the asks became narrower ones (rune#6664, #6665).

## Real windows and file panels

**An agent doesn't open a real Mac window of the app or a native file panel: that's where the user's walk begins, and a panel sits in the user's way.** Headless runs (`--snap`, `--tree`, `--script`) and the simulator are the agent's. The by-hand bullets in `running-the-app.md` that drive a real window ("Drive a real window", "Ook.app", "The open panel") are for the user, or for the one exception below.

**The slice 13 exception (the user's decision on #318).** The glass's backdrop blur draws only on the GPU, so no headless run can see it. For slice 13's work only, an agent may open **short runs of its own dev-build window** (`cargo run -p ook-macos --features devtools -- --data-dir "$DIR" …`, `DIR` a fresh `"$(mktemp -d)"` seeded from `fixtures/`) and screenshot it. The limits are in `running-the-app.md`, "Slice 13's agent-owned Mac window". In short:
- never `Ook.app`, never the user's library, keychain or books, never `../ook-walk-data`;
- **never press Add** (a native file panel);
- **don't open Settings › AI or the chat panel in your own window: they query the login keychain (ADR-0007).** Take those from the simulator with a made-up key, or leave them to the walk;
- one scenario per run, at most 60 s (killed by PID, as `running-the-app.md` shows: under `timeout 60 … &`, `$!` is `timeout`'s PID, not the app's), the window closed at the end; capture only your own window.

Put these in the brief of every slice-13 implementer and measurement agent. The exception doesn't extend to other slices' work or to the iPhone (the phone stays the user's to lend, under `measuring-on-device.md`).

## Handing a check to the user

The user does only what needs a person: a finger on the phone, rotating it, a real title-bar drag, judging by eye. Everything else is a subagent's first: the check recipes, the window script (`running-the-app.md`), and every device number (`measuring-on-device.md`). In slices 2 and 3 the user skipped the Instruments half of the walks, and an agent measured it all afterwards.

Every hand-off (a walk checklist, a "merge gate, by hand", a question in chat) carries:

1. **The build:** the commit, and the exact commands that build and run it. On macOS that is `just walk <ref>` (`<ref>` is a PR number, a branch or a commit; none means `origin/main`). It fetches, builds that commit in its own persistent worktree (`ook-walk`, warm after the first run; `rm -rf ../ook-walk/target` is the reset if its cache goes bad, so it never moves the main checkout's branch or touches its uncommitted work) and prints `walk: <commit> <subject>` before the window opens. Dev builds show the commit in the app: it sits small and grey in the chrome bar at the top, under the chapter label (`ook: <commit>` goes to stderr too). Release builds made for distribution don't. For iOS, name the Xcode scheme and configuration too (a Debug build shows the stamp). The hand-off says which commit to expect, and the user confirms the one in the window or on stderr matches: a binary built before the fix under test once sent the user through a whole check on the old code.
2. **The steps,** numbered, each one action.
3. **What pass looks like** for each step, and what to send back if it fails (a screenshot, the page number shown).

**VoiceOver checks are paused** (the user, after slice 11). Don't put VoiceOver steps in walks or merge gates, don't run VoiceOver checks on the simulator or the Mac, and don't block a ticket on one. If a spec still lists a VoiceOver step, skip it and say so in the hand-off. Checking the iOS accessibility tree in the simulator, and the headless a11y goldens and tests, are not VoiceOver checks: keep running them. Keep deferred VoiceOver issues (#275, #293) out of `ready-for-agent` until the user brings VoiceOver back.

Done when the user can do it without asking what's expected: "what's expected from me exactly?" means the hand-off is missing one of the three.

## Worktrees eat disk

Each worktree's `target/` is 3–27 GB (Rune's graphics stack is big). Parallel worktrees once filled the disk and stalled every agent. So the coordinator:

1. Runs `just tidy` after merges and before spawning a batch of parallel worktrees. It is a dry run that lists what would go and why the rest stays; `just tidy --yes` removes. It removes only finished worktrees (merged PR, or branch deleted on origin) and keeps any that are dirty, unpushed or have a process inside.
2. Checks free space first (`tidy` prints it). Under ~30 GB, tidy before spawning, and spawn fewer at once.
3. Paces builds: at most one heavy build (`cargo` or `xcodebuild`) at a time on this Mac. Every other agent builds under `nice -n 10`. An agent told to pause must kill its own background builds first, because a pause alone doesn't stop them (three agents building at once took the load to 30–130 in slice 12).

The main checkout's `target/` stays: it is the warm cache that keeps builds fast. `just tidy --trim-incremental` drops only its `incremental/` dirs (a few GB, rebuilt on the next build) when space is tight.
