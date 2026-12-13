---
status: accepted
---

# One gesture arbiter decides what page input means; Rune recognises the raw input

> **Accepted by the user.** The agent drafted it with approval delegated; the user reviewed and accepted it.

Input that lands on the book view overlaps. A press that moves the window also counts as a page click (#78). A mouse drag that starts in an edge zone and travels 40 pt over the margin still turns the page, because Rune counts any release over the element as a press. On the phone, a swipe should turn the page, but a drag that extends a selection looks like one. Taps in the edge zones turn, a centre tap toggles the **chrome**, presses on the chrome bar must do nothing, and the ToC popover takes keys and taps. Each of these has so far been settled where it happened to come up: a `toc_open` check in `on_key`, an empty `on_background_press` on the bar, a probe for #78.

We decided to split the work in two. **Rune recognises the raw input: the platform's own gestures and the thresholds that come with them. One Rune-free module in `ook-ui`, the gesture arbiter, decides what a pointer sequence on the page means to the reader.** Every input on the page goes through the arbiter: pointer, wheel and turn keys. It returns one verdict, such as turn, toggle the chrome, follow a link, clear the selection, move the strip, or nothing. Built in #79. The rules below are the arbiter's whole contract, and later slices add rows to them rather than adding handlers. This is the "Rune-free turn module … Rune handlers only translate" of #12, widened from turns to every page gesture.

## What Rune gives, and what we build

Read at the pinned rev `2e4cf2c`:

| Rune already does (we use it, never rebuild it) | We build (the arbiter) |
|---|---|
| The touch state machine (`runtime/input/touch_machine.rs`): an 8 pt touch slop, then tap, drag, pan, window drag or a 0.5 s long press. A long press on selectable text selects. | What a tap means at a point: link, clearing the selection, edge zone, centre. Their order. |
| Mouse click semantics: `on_press` runs on release over the element. Double-click counting (`Drag::clicks`, 4 pt). Mouse drag selection in a `selection_group`, from the margin too (#47). | Mouse travel: a press that travels past the 4 pt mouse slop isn't a tap. Rune still calls it a press (probe: a 40 pt drag in the margin turned). |
| Hit-testing. A surface over the page takes the presses on it (`on_background_press`, the popover's scrim, modals). Key routing (focus, `key_layer`, `on_key_preview`). | Whether a turn key turns, given what's open (the ToC). |
| `.window_drag()` regions, the native macOS titlebar band (`set_native_titlebar_band`), and `on_edge_drag`, `claims_drag_axis` and `touch_drag_axis`. iOS selection handles and the edit menu (RuneView, ADR-0004). | Cancelling a sequence when the window moved during it (#78), or when Rune cancelled it. |
| `Drag` phases with `cancelled()`, and `rune_motion` velocity and springs. | The swipe commit rule (40 pt or a flick, mostly horizontal, not reversing), the rubber band, the selection veto, wheel accumulation, the double-tap deferral (#12, #19). |

The one gap we know of: `Runtime::window_moved` is `pub(crate)`, so a headless test can't move the window during a press. Until Rune exposes it, the window-move rule is unit-tested through the arbiter and checked by hand.

## How one pointer sequence is classified

A **pointer sequence** is one primary pointer, the mouse button or the first finger, from press to release or cancel. Further fingers are Rune's business: nothing pinches the page. Only a sequence that starts on the page reaches the arbiter.

```
press ──► pending
  │  released within slop, before the long press ─────► TAP  (rule 4)
  │  past slop, touch, mostly horizontal, no selection ► SWIPE: moves the strip, release commits or cancels (slice 5)
  │  past slop, touch, mostly vertical ────────────────► nothing
  │  past slop, mouse ─────────────────────────────────► nothing (Rune's selection drag has it)
  │  held 0.5 s still, touch (Rune's long press) ──────► SELECTION: the rest of the sequence is the selection's
  └─ cancelled, or the window moved ───────────────────► nothing
```

Slop is Rune's numbers, named once in the arbiter: 8 pt for touch, 4 pt for the mouse (`DRAG_THRESHOLD` on macOS). The long-press time is Rune's 0.5 s. Rune decides the long press, and the arbiter only hears that it happened. A double tap is two presses within Rune's double-press interval and its multi-tap slop (slice 9, corrected by #217: see the #217 addendum; the 300 ms and 4 pt first written here were never Rune's).

**Who wins, highest first:**

1. **A surface over the page takes every press on it.** That means the chrome bar, the ToC popover and its scrim, the selection handles and edit menu, the reading-settings panel, the chat sheet. Rune's hit-testing enforces this, so the arbiter never hears such a sequence. A surface that holds the keyboard (the ToC) also takes the turn keys. An empty part of a surface still takes presses: a near miss of a chrome button never turns the page.
2. **A cancelled sequence means nothing.** That covers a touch the system took, Escape, focus loss, a surface appearing mid-press, and the window moving between press and release. It never becomes a tap or a turn.
3. **Selection beats page gestures.** A long press, a mouse drag past the slop, and from slice 9 a double tap or double click all belong to selection. Once a sequence is a selection, it never becomes a swipe or a tap. Dragging a handle to the edge never turns the page.
4. **A tap goes to the first that applies:** (a) an existing selection, which the tap clears; (b) a **link region**, which it follows; (c) an **edge zone**, which turns the page that way; (d) the centre, which toggles the chrome (nothing since #198: see the #198 addendum). Rule (a) above (b) follows #17 and slice 7's `tap_on_link_with_selection_clears_selection`, which supersede #12's order of link first. From slice 9 an edge-zone tap waits for Rune's double-press window in case it becomes a double tap (#217 addendum).
5. **A swipe beats a tap and a link.** A horizontal drag past the slop is a turn drag even if it started on a link (#17). While a selection exists, a swipe does nothing (#12).
6. **Wheel and trackpad (macOS)** follow #12: phased swipes drag the strip, momentum is ignored, a plain wheel accumulates to 40 pt with 160 ms of quiet before the next turn, and vertical deltas do nothing. **Turn keys** turn unless a surface holds the keyboard. Shift+arrows stay with the caret.

## Where it lives

`crates/ook-ui/src/gesture.rs`, which doesn't import `rune`. Its interface is one method. The names below are a sketch, and the final ones are fog:

```rust
impl Arbiter {
    /// One input, what the page looks like now, and what the reader asked for.
    pub fn step(&mut self, input: Input, scene: &Scene) -> Verdict;
}
// Input:   Down { at, t, pointer: Mouse | Touch } · Move { at, t } · Up { at, t } · Cancel
//          · LongPress · WindowMoved · Wheel { dx, dy, phase, t } · TurnKey(±1) · Tick { t }
// Scene:   the page rect, edge-zone share, whether a selection exists, whether a surface holds
//          the keyboard, book start/end, and the link region at a point (slice 7)
// Verdict: Nothing · Turn(±n) · ToggleChrome · ClearSelection · FollowLink(href)
//          · Strip { offset } · Settle { to, velocity } · WakeAt(t)
```

The Rune handlers on the page only translate. Each turns a Rune callback into an `Input`, builds the `Scene` from `State`, and applies the `Verdict`, using the existing `Book::turn` and `jump` and the `chrome_shown` state. Surfaces keep their own handlers, because rule 1 is Rune's hit-testing, not the arbiter.

Which Rune callbacks feed `Down`, `Move` and `Up` is the first task of the ticket that builds the arbiter. The likely source is the page's `on_drag` phases, with `Drag::cancelled` giving `Cancel` and `claims_drag_axis(true)` letting the strip take over a touch press that began on a text layer. Today's selection tests must stay green (`edge_drag_selects_and_keys_still_turn`, `drag_from_margin_selects_from_nearest_text`). If Rune can't hand the page the whole sequence without taking mouse selection away from the text, the adapter feeds Rune's own tap verdict (`on_background_press` with `press_point` and the recorded press point) as one `Down`/`Up` pair, and the gap goes upstream as a Rune issue (ADR-0004: never fork).

## Per platform

- **macOS:** mouse (a tap is a click; a drag selects and never swipes), trackpad and wheel (slice 5), turn keys, and the window's move band. Moving the window is the platform's gesture, decided above the page. #78 lands first as a narrow check that cancels the page click if the window moved. The band stays the native titlebar drag and does not become a Rune `.window_drag()` surface (the user decided, #80): the page keeps the whole window, and the window-moved cancel is the rule.
- **iOS:** touch only. Tap, swipe (slice 5), long-press selection and handle drags (Rune and RuneView), and double tap (slice 9). The chat sheet's swipe to close (slice 11) belongs to the sheet, a surface. There's no window move.
- **Both:** the tap order, the chrome, the ToC, and link regions (slice 7).

## Testing

- **The rules, as units.** Each rule is a test that sends `step` a sequence and checks the verdict, named after the rule (`tap_after_mouse_travel_is_nothing`, `window_moved_cancels_tap`, `selection_clears_before_link`, `long_press_never_swipes`). These replace hand-reasoning about overlaps.
- **The wiring, headless.** At `app(services)`, input goes in the way the platform sends it: a mouse as `pointer_down`/`move`/`up`, a finger as `touch`, a trackpad as phased wheel events, the native band as `set_native_titlebar_band`, and keys as `KeyEvent`. Tests assert what the reader notices: the page shown, the chrome, `copy_request`, `shell_request`, the titlebar action. Each overlap rule gets one headless test. Time comes from Rune's virtual clock (the long press, the double-tap wait), per CODING_STANDARDS.md.
- **By hand.** Moving the window, real trackpad momentum, and RuneView's native handles stay in the slice walks.

## Considered options

- **Our own gesture arena over raw events** (Flutter's arena; UIKit recognizers with require-to-fail): capture every pointer event on the page and run competing recognizers ourselves. Rejected. It duplicates Rune's touch machine, its long press, and its mouse and native-handle selection, and two machines would disagree at the edges (0.5 s, 8 pt). We'd lose RuneView's native selection on iOS, which ADR-0004 says we use. We borrow the vocabulary instead: slop, pending, a single winner, cancel.
- **Per-handler fixes** (today): each Rune handler checks the state it knows about. Rejected. Every new gesture means auditing every handler, and #78 and the margin-drag turn are what that produces.
- **Rune recognisers only, with no arbiter:** map each meaning onto a Rune primitive (`on_edge_drag`, `on_double_press`, `window_drag`). Rejected as the whole answer. Rune's primitives don't know about link regions, edge zones, the selection veto or the turn commit rule. The arbiter uses them where they fit.

## Consequences

- Slices 5, 7, 9 and 11 add rows to the arbiter and tests to its table. They don't add new page handlers. The slice-5 "turn module" from #12 is this module.
- A new surface over the page needs nothing in the arbiter. It just has to take its own presses.
- Slop and timing numbers follow Rune's. If Rune changes them, the arbiter's named constants change in the same bump.
- Window movement is tested headlessly through Rune's public `Runtime::set_window_origin` (rune#4078, since #114): the window-move test goes through the stage's `on_screen_layout` wiring. AppKit's event order, where a drag loop's move reports can arrive after the release, is covered only by a by-hand title-bar drag.

## Addendum: slice 5 (#135, #136)

> **Approval delegated.** Written with #136 under the user's "yes" to the slice-5 check-ins; not a rewrite of the decision above.

- **Rule 5 and rule 6's rows are being built.** #136 adds the swipe commit rule (`gesture::commit`: 40 pt or a 300 pt/s flick, mostly horizontal, cancelled when the release moves back faster than 50 pt/s), which the finger swipe (#137) and the trackpad (#138) share; those tickets add the rows that call it.
- **`rune-motion` counts as Rune-free.** It's Rune's pure maths (`Spring`, `VelocityTracker`, `rubber_band`) with no runtime and no UI, so the arbiter and the slide's motion model (`slide.rs`) use it and still never import `rune`.
- **Inputs carry their time.** The strip's `Drag` and its release `Up` carry `t`, the event's own time from Rune's `Drag::time` (a finger's on its touch clock, `UITouch`'s on iOS; a mouse's on the window clock), and so does `Wheel` (`WheelEvent::time`, on the window clock; a script can set it). Only differences within one sequence are read: a swipe's release velocity and the wheel's quiet window. Headless inputs keep the times the test gives them, even batched into one frame (#146, rune#4545). `Down`, `Move` and a press's `Up` carry none: Rune gives a press no event time, and no rule reads one.
- **The selection field.** The swipe reads whether text is selected at `Down` (#137), for rule 5's veto only. Rule 4 (a), the tap that clears a selection, stays unfed until slice 9's double-tap deferral.
- **The strip moves on a `Live` offset, not through the arbiter.** A turn is still a `Turn` verdict, accepted at once; the slide that follows is the strip's own business (`strip.rs`). Its binding settles within half a device pixel of rest (`rest_within(0.5 / scale)`, position-only since rune#5483, #176). The model lands the strip at its own rest (`Strip::land` snaps the `Live` and moves `base` back to 0), no later than Rune's settle, so it lands in a frame Rune draws anyway, with no wake.

## Addendum: the finger swipe (#137)

> **Approval delegated.** Written with #137 under the user's "yes" to the slice-5 check-ins.

- **Which callbacks feed the swipe.** The page strip element takes `on_drag` with `claims_drag_axis(true)`: Rune gives it a finger that leaves the 8 pt slop mostly sideways, even one that went down on a text layer. Its moves are `Input::Drag`, its release `Up`, and its cancelled release `Cancel`. The sequence's `Down` stays the window-wide `on_any_press`, which is also where the swipe's selection veto is read (`Tx::text_selection`). Only a `Drag` starts a swipe, so a sequence that began on a surface (rule 1) never moves the strip, however its moves look on the stage.
- **A mouse drag stays a selection.** Rune never lets `claims_drag_axis` take a mouse press on selectable text, or one whose selection drag is active (a margin press, #47). Where it does claim (a page with no text), the arbiter ignores a mouse `Drag` (rule 3).
- **The selection veto is the arbiter's.** After a long press, Rune's menu and handles take the next press themselves. With no menu up (a selection made by caret browsing, a stray tap's, or one left after the menu is dismissed) Rune hands the finger to the strip, and rule 5's veto (`Tx::text_selection`, read at `Down`) is what stops it (`selection_without_menu_vetoes_swipe`).
- **The long press needs no `Input::LongPress`.** After Rune's long press the finger is in its touch machine's `Menu` mode, whose moves go nowhere, so the strip's drag never starts (`long_press_then_drag_selects_not_turns`).
- **Catching a slide.** `Scene::strip_offset` is the slide model's offset at the input's frame. A swipe moves the strip from there, by the finger's travel since it left the slop, so neither a catch nor leaving the slop jumps the page. `Verdict::Strip`'s offset is absolute, from the page on screen's rest.
- **The drag's reach.** `gesture::banded` rubber-bands a dragged offset past the book's ends and past one page either side anywhere (the drag form of #135's decision 4: the strip shows at most the neighbour it's sliding to). A release turns only where the strip can slide the turn without the one-page clamp: a finger that catches a page sliding in and pushes it on the same way finishes the turn it caught.
- **The trackpad and the wheel are rule 6's rows (#138).** `Input::Wheel` carries `dx`, `dy`, the phase (`Began`/`Moved`/`Ended`, or `Cancelled`: Rune's `Ended` with `WheelEvent::cancelled`, the system took the gesture), `momentum` and `t`. A phased swipe decides at its first 8 pt of travel, once, then moves the strip from there through `banded` (`Strip`, as a finger's does, from `Scene::strip_offset`) and on `Ended` gives `Settle` through the same release rule as a finger's; a `Cancelled` swipe springs back with no turn (rule 2, #146); its `momentum` events are nothing. A swipe whose `Ended` never came is released by the next `Began`. A plain wheel (a `Moved` with no `Began`) adds its sideways deltas to 40 pt for one turn, then needs 160 ms of quiet between events' `t`; no timer. The events' own times, headless and scripted too (#146). `Declined` is a wheel the page doesn't take (vertical, or a surface holding the keyboard), so the handler returns `false`.

## Addendum: slice 7, the link row (#181)

> **Approval delegated.** Written with #181 under the user's "yes" to the slice-7 check-ins.

- **Rune's link spans are the hit-testing.** Each block text layer gets one `Link` per link region piece in it (`Link::new(range, region index)`), so only the link's glyph boxes take a press, and a press off them is an edge or centre tap as before. The `Scene`'s "link region at a point" in the sketch above is gone: hit-testing is Rune's. Layers with links set `.focusable(false)` before `.link(…)` (links aren't Tab stops until slice 9: Space stays a turn key, and a press never focuses a layer, #84) and `.link_menu(false)` (a long press selects; there's no link menu, #17).
- **`Input::Link { region }` is the translation.** Rune calls `on_link` on the release of a click or tap that began and ended on the link, and cancels it past its own click slop (a mouse drag selects, rule 3) or when the strip claims the finger (a swipe turns, rule 5); a link press never also runs the page's `on_background_press`. The page's `on_link` only feeds the arbiter the region (its page's spot and index), for the primary button only: Rune calls it for a middle click too. The arbiter's link row (rule 4 (b)) answers `FollowLink(region)`, or nothing for a sequence that's no longer a tap (cancelled, the window moved, a swipe). The handler resolves the `href` against the page's spine item: a target in the spine is `Book::jump` (a landing, as a ToC entry's), anything else goes to `Tx::open_url`, which opens `http`, `https` and `mailto` and refuses the rest (logged). A bare `#` (a script's popup handle) is nothing, not a jump to the chapter's start. No back stack.
- **The link row's own read of the selection (rule 4 (a)).** A link tap whose sequence began with text selected clears it and doesn't follow (`ClearSelection`). It reads `Scene::text_selected` at `Down`, the field rule 5's veto reads; edge and centre taps keep rule 4 (a) unfed until slice 9. For a mouse, Rune has already cleared its selection when the page's `on_any_press` runs (the press starts a new one), so a mouse's `Down` also reads the selection last heard of through `on_selection_change` (`State::selection_heard`), which Rune reports after that frame's presses. That handler sits on the stage, not on each page: a page's key changes across chapters, and a page that unmounts holding the selection never reports it gone, which left every later mouse click on a link only "clearing" (#189's review, `click_on_link_follows_after_a_selection_left_with_its_chapter`). A finger's press clears nothing until it lifts, so `Tx::text_selection` is the read. In every case the tests drive, Rune clears the selection itself on that press, so the arbiter's `ClearSelection` is a backstop and what the row decides is that the link isn't followed.
- **Image links (#184) are ours to hit-test, the arbiter's to decide.** A link span needs text, so an image in a link is a bare element over the image's box (`role("link")`, labelled with its `alt`, the hand cursor) that takes the press through `on_background_press` (never a Tab stop or a press's focus, as text links aren't) and feeds the same `Input::Link`. Rune runs that press on any release over the element, so a mouse drag that comes back to let go on the image still reaches the row, which answers nothing for a sequence that's no longer a tap; a finger swipe from it is the strip's (`claims_drag_axis`). A long press on it has no text to select, so the element takes Rune's long press itself (an empty `on_long_press`), which makes Rune skip the press on the release: rule 3, a long press is never a tap (a mouse click held that long follows nothing either). The element sits among the page's text layers in document order, and the text layer after it starts below it, so no layer is over it. It has no pressed look: Rune has none for a bare element.
- **The pressed look.** `Link::pressed(LinkPaint::new().bg(ink at 12 %))` is set. At Rune `f178aae` it showed nowhere (no `LinkPaint` on a `positioned_text`, and `pressed` only on a hovered link, which a finger never is: anomalyco/rune#6463); fixed by rune PR #6470 and picked up by the slice-8 bump (#202, Rune `4007e61`). `pressed_link_shows_tint` (mouse) and `pressed_link_shows_tint_under_a_finger` pin it.

## Addendum: the chrome is always shown (#198)

> **Approval delegated.** Written with #198 under the user's "yes" to its check-ins; the user asked for the change after the slice-7 walk (#187).

- **Rule 4 (d) changes: a centre tap means nothing.** The chrome is no longer shown and hidden by a tap, absolutely positioned over the top of the page: it's a row at the top of the safe area (below the macOS titlebar band or the full-screen menu bar, as before), always shown, and the page sits below it. So the tap order is (a) clear a selection, (b) follow a link, (c) turn from an edge zone, (d) the centre: `Verdict::Nothing`. `Verdict::ToggleChrome` and the `chrome_shown` state are gone, and the sketch's verdict list above loses `ToggleChrome`. Rule 4 (a) still clears a selection wherever the tap lands (unfed for edge and centre taps until slice 9, as before; Rune clears a selection on a press itself).
- **The page no longer keeps the whole window.** The page's viewport, and so layout's page height, is the safe area less the band and the chrome; pages re-paginate to it, and stored reading positions (text anchors) land on the page holding them, as after any resize. Nothing of the page (text, images, folio, the neighbours sliding in the strip) is drawn under the chrome: the viewport clips. The "Per platform" note that "the page keeps the whole window" no longer holds: the band is above the chrome, off the page, so a press there never reaches the arbiter as a page press (rule 1's surfaces and the bare stage take it), and the window-moved cancel (rule 2) still covers a page press the window moved during.
- **Rule 1 keeps the chrome a surface.** It no longer overlaps the page, but it still takes every press between its controls (`on_background_press`), so a swipe or a near miss that starts on it never reaches the strip or the page.
- **Overlaps named.** Edge-zone taps, swipes, the wheel and trackpad, turn keys, links and drag selection are unchanged, decided by the rules they were. The ToC popover opens below the chrome as before, its list capped to the page's height less a gap above and below. The chrome comes before the page in the accessibility order and the Tab order (Close, ToC, then the page).

## Addendum: the reading settings panel (#203)

> **Approval delegated.** Written with #203 under the user's "yes" to the slice-8 check-ins (#201's decisions 1 and 2).

- **Two new inputs, no new arbiter row.** The chrome gains an "Aa" button (labelled "Reading settings", trailing, just before the ToC button) that opens the **reading settings panel**, a rune-kit popover below the chrome built as the ToC's is: the same outside-press scrim, our own Escape, a list that scrolls within the page's height. The panel is a **surface** (rule 1): Rune's hit-testing gives it every press on its area, and its scrim every press beside it, so the arbiter never hears them.
- **What it overlaps, and the rule that decides each:**
  - *Edge-zone taps, swipes, the wheel and the trackpad, and links, on the page beside or under the panel:* rule 1. The scrim takes the press, closes the panel, and nothing else happens: no turn, no selection, no link (`tap_outside_panel_closes_it_without_turning`, mouse and touch; `wheel_over_panel_does_not_turn`).
  - *The ToC popover:* never both. Opening either closes the other; by a pointer the other's scrim takes the press first, and a screen reader's press on the other's button (past the scrim) closes it in the handler (`panel_and_toc_are_never_open_together`).
  - *Turn keys:* while the panel is open they turn nothing, as while the ToC is open (rule 1). Its key layer keeps them, with or without focus in it. With its Theme listbox open, the listbox (a modal of its own, outside the panel's key layer) passes →, ←, PageDown and PageUp on to the window, and the scene's `surface_holds_keys`, which covers the panel, is what keeps them from turning (`turn_keys_do_nothing_while_the_panel_is_open`, #211's review).
  - *Escape and the Theme picker:* the picker is a rune-kit `Select`, whose listbox is a modal of its own over the panel. Escape, or a press outside both, closes the listbox first and the panel second (`escape_closes_listbox_then_panel`). A `Select` inside a `Popover` works at Rune `4007e61` (`select_inside_panel_opens_and_picks`): no Rune gap.
  - *A selection on the page:* the header is a surface, so pressing "Aa" doesn't reach rule 4 (a); the selection stays, as when the ToC opens.
  - *The window move band (macOS):* no overlap: the chrome and its popovers sit below it (#198).
- **Tab order:** Close, Reading settings, the ToC button, then the page.

## Addendum: the double tap and the edge tap's wait (#217)

> **Approval delegated.** Written with #217 (slice 9's tracer bullet) under the user's "yes" to the slice-9 check-ins and the provisional decisions on #216 (decisions 1–3, taken while the user was away; the walk, #224, signs them off).

- **The window is Rune's, not 300 ms.** Rune pairs two presses as a double press when the second comes within its double-click interval (`Runtime::double_click_interval`: `NSEvent.doubleClickInterval` on macOS, read as the window is made, 0.5 s by default; 0.5 s on iOS and headless) and its multi-tap slop, and its selectable text then selects the word. It counts by pointer, read at Rune `4007e61`: **a mouse** press to press, as each goes down, within 4 pt along each axis (`press_run::follows`; the selection's own count in `selection_down`); **a finger** lift to lift, as each tap lifts (`commit_touch_tap`), within 40 pt (`TOUCH_MULTI_TAP_SLOP`). The arbiter uses the same: `gesture::Held::doubled_by`, `TOUCH_MULTI_TAP_SLOP`, and the interval through `Scene::double_press`. Any other window both turns and selects (a second press inside Rune's window but outside ours) or loses a turn (the other way round). Rune gives the app no reader of the interval (`window/chrome/mac.rs`'s is crate-private), so the adapter passes Rune's default, `DOUBLE_PRESS` (0.5 s): a Rune gap, drafted on #217 for the user's OK (`Cx::double_click_interval`), pinned by the ignored `rune_gap_wait_follows_a_changed_double_click_interval`. A Mac with the setting changed is a by-hand check in #224's walk.
- **The held turn (rule 4 (c)).** A tap whose verdict is a turn is held: `Verdict::WakeAt(deadline)`, the deadline being the window's end from where Rune counts (a click's press, a tap's release, plus the interval). The adapter sets a keyed wake (`HELD_TAP`), never a frame: nothing draws while a tap waits. The view's `poll` sends `Input::Tick { t }` while a turn is held; at the deadline the turn fires as `Verdict::Turn`. A click held down past the window can't pair with another, so it turns at once.
- **Rune's run, not just the held tap (#226's review).** Rune counts *every* press on the page towards a double press, whatever it meant to the page: a centre tap, a tap that cleared a selection, the third of a run. So the arbiter keeps the run's last press (`gesture::Press`: a mouse's press, a finger's lift, with its time), and a tap that pairs with it is Rune's double press (rule 3): never a turn, never held. With text selected it still clears first (rule 4 (a)), so three quick taps end with nothing selected, and a fourth carries on the run without turning. Without this, a centre tap then an edge tap across the zone's line, or a tap that cleared a selection then a second, or four quick taps, both selected and turned. The run ends where Rune's does: a press off the page (the chrome, a surface: another element), and any turn or followed link (the page under the run changed, or a link took the press).
- **What drops it.** A second press that pairs with it, by Rune's count above: a double press is rule 3, a selection (Rune selects the word); its release means nothing. A mouse's second press decides at its `Down` (Rune's count is there), a finger's at its release; a finger's second tap that lands on a link and pairs is the double tap's too. A **surface** open as the arbiter next hears anything (`Scene::surface_holds_keys`: the ToC, the reading settings panel) drops it, and so does **closing the book** (the arbiter is replaced, as on open).
- **What fires it first.** `Verdict::Fire { turn, land }`: the adapter turns, then steps the same input again, which is then judged on its own. Sources: a mouse press on the page that doesn't pair (a click elsewhere, or late), a finger tap that doesn't pair (at its release, or late), a link tap that doesn't pair, a finger swipe starting (the `Drag` that leaves the slop sideways), a turn key, and a sideways, non-momentum wheel or trackpad event. A mouse press **off the page** (the chrome's Close, the ToC button) fires nothing: Rune can't pair it with a page press, and the surface's drop, Close's or the deadline decide (#226's review: Close would otherwise close the book a page on). A finger's press alone fires nothing: it can still be the second tap, or a swipe, or a long press. `land` is set for the swipe and the wheel: the fired turn lands at once (`Strip::land_next`), so the swipe drags the new page from its rest and its own release turns again, rather than catching the fired turn's slide and only finishing it (#135's one-page rule). Fast readers lose no turn: `swipe_during_wait_turns_twice`, `distant_taps_turn_twice`.
- **Where the arbiter's count can still differ from Rune's** (by hand, #224): Rune pairs presses only on the same element (a word, then the margin beside it), which the arbiter can't see; and it stamps a press with its own dispatch clock (`now_clock`, the wall clock on a host), while the arbiter reads the frame's (`Tx::clock`), so within about a frame of the window's end one may pair what the other doesn't. The drafted Rune issue's second ask (the press's click count from Rune) would remove both.
- **What doesn't wait.** A link tap follows at once (rule 4 (b) is above (c)); a centre tap means nothing at once; a tap with text selected clears it at once and never turns. Keys, the wheel and swipes never waited.
- **A window move doesn't drop it.** The held tap was whole before the window moved: rule 2 cancels the sequence under way, not a finished one (#216's overlap table; the ticket's line "the window moving drops it" was the other reading, and this is the decision taken).
- **The switch.** `gesture::EDGE_TAPS_WAIT` (decision 1 on #216). `false` is the fallback the walk may pick: edge taps turn at once, as before, and a double tap selects a word only in the page's centre (an edge double tap's first tap has turned the page; the second lands on another element, which Rune doesn't pair). Nothing else changes.
- **Rule 4 (a) fed.** `Scene::selection` (which also replaces #137's `text_selected`: one field) is the selection at a sequence's `Down`, for every tap, the link row and rule 5's veto: `Tx::text_selection` for a finger, `State::selection_heard` for a mouse, whose press Rune has already replaced the selection on (with a word on a double click, or whatever a move batched into the same frame drags out). A tap with text selected clears it and does nothing else, in an edge zone too, so the third of three quick taps clears the word the second selected (`three_quick_edge_taps_select_then_clear`).
- **A turn clears the selection** (decision 3): `turn` clears Rune's selection before the strip moves, whatever asked for the turn (a key, the wheel, a swipe, a held tap firing; later an assistive turn), so a selection never stays on a page that slid away.
- **Coming from slice 9's later tickets:** `Input::Activate { region }`, a link activated with no pointer sequence (VoiceOver, #218), and `Input::A11yTurn(±1)` from the page's turn actions and the accessibility-only turn buttons (#220), which fire a held turn first as a turn key does.
