//! The folio's button and the floating scrubber (#359 §4, #362): a tap or click on the folio shows
//! a scrubber floating over the bottom of the page, on glass, and nothing is laid out again for
//! it. Dragging its thumb, or a tap or click on its track, picks a page; the release jumps there
//! (`Book::jump_to_page`, a landing as a ToC entry's) and hides it. Before the book is counted the
//! track is its chapters, by their sizes, and a release goes to the chapter's start.
//!
//! **What hides it** (§4's table): the folio again; a release that jumps; Escape; a press anywhere
//! on the page outside it, which does nothing else (its scrim: an ADR-0005 outside dismissal); a
//! turn key, which then turns; opening the ToC, Aa or Ask AI; a resize, a rotation or a typography
//! change (a drag under way goes with it, with no jump); closing the book. While it's shown it's a
//! **surface** (ADR-0005 rule 1): it takes every press on its group, and a held edge tap is
//! dropped (`Scene::surface_holds_keys`).
//!
//! **A press on the group** (the user's answers on #362's review): a drag grabs the thumb within
//! [`GRAB`] of its centre (44 pt on a 24 pt look) and follows the pointer 1:1, keeping where it
//! was grabbed; a drag that starts on the track beside it brings the thumb under the pointer. A
//! tap (a press that never moves past [`TAP_SLOP`]) jumps to the point tapped, unless it's on the
//! thumb's visible disc: then nothing happens, and the scrubber stays.
//!
//! **Keys, focus and VoiceOver** (#363). Its pointer handling is ours, not Rune's headless
//! `Slider` (whose node is always focusable), so the slider's keyboard and accessibility node are
//! the group's content, keyed `scrubber-slider` ([`SLIDER_KEY`]): a Tab stop after the folio (the
//! group is built after it), `role="slider"` labelled "Go to page" with a value in words, and
//! Rune's `on_step` (←/→ a step; VoiceOver's increment and decrement, and its set value, which
//! Rune turns into steps from the range's step) with `on_step_limit` (Home/End) and
//! [`page_keys`] (Page Down and Up, ten). Only its focus ring is drawn round the thumb. A step is a
//! **jump that keeps it shown** ([`go_to_step`]), a page once counted and a chapter before. The
//! folio is a button, labelled with where you are and what it does, with its expanded state.
//! ⌥⌘G, Return or Space on the folio, and VoiceOver's activation open it with the focus on the
//! slider; a click or a tap leaves the focus where it was. The slider is left to right only:
//! nothing in Ook lays out right to left, and its thumb and fill are placed from the left.
//!
//! **The preview bubble** (#364, §5): while a drag is under way, on glass above the thumb, the page
//! and the chapter it would land on; hidden from accessibility (the slider's value text says it).

use ook_core::scrub::Landing;
use ook_core::{Spot, Theme};
use rune::{
    Align, Anim, Curve, Easing, El, GesturePhase, KeyEvent, TextStyle, Transition, Tx, WheelEvent, col, el, row, text,
};

use crate::book::Book;
use crate::theme::FOCUS_RING;
use crate::{State, pills, theme};

/// The scrubber: whether it's shown, and the pointer drag under way on it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scrubber {
    pub(crate) shown: bool,
    drag: Option<Drag>,
    /// The press under way on the group, from its `Down`.
    press: Option<Press>,
    /// A trackpad swipe went down on the scrim: it hides the scrubber once it ends, so none of
    /// its events reaches the page after it's gone (§4: "it hides the scrubber and doesn't
    /// turn").
    swiping: bool,
    /// The keys opened it (⌥⌘G, Return or Space on the folio, VoiceOver's activation): Escape puts
    /// the focus back on the folio, even after a press on the slider took it away.
    keyed: bool,
}

/// A drag on the group: where its thumb is, as a fraction of the track.
#[derive(Clone, Copy, Debug)]
struct Drag {
    value: f32,
}

