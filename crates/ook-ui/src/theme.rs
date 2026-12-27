//! The colours every screen is drawn in, all from the theme (#203, GLOSSARY **Theme**): the
//! paper, the ink and the accent are ook-core's, and every other colour is a role derived from
//! them once per theme ([`Roles`], slice 13's role table, #318 §2), so each theme gets its own.
//! The UI kit (rune-kit's components) is built from the same three ([`kit`]): `State` holds the
//! one for the theme the screens are drawn in, built once per change, not once per view run
//! (`Kit::from_palette_focus` does colour maths).
//!
//! **Glass** (GLOSSARY) marks controls; paper carries content. [`glass`] draws it: a backdrop
//! blur only where the content under it changes (decision 5 on #318: the ToC, Aa and the
//! listboxes, the delete dialog, the chat's controls), the flat composite of the same tint, rim
//! and shadows elsewhere, and an opaque fill with a stronger edge under Reduce Transparency.
//! Both glass looks are in the role table, so a Reduce Transparency change picks the other one
//! and builds nothing. Increase Contrast picks a second role table, built once too
//! ([`set_increased_contrast`], #327).

use std::sync::LazyLock;

use ook_core::Theme;
use rune::{BackdropBlur, Color, El, Shadow, TextStyle};
use rune_kit::{FieldMetrics, FocusRingMetrics, Kit, PaletteFocus, PaletteSeed, PopoverMetrics, TextAreaMetrics};

/// An sRGB colour, opaque.
fn rgb([r, g, b]: [u8; 3]) -> Color {
    let c = |v: u8| rune::color::srgb_decode(v as f32 / 255.0);
    Color {
        r: c(r),
        g: c(g),
        b: c(b),
        a: 1.0,
    }
}

/// An sRGB colour with alpha `a` (0–255), as #318's eight-digit hex values give it.
fn rgba([r, g, b, a]: [u8; 4]) -> Color {
    Color {
        a: a as f32 / 255.0,
        ..rgb([r, g, b])
    }
}

/// `over` at `amount` over `under`, mixed in sRGB as a translucent fill over the paper would be
/// by eye (opaque, so a test reads it as drawn, and a reading surface needs no blending).
fn mix_rgb(under: [u8; 3], over: [u8; 3], amount: f32) -> [u8; 3] {
    let m = |u: u8, o: u8| (u as f32 + (o as f32 - u as f32) * amount).round() as u8;
    [m(under[0], over[0]), m(under[1], over[1]), m(under[2], over[2])]
}

fn mix(under: [u8; 3], over: [u8; 3], amount: f32) -> Color {
    rgb(mix_rgb(under, over, amount))
}

/// WCAG's relative luminance of an sRGB colour.
pub(crate) fn luminance([r, g, b]: [u8; 3]) -> f32 {
    let c = |v: u8| rune::color::srgb_decode(v as f32 / 255.0);
    0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b)
}

/// WCAG's contrast ratio between two sRGB colours (1 to 21).
pub(crate) fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `from` moved toward `toward` in small steps until it holds `ratio` against `against`: the
/// accent ink on its wash (#318 §2, "contrast wins over copying a colour").
fn until_contrast(from: [u8; 3], toward: [u8; 3], against: [u8; 3], ratio: f32) -> [u8; 3] {
    until_contrasts(from, toward, &[(against, ratio)])
}

/// [`until_contrast`] against several backgrounds at once, each with its own ratio.
fn until_contrasts(from: [u8; 3], toward: [u8; 3], against: &[([u8; 3], f32)]) -> [u8; 3] {
    (0..=50)
        .map(|step| mix_rgb(from, toward, step as f32 / 50.0))
        .find(|c| against.iter().all(|(on, ratio)| contrast(*c, *on) >= *ratio))
        .unwrap_or(toward)
}

