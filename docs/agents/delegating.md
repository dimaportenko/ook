# Delegating a ticket to a subagent

For a coordinator that hands tickets to implementer subagents.

## Review runs at the coordinator

The `code-review` skill spawns two parallel reviewer subagents, and implementer subagents have no subagent tool. In slices 1 and 2 every implementer ran both axes itself, inside the context that wrote the code: the reviewer with the most context pressure and the most bias. So:

1. The implementer opens the PR and stops there. Its brief says: skip `code-review`; list in the PR body what you checked by hand, what you couldn't check, and every deviation from the ticket.
2. The coordinator runs `code-review` on the PR branch against `main`, with the ticket as the spec, and sends findings back to the implementer (or fixes them in a follow-up subagent).

## What every implementer brief carries

- The ticket number, and `docs/agents/running-the-app.md` for anything that needs the real app (window, clipboard, simulator, device).
- Wrap long or interactive commands in `timeout`.
- Leave machine-wide settings alone (`defaults`, Simulator and Xcode preferences, global git config). If a check seems to need one, report it instead.
- Once your PR is open and CI is green, remove your worktree (`git worktree remove`) and with it its `target/`. Fix-ups after review get a fresh worktree.

## Worktrees eat disk

Each worktree's `target/` is 3–27 GB (Rune's graphics stack is big). Parallel worktrees once filled the disk and stalled every agent. So the coordinator:

1. Runs `just tidy` after merges and before spawning a batch of parallel worktrees. It is a dry run that lists what would go and why the rest stays; `just tidy --yes` removes. It removes only finished worktrees (merged PR, or branch deleted on origin) and keeps any that are dirty, unpushed or have a process inside.
2. Checks free space first (`tidy` prints it). Under ~30 GB, tidy before spawning, and spawn fewer at once.

The main checkout's `target/` stays: it is the warm cache that keeps builds fast. `just tidy --trim-incremental` drops only its `incremental/` dirs (a few GB, rebuilt on the next build) when space is tight.