/// A press on the group: where it went down along the group (in its points), how far from the
/// thumb's centre when that's a grab, whether it has moved past [`TAP_SLOP`], and the track it
/// started on.
#[derive(Clone, Copy, Debug)]
struct Press {
    start: f32,
    grab: Option<f32>,
    moved: bool,
    by_chapter: bool,
}

impl Scrubber {
    /// Whether a drag is under way on the group.
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// The group's height: the hit height, and the track and thumb's (§4).
pub(crate) const GROUP_HEIGHT: f32 = 44.0;
/// How far the group's bottom edge sits above the text's bottom edge (decision 3).
pub(crate) const GROUP_RISE: f32 = 4.0;
/// The group's share of the page's width, and its cap, as the top chrome's group (§4).
const GROUP_SHARE: f32 = 0.94;
const GROUP_MAX: f32 = 1050.0;
/// The track's thickness, and its inset from each end of the group: the thumb's centre travels
/// from one end of it to the other, and the thumb takes a press 44 pt wide (half the group's
/// height either side of its centre, Rune's grab rule) on a 24 pt look.
const TRACK: f32 = 4.0;
const TRACK_INSET: f32 = GROUP_HEIGHT / 2.0;
/// The thumb: an accent disc with a paper rim (§4).
pub(crate) const THUMB: f32 = 24.0;
/// How far from the thumb's centre a drag grabs it: half the group's height (a 44 pt target).
const GRAB: f32 = GROUP_HEIGHT / 2.0;
/// How far a press moves along the track before it's a drag, not a tap: Rune's mouse slop.
const TAP_SLOP: f32 = 4.0;
const THUMB_RIM: f32 = 2.0;
/// The preview bubble (§5): at most [`BUBBLE_MAX`] wide, [`BUBBLE_GAP`] above the group, radius
/// [`BUBBLE_RADIUS`], padded 10 × 14. Its width is fixed (the group's, if that's narrower) so it
/// neither jitters as the digits change nor needs its text measured to be centred and clamped; its
/// height is its two lines' ([`BUBBLE_LINE1`], [`BUBBLE_LINE2`]) and the padding.
const BUBBLE_MAX: f32 = 280.0;
const BUBBLE_GAP: f32 = 8.0;
const BUBBLE_RADIUS: f32 = 14.0;
const BUBBLE_PAD_Y: f32 = 10.0;
const BUBBLE_PAD_X: f32 = 14.0;
const BUBBLE_LINE1: f32 = 20.0;
const BUBBLE_LINE2: f32 = 16.0;
const BUBBLE_HEIGHT: f32 = 2.0 * BUBBLE_PAD_Y + BUBBLE_LINE1 + BUBBLE_LINE2;

/// The bubble's rect in the page's points: centred on `thumb_x` (the thumb's centre, in the page's
/// points), held within the group's ends `[group_x, group_x + group_w]`, [`BUBBLE_GAP`] above the
/// group's top `group_y` (and never above the page's top).
pub(crate) fn bubble_rect(thumb_x: f32, [group_x, group_y, group_w, _]: [f32; 4]) -> [f32; 4] {
    let w = BUBBLE_MAX.min(group_w);
    let x = (thumb_x - w / 2.0).clamp(group_x, (group_x + group_w - w).max(group_x));
    [x, (group_y - BUBBLE_GAP - BUBBLE_HEIGHT).max(0.0), w, BUBBLE_HEIGHT]
}

/// The show and hide: a fade with a 6 pt rise, each within 200 ms (§4).
const RISE: f32 = 6.0;
const SHOW_SECONDS: f32 = 0.18;
const HIDE_SECONDS: f32 = 0.15;
/// The folio button's room either side of its text, and how far it reaches into the bottom safe
/// area below the page, where there is one (§4).
const FOLIO_PAD: f32 = 12.0;
const FOLIO_REACH: f32 = 20.0;
/// The folio's text sits this far below the button's top, the text's bottom edge: where it sat
/// before it was a button (`PAGE_GUTTER - LABEL_RISE`).
const FOLIO_TEXT_TOP: f32 = ook_layout::PAGE_GUTTER - crate::LABEL_RISE;

/// The `book-scrubber-drag` snap scene: shown, its thumb dragged to `value` of the track, on the
/// chapters' track (nothing is counted in a snap).
pub(crate) fn drag_scene(s: &mut State, value: f32) {
    s.scrubber = Scrubber {
        shown: true,
        drag: Some(Drag { value }),
        // A drag under way with nothing to measure from: `start` and `grab` only place later moves,
        // and a scene has none.
        press: Some(Press {
            start: 0.0,
            grab: None,
            moved: true,
            by_chapter: true,
        }),
        swiping: false,
        keyed: false,
    };
}

/// The folio button's key: where Escape's focus comes back to.
pub(crate) const FOLIO_KEY: &str = "folio";
/// The slider's key (the group's content, which holds the focus): where ⌥⌘G and the folio's
/// keyboard press put the focus.
pub(crate) const SLIDER_KEY: &str = "scrubber-slider";

/// The folio button's press: shows the scrubber, or hides it, with its fade. A press with no
/// pointer (Return or Space on the focused folio, VoiceOver's activation) that shows it moves the
/// focus to the slider, as ⌥⌘G does (§4, §6); a click or a tap leaves the focus where it was, with
/// no ring (#351).
fn toggle(s: &mut State, tx: &mut Tx) {
    if s.scrubber.shown {
        hide(s);
    } else if s.book.is_some() {
        s.scrubber = Scrubber {
            shown: true,
            ..Scrubber::default()
        };
        if tx.press_point().is_none() {
            s.scrubber.keyed = true;
            tx.focus(SLIDER_KEY, tx.focus_visible());
        }
    }
    fade(s, tx);
}

/// ⌥⌘G (#359 decision 2, Preview's "Go to Page…"): not ⌘G, which stays Find Next.
pub(crate) fn is_go_to_page(ev: &KeyEvent) -> bool {
    ev.is_command('g') && ev.mods.alt && !ev.mods.shift && !ev.mods.ctrl
}

/// Shows the scrubber, if it isn't, with the focus on its thumb and its ring: the keys moved the
/// focus (#351).
pub(crate) fn open_focused(s: &mut State, tx: &mut Tx) {
    if s.book.is_none() {
        return;
    }
    if !s.scrubber.shown {
        s.scrubber = Scrubber {
            shown: true,
            ..Scrubber::default()
        };
    }
    s.scrubber.keyed = true;
    fade(s, tx);
    tx.focus(SLIDER_KEY, true);
}

/// Escape (§4): hides it. If the keys opened it, the focus goes to the folio, ringed as the keys
/// had it (a press on the slider since, which drops the focus and the ring, leaves none: #351).
/// Not mid-drag: that's the pointer's, and Rune cancels it.
pub(crate) fn escape(s: &mut State, tx: &mut Tx) -> bool {
    if !s.scrubber.shown || s.scrubber.dragging() {
        return false;
    }
    if s.scrubber.keyed {
        tx.focus(FOLIO_KEY, tx.focus_visible());
    }
    hide(s);
    fade(s, tx);
    true
}

/// Where the slider is, in steps, and how many it has: the page of the book once it's counted, the
/// chapter before. `None` with no page on screen.
fn steps(book: &Book) -> Option<(usize, usize)> {
    let spot = book.spot()?;
    match (book.book_page(), book.page_counts_on_screen()) {
        (Some(page), Some(_)) => Some((page.number - 1, page.total.saturating_sub(1))),
        _ => Some((spot.spine_index, book.spine_len().saturating_sub(1))),
    }
}

/// Goes to step `n` of the slider (clamped): a jump with no slide that keeps the scrubber shown,
/// so the keys, VoiceOver's increment and decrement and its set value can go on (§4). Announced as
/// a turn is (`announce_turn`), but never as an assistive turn that moves VoiceOver's focus to the
/// page: it stays on the slider.
fn go_to_step(s: &mut State, n: usize, tx: &mut Tx) {
    let Some(book) = &mut s.book else { return };
    let (Some(from), Some((_, last))) = (book.spot(), steps(book)) else {
        return;
    };
    let n = n.min(last);
    // Counted, step `n` is the book's page `n + 1`: the spine item and page it falls in.
    let page = book.page_counts_on_screen().and_then(|counts| {
        let mut left = n;
        counts.iter().enumerate().find_map(|(spine_index, &count)| {
            let count = count as usize;
            if left < count {
                return Some(Spot {
                    spine_index,
                    page: left,
                });
            }
            left -= count;
            None
        })
    });
    match page {
        Some(spot) if spot != from => book.jump_to_page(spot.spine_index, spot.page),
        Some(_) => return,
        None if n != from.spine_index => book.jump(n, None),
        None => return,
    }
    s.gesture.page_moved();
    s.turned.get_or_insert(crate::Turned {
        from,
        assistive: false,
        jumped: false,
    });
    tx.instant();
}

/// Page Down and Page Up on the slider (§4): ten on and ten back, as they turn pages.
fn page_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = &ev.mods;
    if m.shift || m.cmd || m.alt || m.ctrl {
        return false;
    }
    let delta = match ev.key {
        rune::Key::PageDown => 10,
        rune::Key::PageUp => -10,
        _ => return false,
    };
    step_by(s, delta, tx);
    true
}

