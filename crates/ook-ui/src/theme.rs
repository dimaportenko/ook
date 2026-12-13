//! The colours every screen is drawn in, all from the theme (#203, GLOSSARY **Theme**): the
//! paper, the ink and the accent are ook-core's, and the rest are made from them, so each theme
//! gets its own. The UI kit (rune-kit's components) is built from the same three
//! ([`kit`]): `State` holds the one for the theme the screens are drawn in, built once per
//! change, not once per view run (`Kit::from_palette` does colour maths).

use ook_core::Theme;
use rune::Color;
use rune_kit::{Kit, PaletteSeed};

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

/// `over` at `amount` over `under`, mixed in sRGB as a translucent fill over the paper would be
/// by eye (opaque, so a test reads it as drawn).
fn mix(under: [u8; 3], over: [u8; 3], amount: f32) -> Color {
    let m = |u: u8, o: u8| (u as f32 + (o as f32 - u as f32) * amount).round() as u8;
    rgb([m(under[0], over[0]), m(under[1], over[1]), m(under[2], over[2])])
}

/// The theme's paper: the page's, and every screen's background.
pub(crate) fn paper(theme: Theme) -> Color {
    rgb(theme.colors().0)
}

/// The theme's ink: the page's text, and the chrome's labels.
pub(crate) fn ink(theme: Theme) -> Color {
    rgb(theme.colors().1)
}

/// The text selection highlight over the page, the theme's (translucent: the ink shows through).
pub(crate) fn selection(theme: Theme) -> Color {
    let (blue, alpha) = theme.selection();
    Color { a: alpha, ..rgb(blue) }
}

/// A link's look while it's pressed (#181): the theme's ink at a low alpha behind each of its
/// lines (fog: tuned by eye in the walk). Links keep the book's own look at rest, in ink
/// (decision 5 on #201); the accent is the controls'.
pub(crate) fn link_pressed(theme: Theme) -> Color {
    Color { a: 0.12, ..ink(theme) }
}

/// The quiet text: the "N of M" label, "Opening…", the build stamp. A little past halfway from
/// the paper to the ink (Day's is the grey it was before themes, `#717171`).
pub(crate) fn folio(theme: Theme) -> Color {
    let (paper, ink) = theme.colors();
    mix(paper, ink, 0.6)
}

/// The ToC's current entry: a quiet shade of the ink on the paper.
pub(crate) fn toc_current(theme: Theme) -> Color {
    let (paper, ink) = theme.colors();
    mix(paper, ink, 0.1)
}

/// A ToC row under the pointer: a quieter shade than the current entry's.
pub(crate) fn toc_hover(theme: Theme) -> Color {
    let (paper, ink) = theme.colors();
    mix(paper, ink, 0.055)
}

/// A placeholder cover's fill (the library, before a book's art decodes or when it has none): a
/// quiet tint of the accent on the paper (Day's the blue-grey it was before themes).
pub(crate) fn cover_fill(theme: Theme) -> Color {
    mix(theme.colors().0, theme.accent(), 0.1)
}

/// Quieter text than the ink's: a placeholder cover's author, the library's status line.
pub(crate) fn quiet(theme: Theme) -> Color {
    let (paper, ink) = theme.colors();
    mix(paper, ink, 0.68)
}

/// rune-kit's components in the theme's colours: the layers, borders, muted text, hover and
/// press come from the paper, the ink and the accent (`Kit::from_palette`). Its appearance is
/// dark when the ink is lighter than the paper (Night). Focus rings stay rune-kit's blue (fog).
/// Boxed: a `Kit` is ~4.7 KB, and `State` holds two (#239).
pub(crate) fn kit(theme: Theme) -> Box<Kit> {
    Box::new(Kit::from_palette(PaletteSeed {
        bg: paper(theme),
        fg: ink(theme),
        accent: rgb(theme.accent()),
    }))
}
