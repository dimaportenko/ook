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