/// A step of `delta` steps (±1, ±10) from where the slider is.
fn step_by(s: &mut State, delta: i32, tx: &mut Tx) {
    let Some((here, _)) = s.book.as_ref().and_then(steps) else {
        return;
    };
    go_to_step(s, here.saturating_add_signed(delta as isize), tx);
}

/// A show or a hide that plays the glass's fade and rise (§4), even from a drag's release or a
/// wheel, which Rune applies at once otherwise; at once under Reduce Motion. (A turn key's hide
/// and a release's are in their frame, at once: §4's table.)
pub(crate) fn fade(s: &State, tx: &mut Tx) {
    if s.reduced_motion.get() {
        tx.instant();
    } else {
        tx.animated();
    }
}

/// Hides the scrubber, and lets go of a drag under way on it with no jump. True when it was shown.
pub(crate) fn hide(s: &mut State) -> bool {
    std::mem::take(&mut s.scrubber).shown
}

/// The group's width on a page `width` wide.
pub(crate) fn group_width(width: f32) -> f32 {
    (width * GROUP_SHARE).min(GROUP_MAX)
}

/// The group's rect in the page's points, on a page `width` × `height`: centred, its bottom edge
/// [`GROUP_RISE`] above the text's bottom edge (the bottom gutter's top).
pub(crate) fn group_rect(width: f32, height: f32) -> [f32; 4] {
    let w = group_width(width);
    let bottom = height - ook_layout::PAGE_GUTTER - GROUP_RISE;
    [(width - w) / 2.0, bottom - GROUP_HEIGHT, w, GROUP_HEIGHT]
}

