---
id: 05
title: Define the fit criteria Rune must pass
labels: [wayfinder:grilling]
status: closed
assignee: Dima Portenko
blocked_by: []
---

## Question

What pass/fail bar must Rune clear in the book-view spike to be chosen? Pin down must-haves (e.g. paginated chapter with italics/headings, cross-paragraph selection readable as a string, smooth page turn, runs in the iOS simulator, idles at zero frames on a static page so it doesn't drain battery), nice-to-haves, deal-breakers (e.g. no path to Android, unpatchable gaps), and how pre-release risk is weighed.

## Resolution

Settled in a grilling session (2026-11-28). The spike in [Spike a paginated, selectable chapter in Rune](06-rune-book-view-spike.md) is judged against this bar.

**Must-haves**
1. **Rune can draw text our own code laid out.** Rune paints glyph runs positioned by our parley-based layout, and selection and hit-testing still work over them. Rune's thin `Span` styling (no family, letter-spacing, small caps or hyphenation) is not a deal-breaker if this works. If it doesn't, the fallback is Rune's own text for book pages, which must render the full Sherlock chapter acceptably.
2. **iOS simulator:** a minimal Swift host we write renders the chapter, turns pages and selects text. No real device needed yet.
3. **No frames on a still page:** on macOS the headless runtime reports `animating == false` once a page turn settles; on iOS our host pauses `CADisplayLink`.
4. **Selection within a page:** across paragraphs, with the selected string readable back.
5. **Performance:** page turns drop no frames on macOS (60 Hz, or 120 Hz on ProMotion). Laying out and paginating one Sherlock story takes under 200 ms in a release build.

**Nice-to-haves**
- An Instruments energy measurement on a real iOS device.
- Extending a selection across a page turn.
- macOS VoiceOver reading the page text.

**Credible path required (not proven in the spike)**
- iOS soft-keyboard text input: our own `UITextInput` bridge or Rune's iOS shell (its milestone M6).
- iOS VoiceOver.
- Android (it already has a host and CI builds).

**Accepted risk:** pre-release Rune. We pin a specific revision, upgrade it deliberately, and keep Rune confined to the UI crate; `ook-core` and `ook-layout` must never depend on it.

**Verdict rule**
- All must-haves pass: Rune is chosen.
- A must-have fails but our own code can work around it: Rune is chosen, and the workaround goes into the spec.
- A must-have can only be met by **forking Rune**: Rune fails, and the fallback framework evaluation becomes a ticket.
