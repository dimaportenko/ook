# AGENTS.md

## Agent skills

### Issue tracker

GitHub Issues on dimaportenko/ook, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, created lazily. See `docs/agents/domain.md`.

### Running the app

Checking behaviour in a real window, the iOS simulator or a device, measuring on the iPhone, or reading Rune's source at the pinned rev: see `docs/agents/running-the-app.md` (a real window: only under the slice 13 exception in `delegating.md`).

### Delegating

Handing a ticket to a subagent or a check to the user, where code review runs, and cleaning up worktrees (`just tidy`): see `docs/agents/delegating.md`.

### Coding standards

Read `CODING_STANDARDS.md` before writing or reviewing tests, test fixtures or CI. It covers the tight dev loop: a fast default test run, deterministic tests, and only tests that earn their place.