/// The folio button's height: the bottom gutter, and up to [`FOLIO_REACH`] of the safe area's
/// `bottom` inset below the page: 44 pt on the iPhone either way up, 24 on the Mac.
pub(crate) fn folio_height(bottom: f32) -> f32 {
    ook_layout::PAGE_GUTTER + bottom.clamp(0.0, FOLIO_REACH)
}

/// The folio, a button (§4): its text centred in the page's bottom gutter, its hit area the
/// text's width and [`FOLIO_PAD`] either side, from the text's bottom edge down through the gutter
/// and [`folio_height`] into the safe area. `[x, y, width]` is the page's left, its top and its
/// width in window points, `height` its height. Hover and press washes; in semibold accent ink
/// while the scrubber is shown.
pub(crate) fn folio_el(
    s: &State,
    words: String,
    name: String,
    [x, y, width, height]: [f32; 4],
    bottom: f32,
    theme: Theme,
) -> El {
    let open = s.scrubber.shown;
    let h = folio_height(bottom);
    let label = text(words)
        .key("page-label")
        // The button's label says it, with the action.
        .a11y_hidden()
        // Quiet, 13 pt, in tabular figures (#318 §5): its width holds as it counts.
        .font(TextStyle::new(13.0, if open { 600.0 } else { 400.0 }))
        .font_features([(*b"tnum", 1)])
        .color(if open {
            theme::accent_ink(theme)
        } else {
            theme::folio(theme)
        })
        .align(Align::Center);
    let button = row()
        .key(FOLIO_KEY)
        // A button with where you are and what it does, open or closed (#359 §6). A Tab stop on
        // the Mac, after the page's Next page; Return and Space press it.
        .role("button")
        .label(name)
        .expanded(open)
        .focusable(true)
        // A click or a tap leaves the focus where it was, so Space still turns the page after it
        // (§4); only Tab, or VoiceOver, puts it here.
        .keyboard_focus_only()
        .press_on_return()
        .h_full()
        .px(FOLIO_PAD)
        .pt(FOLIO_TEXT_TOP)
        .items_start()
        .radius(FOLIO_PAD)
        .on_press(toggle)
        .on_layout_tx(|s: &mut State, rect, _| s.folio_rect = rect)
        .child(label);
    row()
        .absolute(x, y + height - ook_layout::PAGE_GUTTER)
        .size(width, h)
        .justify_center()
        .child(pills::washed(button, theme))
}