/// How far toward the ink the ToC's worst row composite is from the paper (#377): a hovered row's
/// 6 % wash on the glass over blurred page text. Read from the pixels beside the numbers
/// (`toc_look::toc_numbers_hold_their_contrast`, 800 × 600): Night's hovered row is the furthest,
/// about 20 % (`[67, 67, 66]` on Night's `[25, 25, 24]` paper), Day's about 9 % and Sepia's 7 %;
/// 22 % leaves a little over Night's.
const TOC_WORST: f32 = 0.22;

/// The warm shadow colour (#318 §2), the scrim's hue.
const SHADOW: [u8; 3] = [0x17, 0x13, 0x11];

/// One look of glass (#318 §2): its fill, its 1 pt rim, the fine highlight along its top, and
/// its two soft shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlassLook {
    pub(crate) fill: Color,
    pub(crate) rim: Color,
    pub(crate) highlight: Color,
    pub(crate) shadows: [Shadow; 2],
}

/// The glass's looks in one theme: translucent, and the opaque one Reduce Transparency asks for
/// (paper for a surface, an opaque wash for a control, each with a stronger edge than the rim).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glass {
    pub(crate) clear: GlassLook,
    /// A modal's glass: the paper at 84 % (the approved study's dialog), so the art it blurs
    /// can't take its text's contrast (#318 §2: "an opaque backing where variable art could
    /// defeat contrast").
    pub(crate) modal: GlassLook,
    pub(crate) solid_surface: GlassLook,
    pub(crate) solid_control: GlassLook,
}

/// The role table (#318 §2): every colour a screen draws, derived once per theme from its paper,
/// ink and accent. The mixes are opaque (a reading surface needs no blending). Each theme has a
/// second table for the system's Increase Contrast (#327): see [`Roles::increased`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Roles {
    /// The table for Increase Contrast (#327; Apple's "an increased contrast option for each
    /// variant"): every glass opaque, as under Reduce Transparency, its rim and every control's
    /// edge in ink, quiet text in ink, firmer hairlines, and an ink edge round the six capsules
    /// and the current row ([`Roles::strong_edge`]).
    pub(crate) increased: bool,
    pub(crate) paper: Color,
    pub(crate) ink: Color,
    pub(crate) accent: Color,
    /// Quieter text: 68 % ink over the paper, moved toward the ink until it holds 4.5:1 on the
    /// paper (#318 §2, "strengthen quiet text toward ink": Sepia's 68 % is 3.57:1).
    pub(crate) quiet: Color,
    /// Quiet text on a modal's glass (the delete dialog's message) and on the scrubber bubble's,
    /// which sits over page text (Sepia's `quiet` is 4.44:1 on it): [`Roles::quiet`] moved
    /// toward the ink until it holds 4.5:1 on the glass over dimmed art, which is darker (Night:
    /// lighter) than the paper.
    pub(crate) quiet_on_glass: Color,
    /// The ToC's page numbers (#377): [`Roles::quiet`] moved toward the ink until it holds 4.6:1
    /// on a row's worst composite, a hovered row's wash on the glass over blurred page text, which
    /// is darker (Night: lighter) than the paper by more than the dimmed art's 18 %.
    pub(crate) quiet_on_toc: Color,
    /// Hairlines between rows: 13 %. Under Increase Contrast, moved toward the ink until it holds
    /// 3:1 on the paper.
    pub(crate) separator: Color,
    /// A hairline on glass (Settings' groups, the narrow list, the notices' breaks): the ink at
    /// 13 %, translucent so it tints the glass under it; under Increase Contrast, the opaque
    /// [`Roles::separator`] (the glass is opaque then too).
    pub(crate) rule: Color,
    /// An edge that only Increase Contrast draws (#327): round the six capsules and the current
    /// row or option, whose washes alone hold no 3:1 against what's beside them. Transparent
    /// otherwise; Rune draws a border inside the box, so either way nothing moves.
    pub(crate) strong_edge: Color,
    /// A control under the pointer: 6 % ink.
    pub(crate) hover: Color,
    /// A control held down: 12 % ink.
    pub(crate) pressed: Color,
    /// Current rows and placeholder covers: 11 % accent.
    pub(crate) current: Color,
    /// Ask AI and the reader's own messages: 10 % accent.
    pub(crate) wash: Color,
    /// Text on an accent tint: the accent moved toward the ink until it holds 5:1 on
    /// [`Roles::current`] (Day's accent alone is 3.99:1 there, #318 §2, whose example `#A33E1F`
    /// is 5.28:1) and 4.5:1 on a current row under the pointer (the hover's 6 % ink over it).
    pub(crate) accent_ink: Color,
    /// A destructive action's fill (`#C83930`), its hover and press (`#AD3029`), and its label.
    pub(crate) destructive: Color,
    pub(crate) destructive_pressed: Color,
    pub(crate) on_destructive: Color,
    /// A destructive control's 1 pt edge: the fill itself where it holds 3:1 against the glass
    /// it sits on, lightened where it doesn't (Night's dark glass).
    pub(crate) destructive_edge: Color,
    /// A neutral control's 1 pt edge on glass, quiet but holding 3:1 against the surface.
    pub(crate) control_edge: Color,
    /// Modal dimming (`#17131135`).
    pub(crate) scrim: Color,
    pub(crate) glass: Glass,
    /// The focus ring: 2 pt in the accent, 3 pt out from the shape ([`FOCUS_RING`]). Clear on
    /// iOS, which draws no ring ([`set_focus_rings`], #351).
    pub(crate) focus: Color,
}

