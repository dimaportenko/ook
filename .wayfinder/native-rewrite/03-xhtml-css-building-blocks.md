---
id: 03
title: Survey Rust building blocks for XHTML and a book-CSS subset
labels: [wayfinder:research]
status: open
assignee:
blocked_by: []
---

## Question

Which pure-Rust crates parse EPUB XHTML and a subset of CSS well enough to build a reader-owned block model?

- XML/XHTML parsing that respects self-closing tags (`<a id="x"/>`, the ADR-0003 bug): quick-xml, roxmltree, xml5ever, html5ever.
- CSS parsing + selector matching + cascade for an allowlist: cssparser, lightningcss, selectors, simplecss — effort to compute styles for a property subset.
- Text shaping / line breaking / hyphenation if we own layout: parley, cosmic-text, hyphenation crates.
- How established native (non-webview) readers do this — e.g. KOReader/crengine — what CSS subset they support and why.
