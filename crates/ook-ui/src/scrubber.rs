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
//! Keys, focus and VoiceOver are #363's: the folio button and the slider are no Tab stop here (a
//! press never focuses the slider either), and the folio keeps out of the accessibility tree.
//! The bubble is #364's.

use ook_core::scrub::Landing;
use ook_core::{Spot, Theme};
use rune::{Align, Curve, Easing, El, GesturePhase, TextStyle, Transition, Tx, WheelEvent, el, row, text};

use crate::book::Book;
use crate::{State, pills, theme};

/// The scrubber: whether it's shown, and the pointer drag under way on it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scrubber {
    pub(crate) shown: bool,
    drag: Option<Drag>,
    /// A trackpad swipe went down on the scrim: it hides the scrubber once it ends, so none of
    /// its events reaches the page after it's gone (§4: "it hides the scrubber and doesn't
    /// turn").
    swiping: bool,
}

/// A pointer drag on the slider: where its thumb is, as a fraction of the track, and the track it
/// started on (§4: a count that lands mid-drag waits for the release).
#[derive(Clone, Copy, Debug)]
struct Drag {
    value: f32,
    by_chapter: bool,
}

impl Scrubber {
    /// Whether a pointer drag is under way on the slider.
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
const THUMB_RIM: f32 = 2.0;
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

/// The folio button's press: shows the scrubber, or hides it, with its fade.
fn toggle(s: &mut State, tx: &mut Tx) {
    if s.scrubber.shown {
        hide(s);
    } else if s.book.is_some() {
        s.scrubber = Scrubber {
            shown: true,
            ..Scrubber::default()
        };
    }
    fade(s, tx);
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
pub(crate) fn folio_el(s: &State, words: String, [x, y, width, height]: [f32; 4], bottom: f32, theme: Theme) -> El {
    let open = s.scrubber.shown;
    let h = folio_height(bottom);
    let label = text(words)
        .key("page-label")
        // The page's document label says it already (the button's own is #363's).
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
        .key("folio")
        .a11y_hidden()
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
/// points: the scrim that takes every press beside it, then the glass group with the track and
/// the thumb. Nothing while it's hidden.
pub(crate) fn scrubber_els(s: &State, book: &Book, current: Spot, [width, height]: [f32; 2], reduced: bool) -> Vec<El> {
    if !s.scrubber.shown {
        return Vec::new();
    }
    let theme = s.theme();
    let r = theme::roles(theme);
    let by_chapter = s.scrubber.drag.map(|d| d.by_chapter);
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
        .absolute(TRACK_INSET, line_y)
        .size(travel, TRACK)
        .radius(TRACK / 2.0)
        .fill(r.separator);
    let fill = el()
        .key("scrubber-fill")
        .absolute(TRACK_INSET, line_y)
        .size(value * travel, TRACK)
        .radius(TRACK / 2.0)
        .fill(r.accent);
    let [near, far] = r.glass.clear.shadows;
    let thumb = el()
        .key("scrubber-thumb")
        .absolute(x - THUMB / 2.0, (gh - THUMB) / 2.0)
        .size(THUMB, THUMB)
        .radius(THUMB / 2.0)
        .fill(r.accent)
        .border(THUMB_RIM, r.paper)
        .box_shadow(near)
        .box_shadow(far);
    let content = el().size(gw, gh).child(track).child(fill).child(thumb);
    let slider = rune_kit::headless::Slider::new("scrubber-slider", value)
        .range(0.0..=1.0)
        .knob_size(2.0 * TRACK_INSET)
        .label("Go to page")
        .content(content)
        .on_change_tx(move |s: &mut State, value, done, tx: &mut Tx| changed(s, value, done, by_chapter, tx))
        .on_cancel_tx(|s: &mut State, tx: &mut Tx| {
            // Escape or a lost pointer mid-drag (§4): the thumb goes back, and the scrubber stays.
            s.scrubber.drag = None;
            tx.instant();
        })
        .build()
        // A press never focuses it: the keys and the focus are #363's.
        .keyboard_focus_only();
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
    .child(slider);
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
    vec![scrim, group]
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

/// The slider's value changed: a drag moving (`done` false), or let go (`done`). `by_chapter` is
/// the track the drag under way started on, as the view that built this handler saw it.
fn changed(s: &mut State, value: f32, done: bool, by_chapter: Option<bool>, tx: &mut Tx) {
    // A drag the scrubber outlived (a resize hid it under the finger) moves and lands nothing.
    if !s.scrubber.shown {
        return;
    }
    let Some(book) = &s.book else { return };
    // The track a drag keeps: the one it started on.
    let by_chapter = by_chapter.unwrap_or(book.page_counts_on_screen().is_none());
    if !done {
        s.scrubber.drag = Some(Drag { value, by_chapter });
        return;
    }
    let dragged = s.scrubber.drag.take().is_some();
    release(s, value, by_chapter, dragged);
    tx.instant();
}

/// The slider let go at `value`: one jump there, landing as a ToC jump does, and the scrubber
/// hides in the same frame (§4). A press on the thumb that never moved it jumps nowhere.
fn release(s: &mut State, value: f32, by_chapter: bool, dragged: bool) {
    hide(s);
    let Some(book) = &mut s.book else { return };
    let Some(current) = book.spot() else { return };
    if !dragged {
        return;
    }
    match book.track(by_chapter).landing(value) {
        Some(Landing::Page(spot)) if spot != current => book.jump_to_page(spot.spine_index, spot.page),
        Some(Landing::Chapter(spine_index)) => book.jump(spine_index, None),
        _ => return,
    }
    // The page under Rune's double-press run changed, as after any jump.
    s.gesture.page_moved();
}