/// The focus ring's width and its gap outward from the control (#318 §3).
pub(crate) const FOCUS_RING: FocusRingMetrics = FocusRingMetrics {
    width: 2.0,
    offset: 3.0,
};

impl Roles {
    fn new(theme: Theme, increased: bool) -> Roles {
        let (paper, ink) = theme.colors();
        let accent = theme.accent();
        let current = mix_rgb(paper, accent, 0.11);
        let night = theme.is_dark();
        // #318 §2's glass tint and rim per theme.
        let (tint, rim) = match theme {
            Theme::Day => ([0xff, 0xff, 0xff, 0x9c], [0xff, 0xff, 0xff, 0xff]),
            Theme::Sepia => ([0xff, 0xfa, 0xf0, 0xba], [0xff, 0xff, 0xff, 0xff]),
            Theme::Night => ([0x39, 0x39, 0x38, 0xbd], [0xff, 0xff, 0xff, 0x30]),
        };
        let shadow = |y: f32, blur: f32, a: f32| Shadow {
            y,
            blur,
            color: Color { a, ..rgb(SHADOW) },
            ..Shadow::default()
        };
        // Night's paper is dark: a 4 % shadow vanishes on it, so its shadows are deeper.
        let depth = if night { 4.0 } else { 1.0 };
        let shadows = [shadow(1.0, 4.0, 0.04 * depth), shadow(3.0, 12.0, 0.04 * depth)];
        let clear = GlassLook {
            fill: rgba(tint),
            rim: rgba(rim),
            highlight: Color {
                a: if night { 0.28 } else { 0.9 },
                ..Color::WHITE
            },
            shadows,
        };
        let modal = GlassLook {
            fill: Color { a: 0.84, ..rgb(paper) },
            ..clear
        };
        // The opaque looks' stronger edge: 30 % ink, past a separator's 13 %; the ink itself
        // under Increase Contrast.
        let edge = if increased { rgb(ink) } else { mix(paper, ink, 0.30) };
        let solid = |fill: Color| GlassLook {
            fill,
            rim: edge,
            highlight: Color { a: 0.0, ..fill },
            shadows,
        };
        let destructive = [0xc8, 0x39, 0x30];
        // The darkest (Night: the lightest) a modal's glass gets over dimmed art, near enough:
        // what a control's edge on it holds 3:1 against, with a little to spare.
        let dimmed = mix_rgb(paper, ink, 0.18);
        let away = if night { [0xff; 3] } else { [0x00; 3] };
        // Under Increase Contrast quiet text is the ink (#327): 8:1 in Sepia, about 15:1 in Day
        // and Night, past the 7:1 Apple asks small text to aim for. (Without it, 7:1 would be
        // 95 % ink in Sepia: no quieter than the ink.)
        let quiet = if increased {
            ink
        } else {
            until_contrast(mix_rgb(paper, ink, 0.68), ink, paper, 4.5)
        };
        let separator = if increased {
            until_contrast(mix_rgb(paper, ink, 0.13), ink, paper, 3.0)
        } else {
            mix_rgb(paper, ink, 0.13)
        };
        // A control's edge holds 3:1 on the glass round it; under Increase Contrast it's the ink.
        // (A destructive one is the same under it: its red holds 4.9:1 on Day's paper, the opaque
        // modal's, and Night's lightened edge 5:1 on Night's.)
        let control_edge = if increased {
            ink
        } else {
            until_contrast(paper, ink, dimmed, 3.2)
        };
        let destructive_edge = until_contrast(destructive, away, dimmed, 3.2);
        Roles {
            increased,
            paper: rgb(paper),
            ink: rgb(ink),
            accent: rgb(accent),
            quiet: rgb(quiet),
            quiet_on_glass: rgb(until_contrast(quiet, ink, dimmed, 4.6)),
            quiet_on_toc: rgb(until_contrast(quiet, ink, mix_rgb(paper, ink, TOC_WORST), 4.6)),
            separator: rgb(separator),
            rule: if increased {
                rgb(separator)
            } else {
                Color { a: 0.13, ..rgb(ink) }
            },
            strong_edge: if increased { rgb(ink) } else { Color::TRANSPARENT },
            hover: mix(paper, ink, 0.06),
            pressed: mix(paper, ink, 0.12),
            current: rgb(current),
            wash: mix(paper, accent, 0.10),
            accent_ink: rgb(until_contrasts(
                accent,
                ink,
                &[(current, 5.0), (mix_rgb(current, ink, 0.06), 4.5)],
            )),
            destructive: rgb(destructive),
            destructive_pressed: rgb([0xad, 0x30, 0x29]),
            on_destructive: Color::WHITE,
            destructive_edge: rgb(destructive_edge),
            control_edge: rgb(control_edge),
            scrim: rgba([0x17, 0x13, 0x11, 0x35]),
            glass: Glass {
                clear,
                modal,
                solid_surface: solid(rgb(paper)),
                solid_control: solid(mix(paper, ink, 0.08)),
            },
            focus: rgb(accent),
        }
    }
}

