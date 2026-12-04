# Rune accessibility for paginated book text

Ticket: [#15 Audit Rune's accessibility support for paginated book text](https://github.com/dimaportenko/ook/issues/15). Parent map: #1. Blocks #22.

**Question.** Does Rune build an accessibility tree on macOS and iOS? Can our custom-drawn page (a `Pixels` raster plus a `positioned_text` layer, ADR-0001) publish text nodes, ranges and bounds? What do VoiceOver page reading, rotor navigation and "read all" across page turns need from us? Which gaps would need a Rune fork or upstream work?

**Sources.** Rune `dev` at `e9233e3881e2eb7e6de2e6f54c9b84bc637bf68b` (the rev the spike pins), read from a local checkout; paths below are relative to the Rune root. `accesskit_ios 0.2.2` and the Rune-vendored `accesskit_macos` (`vendor/accesskit_macos`), read from source. AccessKit docs on docs.rs / crates.io. Prior notes: `research/rune-book-view-audit.md` §7 (which left iOS "unknown"), and the spike on `origin/prototype/rune-book-spike`.

**Nothing was run.** No VoiceOver session, no build. "Supported" means present in source. Everything about how VoiceOver behaves (read-all, rotor, page turns) is reasoning from Apple's API contract plus what the adapters implement, and is marked **unverified** where it matters. A hands-on spike is the first follow-up (section 6).

---

## 1. Verdict

- **macOS: yes, a real tree, no fork needed.** Rune builds an AccessKit tree and feeds `accesskit_macos`'s `SubclassingAdapter` (NSAccessibility). Rune already carries patches for that adapter and the spike's `[patch.crates-io]` block already picks them up.
- **iOS: Rune ships nothing, but the hook is in place and AccessKit now has the adapter.** Rune's `Adapter::new` returns `None` on iOS. The missing piece is `accesskit_ios` (published 2026-05-11, 0.2.2 on 2026-10-25, built on the same `accesskit ^0.25.2` Rune pins). `rune::AccessibilityLink` is public and returns a plain `TreeUpdate`, so our Swift/Rust host can wire the two together. **No Rune fork**, but it is our code to write and test.
- **Our `positioned_text` layer does not publish text to the tree. This is the main gap.** The selection layer is invisible to assistive tech apart from one label. No text runs, no per-character bounds, no selection. The code that would have made it accessible exists in `rune-text` but nothing in `rune` calls it. We can work around this without a fork by publishing our own paragraph-level nodes (section 4).
- **"Read all" across page turns is the real risk.** On iOS it needs `UIAccessibilityTraitCausesPageTurn` and `accessibilityScroll:` on the last element. `accesskit_ios` sets neither the trait nor a path for non-scroll nodes. Closing that is a small patch to `accesskit_ios` (AccessKit accepts PRs; Rune does not) or host-side elements. On macOS there is no documented equivalent, so it needs a design and a spike.
- **Recommendation: proceed with Rune; accessibility does not force a fork or reopen the framework decision.** Plan the three gaps below as our work: (1) our own a11y nodes for the page, (2) an iOS adapter in our host, (3) the page-turn/read-all mechanism. Treat (3) as the thing to prove first. If it needs `accesskit_ios` changes, upstream them, and carry a `[patch]` meanwhile, the same mechanism Rune itself uses for AccessKit (`Cargo.toml:151-188`).

---

## 2. Does Rune build an accessibility tree?

| Platform | Status | Evidence |
|---|---|---|
| macOS | supported | `crates/rune/src/a11y/macos.rs:15-34`: `accesskit_macos::SubclassingAdapter` over winit's `NSView`. Fails soft (returns `None`, logs) if the view is already KVO-subclassed (`macos.rs:21-29`). `update_if_active` then `events.raise()` (`macos.rs:37-39`); view focus is forwarded (`macos.rs:41-43`). |
| iOS | **not wired** | `a11y/mod.rs:248-251`: "`None` where Rune has no adapter (the `accessibility` feature off, the web, iOS)". The module header lists only UIA, NSAccessibility, AT-SPI and TalkBack (`mod.rs:1-5`); the `accessibility` feature pulls `accesskit_android/windows/macos/unix` only (`crates/rune/Cargo.toml:116-120`). The README section lists the same set (`crates/rune/README.md` "Accessibility", ~line 4017). |
| Android | supported | `accesskit_android` (`Cargo.toml:236`), `a11y/android/`, `platform/android/a11y.rs`. Not read in depth. |
| Windows / Linux | supported | `a11y/windows.rs`, `a11y/unix.rs`. |

Behaviour that matters to us:

- **Free until asked.** Nothing is built until an assistive client attaches (`mod.rs:1-5`, `AccessibilityLink::activate` / `Activation::request_initial_tree`, `mod.rs:92-100`). The tree is then rebuilt from the last frame on each turn that changed something and diffed (README ~4025-4028). This fits the "draw no frames at rest" criterion.
- **Thread model.** Adapter handlers only queue what they heard and wake the host (`mod.rs:71-122`). The host thread builds and sends the tree. On iOS, `accesskit_ios` requires every call on the main thread (docs.rs `Adapter`), which is the thread our host already runs Rune on in the spike, so this lines up.
- **Rune's own accessibility surface.** Roles including `paragraph`, `heading`, `article`, `document`, `region`, `main`, `img`, `text` (`a11y/roles.rs:127-200`); `label`, `description`, `role_description`, `live_region`, `a11y_hidden`, `position_in_set` etc. (README ~4033-4055); `Tx::announce` (`mod.rs:46-77`); custom actions (`El::a11y_action`, shown on the VoiceOver Actions rotor on macOS, `el/a11y.rs:786`); `on_a11y_action` for delegated actions (`el/a11y.rs:751`).
- **Test hooks.** `Runtime::accessibility_tree`, `accessibility_json`, `accessibility_action` (`runtime/api.rs:818-836`) let us assert our page's tree headlessly, which suits the golden-image testing in ADR-0001.

### 2.1 The iOS adapter that exists upstream

`accesskit_ios` 0.2.2 (<https://docs.rs/accesskit_ios>, <https://crates.io/crates/accesskit_ios>):

- Two forms. `Adapter` needs us to own a `UIView` subclass and forward `isAccessibilityElement`, `accessibilityElements` and `accessibilityHitTest:`. `SubclassingAdapter` swizzles those onto an existing view. Either way: call `update_if_active(...)` on each tree change and `raise()` the returned events; call `view_did_appear()` once. All on the main thread.
- Deps: `accesskit ^0.25.2`, `accesskit_consumer ^0.39.2`, `objc2 ^0.5.1`, `objc2-ui-kit ^0.2.0`. Rune pins `accesskit = "0.25.2"` (`crates/rune/Cargo.toml:130`), so the tree types match. Whether `objc2 0.5` unifies with the `objc2` version in Rune's workspace is **unchecked**; the spike's Cargo.lock is the place to look.
- What it maps (`accesskit_ios-0.2.2/src/node.rs`): label, hint, value, frame (`accessibilityFrame`, converted from AccessKit pixel bounds via `contentScaleFactor`, `node.rs:273-286`, `util.rs`), language (`accessibilityLanguage`), traits (`node.rs:130-142`: button, link, image, static text, header, adjustable, search field, selected, not-enabled), container types (`node.rs:167-187`: list, data table, landmark for article/main/region/navigation, semantic group), `accessibilityActivate`, increment/decrement, `accessibilityScroll:`, live-region announcements and layout/screen-changed notifications (`event.rs:33-142,190-258`).
- What it does **not** do: no text-range or text-selection API (nothing about text runs in `node.rs`, no `UITextInput`/reading-content), no `UIAccessibilityTraitCausesPageTurn`, no custom actions (`accessibilityCustomActions` is absent; `CustomAction` only counts as "has an action", `node.rs:109`), no `accessibilityPerformMagicTap` or `accessibilityPerformEscape`, no rotors. The issue tracking the adapter is still open (<https://github.com/AccessKit/accesskit/issues/565>).

---

## 3. Can a custom-drawn element publish text nodes, ranges and bounds?

There are two different questions: what Rune can do for text it lays out itself, and what it does for our rasterized page.

### 3.1 Rune-laid-out text (not our case, but the reference behaviour)

For selectable text and text fields Rune publishes one `Role::TextRun` per visual line with per-character lengths, positions, widths and word starts, bounds in window points, previous/next-on-line links, and a `TextSelection` (`a11y/text.rs:84-118`; `a11y/text/runs.rs`). Inline links become `Role::Link` children with bounds, URL and `Click` (`text.rs:121-160`); named inline icons become `Role::Image`. `accesskit_macos` answers `accessibilityNumberOfCharacters`, `accessibilitySelectedTextRange`, `accessibilityStringForRange:`, line-for-index and range-for-line, and `setAccessibilitySelectedTextRange:` for nodes that support text ranges (`vendor/accesskit_macos/src/node.rs:872-1011,1133-1223`). So **on macOS, text Rune lays out itself gets full VoiceOver text navigation**.

Limits: text runs are only built for text under 64 KiB (`RUN_MAX_BYTES`, `text.rs:68`; longer fields fall back to the vendored adapters answering from the value on Windows/macOS, `text.rs:73-77`), and the AT-SPI adapter panics on non-run selection ends, so Linux gets no selection there (`text.rs:73-77`).

### 3.2 Our page: `Pixels` + `positioned_text`

| Capability | Status | Evidence |
|---|---|---|
| `Pixels` element as an image node | partial | An image needs `.label(...)`/`role("img")` to be useful (`roles.rs:170`); nothing derives a description from pixels. Our page text lives elsewhere, so this node should be hidden or a plain container. |
| `positioned_text` text nodes (`TextRun`s with character bounds) | **missing** | `lay_out_text_inner` returns early for positioned text and sets `text_layout = None` (`runtime/commit/relayout.rs:505-509`). `a11y_lines` needs `n.text_layout` and returns `None` without it (`a11y/text.rs:287-291`). So `a11y_text_nodes` takes no TextRun branch (`text.rs:90-91`). What is published is the node's whole text as a single `Label` value/label (`a11y/node.rs:282-286`, `spoken_text` at `text.rs:15-36`), with the element's rect as bounds. |
| The positioned-a11y machinery | **dead code in `rune`** | `rune-text` has `PositionedText::a11y_lines()` yielding ≤255-char `PositionedA11yChunk`s with line index, byte range, rect and per-char geometry (`crates/rune-text/src/positioned.rs:18-19,94-113,643-775`), documented as "consumed by `crates/rune`'s accessibility tree". A grep of `crates/rune/src` finds no caller. The module header even promises "accessible text layers" (`positioned.rs:1-3`). Wiring it up is a Rune-side change. |
| Selection in the tree | missing for positioned text | `a11y_selection` is for editable fields (`text.rs:315-327`). `SetTextSelection` is handled for text fields and caret-browsing nodes only (`a11y/actions.rs:195-210`); caret browsing resolves through `a11y_lines`, which is `None` for positioned text. Visual selection (drag) is unaffected: that path exists (`runtime/selection/positioned.rs`). |
| Bounds | supported for any keyed element | Element rects become node bounds (`text.rs:104-107` for runs, same idea for elements). Position our own nodes with `.absolute(x, y)` + `.size(w, h)` like the spike does for the page layers (`spike/book-view/src/lib.rs` ~135-146). Bounds during a page-turn animation: **unverified**; the walk applies a `shift` (`text.rs:105`) but I did not check that it follows spring transforms. |
| Links | supported | An `El` with `role("link")`, a label and `on_press` yields a link node with `Click`. Rune's own text-link nodes (`text.rs:121-160`) need Rune-laid-out text, so for book links we publish our own link nodes at the link rects from `Page`. |

**Consequence.** If we change nothing, VoiceOver sees an unlabelled raster plus one blob of text per page: it could read the page, but with no line/word/character navigation, no headings, no links, and no correct focus rectangle.

### 3.3 Workaround without a fork: publish our own nodes from `Page`

`ook-layout`'s `Page` already holds what the tree needs (ADR-0001, GLOSSARY: positioned glyph runs, a rect per char, plain text, segments mapped to anchors). Per page, in `ook-ui`:

1. Mark the `Pixels` layer and the `positioned_text` layer `a11y_hidden` (selection and copy keep working; hiding only removes them from the AT tree).
2. Add one invisible keyed element per **block** (paragraph, heading, list item, image) with `.role("paragraph" | "heading" | "img" | "text")`, `.label(block text)` (or `.a11y_value`), `.level(n)` for headings, absolutely positioned at the block's rect on the page. Block segmentation already exists for anchors.
3. Add `role("link")` elements with `on_press` for internal links and footnote refs, positioned at the link rects.
4. Alt text on images from the EPUB. Hyphenated/justified lines don't matter: we speak the source text, not drawn lines.
5. Wrap the page in `role("document")` or `"article"` with a label (chapter title) so it is a landmark container (macOS `AXDocumentArticle`, `node.rs:297`; iOS landmark container type, `accesskit_ios node.rs:177-184`).

What this gives, by platform:

- **macOS**: headings reach the rotor as `AXHeading` with level (Rune's vendored patch, `Cargo.toml:172-176`; `accesskit_macos node.rs:165-167,406`). Links reach the Links rotor as `NSAccessibilityLinkRole` (`node.rs:85`). VO reads each block as static text. Character/word navigation **inside** a block: unverified; the block's value is a plain string with no text-range support (`supports_text_ranges` is for `TextRun`-bearing nodes). If VO's per-character navigation matters on macOS we would need per-line `TextRun`s (see Gap B).
- **iOS**: VoiceOver's own Word/Character/Line rotors work from an element's label, so they should work for block labels without any text-range API. Headings: `UIAccessibilityTraitHeader` (`node.rs:138`); links: link trait (`node.rs:135`), which feed the Headings and Links rotors. Landmarks/containers appear via container type. **Unverified on device.**
- **Cost**: one node per block, not per line or per character; a page is perhaps 5-30 nodes. Only built when a screen reader is attached.

---

## 4. What VoiceOver features need from us

### 4.1 Page reading and touch exploration

- Each block is an element with a correct frame; VoiceOver focuses it by swipe or by touch (`accessibilityHitTest:` goes to the adapter, `accesskit_ios` `Adapter::hit_test`). iOS coordinates are converted from AccessKit pixel bounds (`util.rs:from_cg_point/to_cg_rect`), so we get hit testing for free **if** block bounds are right.
- Only the **current page** is in the tree. Neighbouring pages kept mounted for the turn animation must be `a11y_hidden`, otherwise VoiceOver will walk into them and read off-screen text. Rune's own docs: "virtual lists expose their mounted rows only" (README ~4062).
- On a turn, announce the new page: `Tx::announce` (live region, `mod.rs:46-77`) and, on iOS, a screen-changed or layout-changed notification (the adapter raises layout-changed on tree changes, `event.rs:190-203`). Page "n of m" is derived (GLOSSARY: page numbers are derived), so speak it as the page container's `description` or as the announcement text.

### 4.2 Rotor navigation

- **Headings / links / landmarks**: covered by roles above (macOS `AXHeading`, iOS header trait). Both adapters map them without a Rune change.
- **Chapters (a "Chapters" or table-of-contents rotor)**: not available through AccessKit on either platform. macOS custom rotors (`NSAccessibilityCustomRotor`) and iOS `accessibilityCustomRotors` are absent from both adapters (no matches in `accesskit_macos/src/node.rs` or `accesskit_ios/src`). Substitute: ToC lives in the app UI as an accessible list, plus a custom action on the page ("Next chapter" / "Previous chapter"), which macOS exposes on the Actions rotor today (`Cargo.toml:178-179`) and iOS does not yet (no `accessibilityCustomActions`).
- **Search results / highlights**: same: normal accessible list items in UI.

### 4.3 "Read all" continuing across page turns

How the platform works (Apple API contract; **not tested here**):

- iOS: with read-all running, VoiceOver proceeds through elements in order. When the last element on screen has `UIAccessibilityTraitCausesPageTurn`, VoiceOver calls `accessibilityScroll:` with `.next` and keeps reading from the first element of the new content, then expects `UIAccessibilityPageScrolledNotification` with the page description. This is how Books-style readers do it.
- macOS: VO+A reads on from the VO cursor; reaching the end of the container does not turn pages by itself. Apple documents no page-turn trait for NSAccessibility. A reader has to move the VO cursor itself: turn the page, then post focus/layout-changed to the first node.

What Rune and AccessKit provide for this:

| Need | iOS | macOS |
|---|---|---|
| Trait or marker on the last element of the page | **missing**. `accesskit_ios` `traits()` (`node.rs:130-157`) has no `CausesPageTurn` and no AccessKit property maps to it. | n/a |
| `accessibilityScroll:` reaching our page turn | `accesskit_ios` converts `.next`/`.previous` to `Action::ScrollLeft/Right` (`node.rs:359-392`) **only if the target node advertises that action** (`supports_action`, `node.rs:375`). Rune advertises scroll actions only for nodes with a Rune scroll viewport (`a11y/actions.rs:105-109,215-224`). Our page strip is a custom pager, not a scroll viewport, so as drawn today this returns NO. Delegation through an ancestor's `on_a11y_action` (`actions.rs:233`, `el/a11y.rs:751`) would catch a scroll action, but the node still has to advertise it first. | no counterpart |
| Move VoiceOver's focus to the first node of the new page | Focus move events exist: `accesskit_ios` raises layout-changed pointing at the focused node (`event.rs:107-143,190-203`) and v0.2.2 fixed "don't move focus when VoiceOver moves to an element" (changelog). Requesting focus on the first block (`Action::Focus`, Rune `Tx` focus) then publishing the update should do it. Unverified. | `accesskit_macos` `update_view_focus_state` and focus events (`macos.rs:41-43`); element focus follows AccessKit's tree focus. Unverified for VO cursor. |
| Page description after a turn | `UIAccessibilityPageScrolledNotification` is not raised by the adapter; `announce` is. | `Tx::announce` (live region). |

The honest summary: **the tree-side pieces exist; the page-turn glue does not**. Options, cheapest first:

1. **Patch `accesskit_ios` (and offer it upstream)**: add a way for a node to carry `CausesPageTurn` (for example from `Role::Pager`/a custom flag) and raise the page-scrolled notification on a scroll action. Small, local to one crate we do not have to fork wholesale; AccessKit takes contributions, Rune does not (README: "We don't take pull requests"). Rune's own root `Cargo.toml` has the precedent of carrying AccessKit patches (`:151-188`).
2. **Make the page strip advertise scroll to AccessKit** by building the page strip on a Rune horizontal `scroll` viewport with snapping. That puts it on the supported `ScrollLeft/Right` path with no Rune change, but it constrains the page-turn design from #12 (live drag, springs). Needs checking against that design.
3. **Host-native elements on iOS** for the book area only: our Swift host owns a small `UIAccessibilityContainer` of `UIAccessibilityElement`s built from `Page`, sets `CausesPageTurn`, implements `accessibilityScroll:` and posts notifications itself, while `accesskit_ios` handles the chrome. Works today with no AccessKit change, but it splits the a11y tree in two and duplicates focus bookkeeping.
4. **macOS**: synthesize the continuation. On a "read-all" boundary, add a sentinel node after the last block (label "Next page") whose focus or press triggers the turn, then focus the first block of the new page. Needs a hands-on spike to see how VO+A treats it.

---

## 5. Gaps and whether each needs a Rune fork

| # | Gap | Needs a Rune fork? | Where it gets closed |
|---|---|---|---|
| A | `positioned_text` publishes only one label: no runs, bounds or selection (section 3.2) | **No** for paragraph-level a11y: publish our own block nodes (section 3.3). **Yes** only if we want per-line text runs and VoiceOver text ranges for our raster text: wire `PositionedText::a11y_lines` into `a11y_text_nodes` and relax `lay_out_text_inner`'s positioned early-return. That is a Rune change we cannot upstream (no PRs). | Ours, with a Rune issue as a nudge. |
| B | Per-character / per-line text ranges on macOS for our text | Same as A: only a Rune change gives `TextRun`s for positioned text. Faking it with Rune-laid-out invisible `text()` would break because its line breaks differ from our justified, hyphenated layout and its bounds would not match the drawn glyphs. | Defer; measure how much VoiceOver users miss at paragraph granularity first. |
| C | No iOS adapter in Rune (`a11y/mod.rs:248-251`) | **No**: `AccessibilityLink` is public (`lib.rs:63`); `link.service(rt, name)` gives a `TreeUpdate`; `accesskit_ios::Adapter` or `SubclassingAdapter` on our host's `UIView` consumes it. Rune's `LayerHost::runtime_mut()` is what the spike's C ABI already exposes. We must run `service` on each frame the host wakes. | Ours (host, ~a few hundred lines). **Unverified**: that `service` can be driven from the embed host without Rune's internal wake, and that `objc2` versions unify. |
| D | `accesskit_ios` has no text ranges, custom actions, rotors, page-turn trait, magic tap | **No Rune fork**; AccessKit-side change | Upstream to AccessKit, with a local `[patch]` meanwhile. |
| E | Page-turn glue for read-all (section 4.3) | **No Rune fork**, if option 1 or 3 is taken. Option 2 constrains #12. | Ours + AccessKit. |
| F | Rotor for chapters (custom rotors) | No Rune fork; absent from AccessKit on both platforms | Use custom action (macOS) or UI list; defer. |
| G | AT-SPI selection panics on non-`TextRun` selection ends (Linux) (`text.rs:73-77`) | No; irrelevant to paragraph nodes | Later platform. |
| H | Touch selection handles on iOS (from earlier audit) | Not accessibility | Already ours per #7. |

None of the accessibility gaps **requires** a Rune fork if we accept paragraph-level text on macOS. The one item that would is per-line text ranges for our raster text (A/B), and that is optional polish.

---

## 6. Recommendation and follow-ups

**Keep Rune.** Accessibility does not fail the "no fork" criterion from #6. Reading and navigation at block granularity are achievable on macOS and iOS with Rune as is, plus our own nodes and our own iOS adapter wiring.

Decisions to record:

- **Do not rely on `positioned_text` for accessibility.** It is selection and copy only. `ook-ui` publishes its own per-block nodes from `Page` and marks both raster layers `a11y_hidden`.
- **iOS host wires `accesskit_ios`** to `rune::AccessibilityLink`. Add this to the iOS shell's scope.
- **Page turns must be an accessibility concept from the start** (current page only in the tree, announce, focus first block), and #12's design should not make the page strip unrepresentable as a scrollable/pager node.

Follow-ups, in order (feed #22):

1. **Hands-on VoiceOver spike on the existing prototype** (macOS and iOS sim/device): publish block nodes, then verify: reading, headings/links rotors, character/word navigation inside a block, element frames during and after a turn.
2. **Read-all spike**: iOS with option 1 (`CausesPageTurn` patch) vs option 3; macOS with the sentinel. This decides whether the `accesskit_ios` patch is needed.
3. **Upstream to AccessKit**: page-turn trait/notification and iOS custom actions. If AccessKit declines, carry the patch.
4. Optional, later: file a Rune issue (it only takes issues) asking to wire `PositionedText::a11y_lines` into the tree, so positioned text gets TextRuns.

## 7. Evidence index

Rune (`e9233e3`):

- `crates/rune/src/a11y/mod.rs:1-5,46-77,92-122,248-251` (adapters, announce, iOS `None`)
- `crates/rune/src/a11y/macos.rs:15-43`
- `crates/rune/src/a11y/text.rs:15-36,68-77,84-160,287-327`
- `crates/rune/src/a11y/node.rs:282-286`
- `crates/rune/src/a11y/actions.rs:105-109,195-233`
- `crates/rune/src/a11y/roles.rs:127-200`
- `crates/rune/src/runtime/commit/relayout.rs:505-509`
- `crates/rune/src/el/a11y.rs:725-775`
- `crates/rune/src/runtime/api.rs:818-836`
- `crates/rune/src/lib.rs:63` (`AccessibilityLink`)
- `crates/rune/Cargo.toml:116-130,200,236`; root `Cargo.toml:150-188` (vendored AccessKit patches)
- `crates/rune-text/src/positioned.rs:1-3,18-19,94-113,643-775`
- `crates/rune/README.md` "Accessibility" (~4017-4075)
- `vendor/accesskit_macos/src/node.rs:81-93,165-167,297,406,872-1011,1133-1223`

AccessKit:

- `accesskit_ios` 0.2.2 source: `src/node.rs:102-187,273-286,296-392`, `src/event.rs`, `src/filters.rs`, `src/util.rs`; changelog (0.2.2: "Don't move focus when VoiceOver moves to an element")
- <https://docs.rs/accesskit_ios/latest/accesskit_ios/struct.Adapter.html> (setup steps, main-thread rule)
- <https://crates.io/crates/accesskit_ios> (versions, deps)
- <https://github.com/AccessKit/accesskit/issues/565> (iOS adapter tracking issue)

Apple (from memory of the API contract, not re-fetched here): `UIAccessibilityTraitCausesPageTurn`, `accessibilityScroll:`, `UIAccessibilityPageScrolledNotification`, `accessibilityCustomRotors`.