/// The scrubber over the page on screen (`current`, a page `width` × `height`), in the page's
/// points: the scrim that takes every press beside it, and the glass group with the track and the
/// thumb, then the bubble while a drag is under way, which the caller puts after the folio in the
/// tree (Tab goes the folio, then the slider) in a frame as big as the page ([`in_page`]). Nothing
/// while it's hidden.
pub(crate) fn scrubber_els(
    s: &State,
    book: &Book,
    current: Spot,
    [width, height]: [f32; 2],
    reduced: bool,
) -> Option<(El, Vec<El>)> {
    if !s.scrubber.shown {
        return None;
    }
    let theme = s.theme();
    let r = theme::roles(theme);
    let rest = book
        .track(false)
        .fraction(current, book.pages().len())
        .unwrap_or_default();
    let value = s.scrubber.drag.map_or(rest, |d| d.value);
    let [gx, gy, gw, gh] = group_rect(width, height);
    let travel = (gw - 2.0 * TRACK_INSET).max(0.0);
    let x = TRACK_INSET + value * travel;
    let line_y = (gh - TRACK) / 2.0;
    let track = el()
        .key("scrubber-track")
        // Drawn parts of the slider, which is the one node (#363).
        .a11y_hidden()
        .absolute(TRACK_INSET, line_y)
        .size(travel, TRACK)
        .radius(TRACK / 2.0)
        // A hairline on glass, picked against the glass, not the paper (Night's glass is lighter
        // than its paper); under Increase Contrast the opaque separator, 3:1 on the opaque glass.
        .fill(r.rule);
    let fill = el()
        .key("scrubber-fill")
        // Drawn parts of the slider, which is the one node (#363).
        .a11y_hidden()
        .absolute(TRACK_INSET, line_y)
        .size(value * travel, TRACK)
        .radius(TRACK / 2.0)
        .fill(r.accent)
        // 1:1 with the pointer even in the commit that fades the bubble in ([`on_press`]).
        .frame_motion(Anim::INSTANT);
    let [near, far] = r.glass.clear.shadows;
    let thumb = el()
        .key("scrubber-thumb")
        // Drawn parts of the slider, which is the one node (#363).
        .a11y_hidden()
        .absolute(x - THUMB / 2.0, (gh - THUMB) / 2.0)
        .size(THUMB, THUMB)
        .radius(THUMB / 2.0)
        .fill(r.accent)
        .border(THUMB_RIM, r.paper)
        .box_shadow(near)
        .box_shadow(far)
        // 1:1 with the pointer, never on a spring, even in the commit that fades the bubble in.
        .frame_motion(Anim::INSTANT)
        // The slider's focus ring is drawn round the thumb (#363, #351): 2 pt, 3 pt out, only
        // once the keys moved the focus; the slider itself draws none.
        .focus_ring_for(SLIDER_KEY, FOCUS_RING.width, FOCUS_RING.offset, r.focus);
    // The slider (#363): the group's content, which already takes the press, is the Tab stop after
    // the folio (no press focuses it), `role="slider"` labelled "Go to page", its range in steps
    // and its value in words. The keys and VoiceOver's increment, decrement and set value are
    // Rune's, through `on_step`; Left and Right are Rune's slider keys.
    let (here, last) = steps(book).unwrap_or_default();
    let words = ook_core::scrubber_words(
        book.book_page(),
        book.toc_chapter(),
        current.spine_index,
        book.spine_len(),
    );
    let content = el()
        .key(SLIDER_KEY)
        .role("slider")
        .label("Go to page")
        .range_value(here as f64, 0.0, last as f64)
        .range_step(1.0)
        .a11y_value(words)
        .keyboard_focus_only()
        // Page Down is forward and Page Up back here, as they turn pages: Rune's slider keys
        // (NSSlider's) raise it with Page Up. Ten pages, or chapters before the count.
        .on_key_preview(page_keys)
        .on_step(|s: &mut State, delta, tx: &mut Tx| step_by(s, delta, tx))
        .on_step_limit(|s: &mut State, to_end, tx: &mut Tx| go_to_step(s, if to_end { usize::MAX } else { 0 }, tx))
        .size(gw, gh)
        .child(track)
        .child(fill)
        .child(thumb)
        .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| on_press(s, d, rest, travel, tx));
    let group = theme::glass(
        el().key("scrubber")
            .role("none")
            .absolute(gx, gy)
            .size(gw, gh)
            .radius(gh / 2.0),
        theme,
        theme::Layer::Popover,
        theme::Backdrop::Changing,
        reduced,
    )
    // A fade with a 6 pt rise (§4); at once under Reduce Motion, where every show and hide is
    // `instant` ([`fade`]). On the glass itself: an ancestor's fade would sample the blur from its
    // own layer (#333). Timed, within §4's 200 ms: the kit's overlay spring takes about 350 ms.
    .transition(Transition::offset(0.0, RISE).combined(Transition::opacity()))
    .transition_motion(
        Curve::tween(SHOW_SECONDS, Easing::ENTER),
        Curve::tween(HIDE_SECONDS, Easing::EXIT),
    )
    // A wheel or a trackpad swipe over it does nothing (§4): it goes on to the page, whose arbiter
    // turns nothing under a surface (ADR-0005 rule 6).
    .child(content);
    // Every press on the page beside the group only hides it: no turn, no link, no selection
    // (decision 1, ADR-0005's outside dismissal). It's over the page's text and links, so they never
    // hear the press. Its drag's release is every press's end, by mouse or finger: a click, a tap,
    // a swipe and a long press alike (Rune gives the press to the element with the drag handler).
    let scrim = el()
        .key("scrubber-scrim")
        .role("none")
        .absolute(0.0, 0.0)
        .size(width, height)
        .on_drag(|s: &mut State, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Up {
                hide(s);
                fade(s, tx);
            }
        })
        .on_wheel(scrim_wheel);
    let mut over = vec![group];
    if let Some(drag) = s.scrubber.drag {
        let by_chapter = s.scrubber.press.is_some_and(|p| p.by_chapter);
        let thumb_x = gx + TRACK_INSET + drag.value * travel;
        let rect = bubble_rect(thumb_x, [gx, gy, gw, gh]);
        over.extend(bubble_el(s, book, drag.value, by_chapter, rect, reduced));
    }
    Some((scrim, over))
}