/// The role table of each theme, the usual one then Increase Contrast's, built the first time
/// it's asked for and kept.
static ROLES: LazyLock<[[Roles; 3]; 2]> =
    LazyLock::new(|| [false, true].map(|increased| Theme::ALL.map(|theme| Roles::new(theme, increased))));

/// [`ROLES`] with no focus ring, for iOS ([`set_focus_rings`]).
static RINGLESS: LazyLock<[[Roles; 3]; 2]> = LazyLock::new(|| {
    ROLES.map(|tables| {
        tables.map(|r| Roles {
            focus: Color::TRANSPARENT,
            ..r
        })
    })
});

thread_local! {
    /// Whether the view being built is drawn for Increase Contrast: [`set_increased_contrast`].
    static INCREASED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether focus rings are drawn at all: [`set_focus_rings`].
    static RINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The one place that decides whether a focus ring is drawn (#351). On iOS (iPhone and iPad)
/// none is, in any state, a hardware keyboard's Tab included (the user's call): every ring the
/// app draws takes [`Roles::focus`], cleared here; rune-kit's controls take [`kit`]'s ring, 0 pt
/// wide here; and a focusable with no ring of its own (the chat's message list) draws Rune's
/// default one, which [`default_focus_ring`] sets to [`Roles::focus`] too. Focus itself still
/// moves. On the Mac a ring shows only once the keys move
/// focus, as CSS `:focus-visible`: that's Rune's own modality (a Tab or an arrow turns it on, a
/// pointer press off, focus handed over without a ring leaves it off), which every ring follows
/// as long as none is drawn `focus_ring_always` or on any focus (`focus_within_ring`: fields take
/// [`field_ring`]).
///
/// `State::new` sets it from `Services::ios`, before it builds its first kit, and the view on
/// every run, beside [`set_increased_contrast`] (per thread: one app's, the window's or a
/// headless test's, so a second runtime on the thread can't leave another host's setting).
pub(crate) fn set_focus_rings(ios: bool) {
    RINGS.with(|c| c.set(!ios));
}

/// Rune's default ring, for a focusable with no ring of its own, as every ring (#318 §3): 2 pt
/// of the accent 3 pt out on the Mac, in place of AppKit's 3 pt blue; clear on iOS. Rune asks for
/// it on every run of the view.
pub(crate) fn default_focus_ring(cx: &mut rune::Cx<crate::State>, theme: Theme) {
    cx.focus_ring(FOCUS_RING.width, FOCUS_RING.offset, roles(theme).focus);
}

fn rings() -> bool {
    RINGS.with(|c| c.get())
}

/// Picks the role tables the view's builders read from here on: Increase Contrast's while `on`.
/// The app's view sets it first thing on every run, from `Cx::system_increased_contrast` (which
/// re-runs the view and its memos when it changes), so every builder in a run reads the same
/// table without each taking a flag. Per thread: Rune builds a window's view on the thread it runs
/// on, and each headless test's runtime runs on its own.
pub(crate) fn set_increased_contrast(on: bool) {
    INCREASED.with(|c| c.set(on));
}

/// The theme's role table, the one for Increase Contrast while the view is drawn for it.
pub(crate) fn roles(theme: Theme) -> &'static Roles {
    roles_for(theme, INCREASED.with(|c| c.get()))
}

fn roles_for(theme: Theme, increased: bool) -> &'static Roles {
    let tables = if rings() { &ROLES } else { &RINGLESS };
    &tables[increased as usize][Theme::ALL.iter().position(|t| *t == theme).unwrap_or(0)]
}

