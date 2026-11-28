---
id: 03
title: Survey Rust building blocks for XHTML and a book-CSS subset
labels: [wayfinder:research]
status: closed
assignee:
blocked_by: []
---

## Question

Which pure-Rust crates parse EPUB XHTML and a subset of CSS well enough to build a reader-owned block model?

- XML/XHTML parsing that respects self-closing tags (`<a id="x"/>`, the ADR-0003 bug): quick-xml, roxmltree, xml5ever, html5ever.
- CSS parsing + selector matching + cascade for an allowlist: cssparser, lightningcss, selectors, simplecss — effort to compute styles for a property subset.
- Text shaping / line breaking / hyphenation if we own layout: parley, cosmic-text, hyphenation crates.
- How established native (non-webview) readers do this — e.g. KOReader/crengine — what CSS subset they support and why.

## Resolution

**Recommended stack: roxmltree + an entity pre-pass for XHTML; simplecss behind our own trait for CSS; our own cascade; parley for layout; hypher for hyphenation.**
- roxmltree 0.21 and quick-xml both treat `<a id="x"/>` as empty, which a probe confirmed. html5ever reproduces the ADR-0003 bug. roxmltree rejects `&nbsp;`, so we need an entity pre-pass. xml5ever (alpha) is only an optional lenient fallback.
- CSS: start with simplecss 0.2 (CSS 2.1 plus matching). Switch to cssparser + selectors (MPL-2.0, frequent churn) only if real books need `:not` or `nth-*`. Skip lightningcss and stylo. The USER > author > RS cascade is about 300-500 lines of our own code, following Readium CSS.
- parley 0.13 handles justify, indent, inline boxes and spacing. **Hyphenation and pagination are ours to build** (hypher 0.1.8).
- crengine/KOReader (GPLv2, used as a reference only) supports a large CSS subset, and its "style tweaks" let the reader override publisher styles.
- The findings list these as open spikes: how often real EPUBs fail strict parsing, simplecss's selector coverage, Fontique on iOS/Android, and parley with external hyphenation breaks. The allowlist in §4.3 is a proposal, not a sourced result.

Findings: branch `research/xhtml-css-building-blocks`, `research/xhtml-css-building-blocks.md`.
