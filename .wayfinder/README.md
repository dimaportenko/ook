# Wayfinder — local markdown tracker

This repo has no remote issue tracker, so wayfinder maps live here as markdown.

## Layout

```
.wayfinder/
└── <map-slug>/
    ├── map.md          # the map (label wayfinder:map)
    └── NN-<slug>.md    # child tickets, one file each
```

## Ticket frontmatter

```yaml
---
id: NN                      # identity; refer by title in prose, id rides inside links
title: <name>
labels: [wayfinder:research | wayfinder:prototype | wayfinder:grilling | wayfinder:task]
status: open | closed
assignee:                   # empty = unclaimed; set it first to claim
blocked_by: [NN, ...]       # native-blocking stand-in
---
```

## Wayfinding operations

- **Child of the map**: any `NN-*.md` file in the map's folder.
- **Claim**: set `assignee:` before any work.
- **Blocking**: `blocked_by:` lists ticket ids; unblocked when every listed ticket is `closed`.
- **Frontier**: `status: open`, every `blocked_by` closed, `assignee:` empty.
  `grep -l "status: open" .wayfinder/<map>/[0-9]*.md` then check `blocked_by` / `assignee`.
- **Resolve**: append a `## Resolution` section (the resolution comment), set `status: closed`,
  add a line to the map's *Decisions so far*.
- **Assets**: link them from the ticket (e.g. a `research/<name>` branch), never paste them in.