/// Where a piece of glass sits, which decides whether it really blurs (decision 5 on #318).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backdrop {
    /// Over content that changes (covers, a page, messages): a real backdrop blur.
    Changing,
    /// Over uniform paper or other glass: the same tint, rim and shadows, flat. No blur runs, so
    /// none is in a page-turn or a streaming frame.
    Uniform,
}

/// Whether glass is a modal (a dialog), a popover (the ToC, Aa, a listbox) or a control: under
/// Reduce Transparency a modal and a popover turn to paper and a control to an opaque wash. A
/// popover takes §2's own thin tint (a modal the paper at 84 %): its text is the ink, which holds
/// on that tint over a blurred page (`toc_rows_…_hold_contrast` measures the composites).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Modal,
    Popover,
    Control,
}

/// The glass's blur (#318 §2): a 20 pt Gaussian with 1.55× saturation.
pub(crate) fn glass_blur() -> BackdropBlur {
    BackdropBlur::new(20.0).saturate(1.55)
}

/// Draws `el` as glass in `theme`: its fill, 1 pt rim, top highlight and two soft shadows, and a
/// backdrop blur when it sits over [`Backdrop::Changing`] content. Under Reduce Transparency
/// (`reduced`) it's opaque, with a stronger edge, and no blur: Rune would skip the blur on its
/// own, but would keep a translucent fill (#318 §2). The geometry is the same either way, so a
/// change moves no hit bounds.
///
/// Nothing that holds blurred glass may be drawn as a layer of its own (#333): below full
/// opacity (a default enter or exit fade included), `group_opacity`, `blur`, `cache` or a
/// rotation. Each is one of Rune's Backdrop Roots: the blur inside it samples only that layer, so
/// the glass shows its thin fill over sharp content. The glass's own fade is fine (the blur
/// fades with it). The delete dialog's container is instant for that reason.
///
/// Under Increase Contrast it's opaque as under Reduce Transparency, with a rim in ink (#327).
pub(crate) fn glass(el: El, theme: Theme, layer: Layer, backdrop: Backdrop, reduced: bool) -> El {
    let look = glass_look(theme, layer, reduced);
    glass_lit(
        el,
        look,
        layer,
        backdrop,
        reduced || roles(theme).increased,
        look.highlight,
    )
}

