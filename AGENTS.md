# AGENTS.md

## Agent skills

### Issue tracker

GitHub Issues on dimaportenko/ook, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, created lazily. See `docs/agents/domain.md`.

### Coding standards

Read `CODING_STANDARDS.md` before writing or reviewing tests, test fixtures or CI. It covers the tight dev loop: a fast default test run, deterministic tests, and only tests that earn their place.