/// The preview bubble (§5) for the thumb at `value`, at `rect`: popover glass with a real blur
/// (it sits over the page's text), and the page and the chapter in two lines. Hidden from
/// accessibility: the slider's value text says it. It fades in as the drag starts (at once under
/// Reduce Motion: [`on_press`] decides), follows the thumb 1:1, and goes at once with the drag's end.
fn bubble_el(
    s: &State,
    book: &Book,
    value: f32,
    by_chapter: bool,
    [x, y, w, h]: [f32; 4],
    reduced: bool,
) -> Option<El> {
    let [first, second] = book.preview(value, by_chapter)?;
    let theme = s.theme();
    let r = theme::roles(theme);
    let line1 = text(first)
        .key("scrubber-bubble-page")
        .font(TextStyle::new(15.0, 600.0))
        .font_features([(*b"tnum", 1)])
        .color(r.ink)
        .h(BUBBLE_LINE1)
        .truncate()
        .align(Align::Center);
    let line2 = text(second)
        .key("scrubber-bubble-chapter")
        .font(TextStyle::new(13.0, 400.0))
        .color(r.quiet_on_glass)
        .h(BUBBLE_LINE2)
        .truncate()
        .align(Align::Center);
    let bubble = theme::glass(
        col()
            .key("scrubber-bubble")
            .role("none")
            // Its two lines with it: the slider's value text says the same.
            .a11y_hidden()
            .absolute(x, y)
            .size(w, h)
            .px(BUBBLE_PAD_X)
            .py(BUBBLE_PAD_Y)
            .radius(BUBBLE_RADIUS),
        theme,
        theme::Layer::Popover,
        theme::Backdrop::Changing,
        reduced,
    )
    // Only its opacity moves, on its entrance: it's mounted in the commit that fades it in, and
    // every later move is `instant`, so it follows the thumb with no spring. Its exit is at once:
    // the release or the cancel that ends it is an `instant` commit.
    .transition(Transition::opacity())
    .transition_motion(
        Curve::tween(SHOW_SECONDS, Easing::ENTER),
        Curve::tween(HIDE_SECONDS, Easing::EXIT),
    )
    .child(line1)
    .child(line2);
    Some(bubble)
}