/// The look [`glass`] draws `layer` in: the opaque one under Reduce Transparency (`reduced`) or
/// Increase Contrast.
fn glass_look(theme: Theme, layer: Layer, reduced: bool) -> &'static GlassLook {
    let r = roles(theme);
    let g = &r.glass;
    match (reduced || r.increased, layer) {
        (false, Layer::Modal) => &g.modal,
        (false, Layer::Popover | Layer::Control) => &g.clear,
        (true, Layer::Modal | Layer::Popover) => &g.solid_surface,
        (true, Layer::Control) => &g.solid_control,
    }
}

/// The light line along the top of a piece of glass, under its rim.
fn top_line(color: Color) -> Shadow {
    Shadow {
        y: 1.0,
        color,
        inset: true,
        ..Shadow::default()
    }
}

/// [`glass`] in `look`, its top line in `line`.
fn glass_lit(el: El, look: &GlassLook, layer: Layer, backdrop: Backdrop, reduced: bool, line: Color) -> El {
    let el = if backdrop == Backdrop::Changing && !reduced {
        el.backdrop_blur(glass_blur())
    } else {
        el
    };
    let [near, far] = look.shadows;
    let el = if layer == Layer::Modal {
        // A modal floats higher: the study's long, faint drop.
        el.box_shadow(Shadow {
            y: 18.0,
            blur: 90.0,
            color: Color {
                a: 0x22 as f32 / 255.0,
                ..Color::BLACK
            },
            ..Shadow::default()
        })
    } else {
        el
    };
    el.fill(look.fill)
        .border(1.0, look.rim)
        .box_shadow(top_line(line))
        .box_shadow(near)
        .box_shadow(far)
}

/// A cover's soft contact shadow (#318 §4, the study's `0 2px 3px` and `0 8px 15px -6px` in a
/// warm brown): a tight one for the edge, a wider one pulled in by its spread so it doesn't reach
/// the neighbours.
pub(crate) fn cover_shadows() -> [Shadow; 2] {
    let brown = |[r, g, b]: [u8; 3], a: u8| Color {
        a: a as f32 / 255.0,
        ..rgb([r, g, b])
    };
    [
        Shadow {
            y: 2.0,
            blur: 3.0,
            color: brown([0x35, 0x22, 0x0e], 0x22),
            ..Shadow::default()
        },
        Shadow {
            y: 8.0,
            blur: 15.0,
            spread: -6.0,
            color: brown([0x33, 0x21, 0x0d], 0x4a),
            ..Shadow::default()
        },
    ]
}

/// The theme's paper: the page's, and every screen's background.
pub(crate) fn paper(theme: Theme) -> Color {
    roles(theme).paper
}

/// The theme's ink: the page's text, and the chrome's labels.
pub(crate) fn ink(theme: Theme) -> Color {
    roles(theme).ink
}

/// The text selection highlight over the page, the theme's (translucent: the ink shows through).
/// Not a role: #318 §7 keeps the system's selection blue, apart from the warm accent.
pub(crate) fn selection(theme: Theme) -> Color {
    let (blue, alpha) = theme.selection();
    Color { a: alpha, ..rgb(blue) }
}

/// A link's look while it's pressed (#181): the theme's ink at 12 % behind each of its lines
/// (#318 §7). Links keep the book's own look at rest, in ink (decision 5 on #201); the accent is
/// the controls'.
pub(crate) fn link_pressed(theme: Theme) -> Color {
    Color { a: 0.12, ..ink(theme) }
}

