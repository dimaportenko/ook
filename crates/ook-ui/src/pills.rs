//! The shared controls (#346, moved out of `library.rs`): the pills (a shape and the neutral,
//! primary and destructive looks on it), the round header tool, the hover and press washes, the
//! muted colour of a disabled control and the screen heading. The library, the chat, Settings and
//! the prompt template editor all build on them.

use ook_core::Theme;
use rune::{Color, El, Family, Icon, TextStyle, Tx, icon, row, text};

use crate::theme::{Backdrop, FOCUS_RING, Layer, glass, roles};

/// A screen's heading (#318 §3: 42/46 semibold in Literata, tracked −1.4; 34/38 and −1.1 on a
/// `compact` window): the library's and Settings'. Literata is registered by
/// [`register_heading_faces`] before the first layout.
pub(crate) fn screen_heading(words: &'static str, compact: bool, theme: Theme) -> El {
    let (size, line, tracking) = if compact {
        (34.0, 38.0, -1.1)
    } else {
        (42.0, 46.0, -1.4)
    };
    text(words)
        .role("heading")
        .level(1)
        .font(
            TextStyle::new(size, 600.0)
                .lh(line)
                .tracking(tracking)
                .family(Family::Named("Literata")),
        )
        .color(roles(theme).ink)
}

/// Registers the faces the heading is set in, Literata's (the default reading face), with Rune. The
/// app's `poll` calls it once, in the first frame and before that frame's layout, so the heading
/// is never drawn in a fallback face first. Rune's font collection is process-wide and keeps each
/// face once, so a second call costs nothing.
pub(crate) fn register_heading_faces(tx: &mut Tx) {
    for face in ook_layout::reading_faces(ook_core::FontFamily::Publisher).1 {
        tx.add_static_font(face);
    }
}

/// A pill's shape (#318 §3): 44 high with round ends, its padding (13 compact, else 19) and its
/// ring, 2 pt in the accent 3 pt out, on keyboard focus. The chat's Reset, Send and Stop are
/// pills (#325); the caller adds the fill, the label and the press.
pub(crate) fn pill(compact: bool, ring: Color) -> El {
    row()
        .h(PILL)
        .px(if compact { 13.0 } else { 19.0 })
        .radius(PILL / 2.0)
        .items_center()
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, ring)
}

/// A disabled control's opacity (#318 §3: "mute toward 50 %").
pub(crate) const DISABLED: f32 = 0.5;

/// The words on a pill: 15 pt medium, 14 compact (#318 §3), out of the a11y tree (the button
/// carries the name). Keyed `<key>-label`.
pub(crate) fn pill_label(key: &str, words: &'static str, compact: bool, color: Color) -> El {
    text(words)
        .key(format!("{key}-label"))
        .font(TextStyle::new(if compact { 14.0 } else { 15.0 }, 500.0))
        .color(color)
        .a11y_hidden()
}

/// A neutral pill on `shape` (a [`pill`]): glass's flat composite (it sits on paper or flat
/// glass), with the hover and press washes, and the delete dialog's Cancel's edge: one that holds
/// 3:1 against the glass or paper round it (#318 §2, "essential control boundaries"; the study's
/// white rim alone is about 1.1:1; decided for every neutral pill at once in #327). A `disabled`
/// one keeps its place, its words muted to half (#318 §3): the glass keeps its edge. The chat's
/// Reset and Stop, Settings' Reset to default and Use global.
pub(crate) fn neutral_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
    reduced: bool,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let ink = if disabled {
        Color { a: DISABLED, ..r.ink }
    } else {
        r.ink
    };
    let look = washed(
        glass(
            shape.child(pill_label(key, words, compact, ink)),
            theme,
            Layer::Control,
            Backdrop::Uniform,
            reduced,
        )
        .border(1.0, r.control_edge),
        theme,
    );
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// The primary action on `shape` (a [`pill`]): ink with paper lettering (#318 §3). Off, its fill
/// is muted halfway to the paper, opaque. The chat's Send, Settings' Save.
pub(crate) fn primary_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let fill = if disabled { muted(r.ink, r.paper) } else { r.ink };
    let look = shape
        .fill(fill)
        .hover(Color { a: 0.14, ..r.paper })
        .press(Color { a: 0.24, ..r.paper })
        .child(pill_label(key, words, compact, r.paper));
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// A destructive action on `shape` (a [`pill`]): `#C83930` with white, `#AD3029` under the
/// pointer and pressed (#318 §3). Off, its fill is muted halfway to the paper. Settings' Forget.
pub(crate) fn destructive_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let look = if disabled {
        shape.fill(muted(r.destructive, r.paper))
    } else {
        shape
            .fill(r.destructive)
            .hover_fill(r.destructive_pressed)
            .press_fill(r.destructive_pressed)
    };
    let look = look.child(pill_label(key, words, compact, r.on_destructive));
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// `color` muted halfway toward `toward` (#318 §3: a disabled control "mutes toward 50 %"),
/// opaque, mixed in sRGB as the role table's mixes are.
pub(crate) fn muted(color: Color, toward: Color) -> Color {
    use rune::color::{srgb_decode, srgb_encode};
    let m = |a: f32, b: f32| srgb_decode(srgb_encode(a) + (srgb_encode(b) - srgb_encode(a)) * DISABLED);
    Color {
        r: m(color.r, toward.r),
        g: m(color.g, toward.g),
        b: m(color.b, toward.b),
        a: 1.0,
    }
}

/// The header's hover and press washes over a tool's glass (#318 §3: 6 % and 12 % ink): they
/// tint what's under them, so the press doesn't move the hit box. The chat's glass controls take
/// them too.
pub(crate) fn washed(tool: El, theme: Theme) -> El {
    let r = roles(theme);
    tool.hover(Color { a: 0.06, ..r.ink }).press(Color { a: 0.12, ..r.ink })
}

/// A tool's glyph: the plus and the gear (#318 §3: line glyphs of about 21).
pub(crate) const TOOL_GLYPH: f32 = 21.0;
/// The pills' height, and their ends' radius: half of it, so the ends are round (#318 §3).
pub(crate) const PILL: f32 = 44.0;

/// A header tool as a 44 pt circle of flat glass holding `glyph` (the gear). The press goes on
/// the button built around it.
pub(crate) fn round_tool(theme: Theme, reduced: bool, glyph: &'static Icon) -> El {
    let r = roles(theme);
    let look = row()
        .size(PILL, PILL)
        .radius(PILL / 2.0)
        .center()
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
        .child(icon(glyph, TOOL_GLYPH).color(r.ink).a11y_hidden());
    washed(glass(look, theme, Layer::Control, Backdrop::Uniform, reduced), theme)
}