/// A frame the page's size and place in the window, holding the scrubber's group and its bubble
/// while shown: they're in the page's points, and placed after the folio, outside the page's own
/// element, so Tab goes the folio, then the slider (the bubble is hidden from accessibility and
/// never focused). Always there, so the glass's show is its own fade (a frame earlier than one in
/// a frame that mounts with it).
pub(crate) fn in_page(over: Vec<El>, [x, y, width, height]: [f32; 4]) -> El {
    el().absolute(x, y).size(width, height).children(over)
}

/// A wheel or trackpad over the page while the scrubber is shown (§4): it hides it and turns
/// nothing. A trackpad swipe is swallowed whole and hides it as it ends, so none of its events
/// reaches the page; a mouse wheel's roll hides it at once.
fn scrim_wheel(s: &mut State, ev: WheelEvent, tx: &mut Tx) -> bool {
    // The arbiter hears it under the surface: a plain wheel's roll is spent there, so its tail
    // turns nothing once the scrubber has gone (ADR-0005 rule 6).
    crate::wheel_under_surface(s, &ev, tx);
    match ev.phase {
        _ if ev.momentum => {}
        GesturePhase::Began => s.scrubber.swiping = true,
        GesturePhase::Moved if s.scrubber.swiping => {}
        GesturePhase::Moved | GesturePhase::Ended => {
            hide(s);
            fade(s, tx);
            return true;
        }
    }
    tx.live_only();
    true
}