/// The quiet text: the "N of M" label, "Opening…", the build stamp ([`Roles::quiet`]).
pub(crate) fn folio(theme: Theme) -> Color {
    roles(theme).quiet
}

/// The ToC's current entry ([`Roles::current`]).
pub(crate) fn toc_current(theme: Theme) -> Color {
    roles(theme).current
}

/// A placeholder cover's fill (the library, before a book's art decodes or when it has none)
/// ([`Roles::current`]).
pub(crate) fn cover_fill(theme: Theme) -> Color {
    roles(theme).current
}

/// Quieter text than the ink's: a placeholder cover's author, the library's status line
/// ([`Roles::quiet`]).
pub(crate) fn quiet(theme: Theme) -> Color {
    roles(theme).quiet
}

/// rune-kit's components in the theme's colours: the layers, borders, muted text, hover and
/// press come from the paper, the ink and the accent (`Kit::from_palette_focus`). Its appearance
/// is dark when the ink is lighter than the paper (Night). Its focus rings are the accent's, 2 pt
/// wide and 3 pt out (#318 §3, [`FOCUS_RING`]).
pub(crate) fn kit(theme: Theme) -> Kit {
    // The usual table, whatever the view was last drawn for: the kit is built in handlers too
    // (a theme change), and Increase Contrast's edges are drawn by our own looks, not the kit's.
    // Of the kit's colours, only quiet text and rules are overridden from Increase Contrast's
    // table where they're drawn (the chat's Markdown `muted` and rules, our own text and lines).
    let r = roles_for(theme, false);
    let mut kit = Kit::from_palette_focus(
        PaletteSeed {
            bg: r.paper,
            fg: r.ink,
            accent: r.accent,
        },
        PaletteFocus::Accent,
    );
    kit.metrics.focus_ring = Some(if rings() {
        FOCUS_RING
    } else {
        // rune-kit's "0 hides the ring" (#351).
        FocusRingMetrics {
            width: 0.0,
            offset: 0.0,
        }
    });
    // Settings' fields (#318 §9, the study's `.prefs-card input`): 16 pt on a 1.4 line, 14 in from
    // the sides; a text area 12 in above and below (its sides are set where it's built, [`field`]).
    kit.metrics.field = Some(FieldMetrics {
        padding_x: FIELD_PAD.1,
        ..FieldMetrics::kit(&kit)
    });
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: field_text(),
        padding: FIELD_PAD.0,
    });
    // The ToC and Aa are rune-kit popovers whose surface is our glass, a child of their own
    // (`popover_glass`): the kit's own border would draw a second, squarer edge round it.
    kit.metrics.popover = Some(PopoverMetrics {
        border_width: 0.0,
        ..PopoverMetrics::kit(&kit)
    });
    kit
}

/// A field's padding, above and below then at the sides (#318 §9: 12 × 14).
pub(crate) const FIELD_PAD: (f32, f32) = (12.0, 14.0);
/// A field's corners (#318 §9).
pub(crate) const FIELD_RADIUS: f32 = 15.0;

/// A field's type (#318 §3: fields 16 pt at 1.4×).
pub(crate) fn field_text() -> TextStyle {
    TextStyle::new(16.0, 400.0).lh(16.0 * 1.4)
}

/// A field's box (#318 §9): a plain rune-kit `TextInput` or `TextArea` on the paper, rounded 15,
/// with a 1 pt edge that holds 3:1 against the paper inside it and the glass round it
/// ([`Roles::control_edge`]: the study's 13 % line would be about 1.3:1), and [`field_ring`].
pub(crate) fn field(el: El, theme: Theme) -> El {
    let r = roles(theme);
    field_ring(el.fill(r.paper).border(1.0, r.control_edge).radius(FIELD_RADIUS), theme)
}

/// A text field's ring (the settings fields, the chat's composer): the accent's, 3 pt out, while
/// the keys put the focus in it (a Tab), not a click or a focus the app hands it on open (#351:
/// its caret shows where it is; the composer opens focused on the Mac with no ring).
pub(crate) fn field_ring(el: El, theme: Theme) -> El {
    el.focus_visible_within_ring(FOCUS_RING.width, FOCUS_RING.offset, roles(theme).focus)
}

/// A popover's own surface (the ToC, Aa): the glass, its radius, real blur (the page under it
/// changes, decision 5 on #318), and opaque paper under Reduce Transparency.
///
/// Its top line is a strip's of its own, as tall as the corners need: on the glass itself Rune
/// shades the whole box for it, and these are tall and redrawn every frame of a fling (#422). The
/// glass keeps a clear line, which draws nothing but has Rune draw the rim apart from the fill, as
/// under any inset shadow: without it the corners' antialiasing changes.
pub(crate) fn popover_glass(el: El, theme: Theme, reduced: bool) -> El {
    let look = glass_look(theme, Layer::Popover, reduced);
    let opaque = reduced || roles(theme).increased;
    let inner = POPOVER_RADIUS - 1.0;
    glass_lit(
        el.radius(POPOVER_RADIUS),
        look,
        Layer::Popover,
        Backdrop::Changing,
        opaque,
        Color::TRANSPARENT,
    )
    .child(
        // Inside the 1 pt rim. Rune caps a corner at half the shorter side, hence twice the radius.
        rune::el()
            .role("none")
            .pin(Some(1.0), Some(1.0), Some(1.0), None)
            .h(2.0 * inner)
            .corners([inner, inner, 0.0, 0.0])
            .box_shadow(top_line(look.highlight)),
    )
}

/// The ToC's and Aa's corners (#318 §5: Aa's surface is rounded 20–26 pt; the ToC matches it).
pub(crate) const POPOVER_RADIUS: f32 = 22.0;

/// Text on an accent tint: the ToC's current entry, Ask AI's words ([`Roles::accent_ink`]).
pub(crate) fn accent_ink(theme: Theme) -> Color {
    roles(theme).accent_ink
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG's contrast of two linear colours, as the role table holds them.
    fn contrast_of(a: Color, b: Color) -> f32 {
        let l = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (la, lb) = (l(a), l(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// Text on an accent tint holds 5:1 in every theme, and 4.5:1 with the hover's wash over the
    /// tint, where Day's accent alone wouldn't hold 4.5 (#318 §2: 3.99:1 on its tint).
    #[test]
    fn accent_ink_holds_text_contrast_on_its_tint() {
        for theme in Theme::ALL {
            let r = roles(theme);
            let ratio = contrast_of(r.accent_ink, r.current);
            assert!(ratio >= 5.0, "{theme:?}: the accent ink is {ratio:.2}:1 on its tint");
            let (_, ink) = theme.colors();
            let tint = srgb_bytes(r.current);
            let hovered = rgb(mix_rgb(tint, ink, 0.06));
            let ratio = contrast_of(r.accent_ink, hovered);
            assert!(
                ratio >= 4.5,
                "{theme:?}: the accent ink is {ratio:.2}:1 on a hovered tint"
            );
        }
        let day = roles(Theme::Day);
        assert!(contrast_of(day.accent, day.current) < 4.5);
    }

    /// Quiet text holds 4.5:1 on the paper in every theme (#318 §2): Sepia's 68 % mix alone is
    /// 3.57:1.
    #[test]
    fn quiet_text_holds_text_contrast_on_the_paper() {
        for theme in Theme::ALL {
            let r = roles(theme);
            let ratio = contrast_of(r.quiet, r.paper);
            assert!(ratio >= 4.5, "{theme:?}: quiet text is {ratio:.2}:1 on the paper");
        }
        let (paper, ink) = Theme::Sepia.colors();
        assert!(contrast(mix_rgb(paper, ink, 0.68), paper) < 4.5);
    }

    /// A role's colour back in sRGB bytes.
    fn srgb_bytes(c: Color) -> [u8; 3] {
        let e = |v: f32| (rune::color::srgb_encode(v) * 255.0).round() as u8;
        [e(c.r), e(c.g), e(c.b)]
    }
}