/// The fraction of the track under `x`, in the group's points, on a track `travel` long.
fn fraction_at(x: f32, travel: f32) -> f32 {
    if travel <= 0.0 {
        return 0.0;
    }
    ((x - TRACK_INSET) / travel).clamp(0.0, 1.0)
}

/// A press on the group, its thumb at `rest` (a fraction of the track) when it went down: a
/// drag previews and its release jumps; a tap jumps to where it tapped, or does nothing on the
/// thumb's disc. Escape or a lost pointer cancels a drag: the thumb goes back, and it stays shown.
fn on_press(s: &mut State, d: &mut rune::Drag, rest: f32, travel: f32, tx: &mut Tx) {
    // A press the scrubber outlived (a resize hid it under the finger) moves and lands nothing.
    if !s.scrubber.shown {
        return;
    }
    let Some(book) = &s.book else { return };
    match d.phase {
        rune::Phase::Down => {
            let off = d.start_x - (TRACK_INSET + rest * travel);
            // A press on the thumb's disc starts a drag at once, and its bubble shows from the
            // press on (§4, §5). A press beside it may be a tap, which jumps with none: it waits
            // for the slop.
            if off.abs() <= THUMB / 2.0 {
                s.scrubber.drag = Some(Drag { value: rest });
                fade(s, tx);
            }
            s.scrubber.press = Some(Press {
                start: d.start_x,
                grab: (off.abs() <= GRAB).then_some(off),
                moved: false,
                // The track a drag keeps: the one it started on (a count that lands mid-drag
                // waits for the release).
                by_chapter: book.page_counts_on_screen().is_none(),
            });
        }
        rune::Phase::Move => {
            let Some(press) = &mut s.scrubber.press else { return };
            if !press.moved && (d.x - press.start).abs() < TAP_SLOP {
                return;
            }
            press.moved = true;
            let value = fraction_at(d.x - press.grab.unwrap_or(0.0), travel);
            // The bubble fades in with the drag's first move (the thumb, the fill and the bubble
            // don't spring: `frame_motion`); later moves are at once, and leave that fade running.
            if s.scrubber.drag.replace(Drag { value }).is_none() {
                fade(s, tx);
            } else {
                tx.instant();
            }
        }
        rune::Phase::Up => {
            let Some(press) = s.scrubber.press.take() else { return };
            s.scrubber.drag = None;
            if d.cancelled() {
                tx.instant();
                return;
            }
            let value = match (press.moved, press.grab) {
                (true, grab) => fraction_at(d.x - grab.unwrap_or(0.0), travel),
                // A tap on the thumb's disc: nothing, and the scrubber stays; its bubble goes at once.
                (false, Some(off)) if off.abs() <= THUMB / 2.0 => {
                    tx.instant();
                    return;
                }
                (false, _) => fraction_at(press.start, travel),
            };
            release(s, value, press.by_chapter);
            tx.instant();
        }
    }
}

/// A release at `value`: one jump there, landing as a ToC jump does, and the scrubber hides in the
/// same frame (§4). No jump onto the page on screen, nor, before the count, onto the start of the
/// chapter already on screen: a release in its own stretch keeps the place.
fn release(s: &mut State, value: f32, by_chapter: bool) {
    hide(s);
    let Some(book) = &mut s.book else { return };
    let Some(current) = book.spot() else { return };
    match book.track(by_chapter).landing(value) {
        Some(Landing::Page(spot)) if spot != current => book.jump_to_page(spot.spine_index, spot.page),
        Some(Landing::Chapter(spine_index)) if spine_index != current.spine_index => book.jump(spine_index, None),
        _ => return,
    }
    // The page under Rune's double-press run changed, as after any jump.
    s.gesture.page_moved();
}
