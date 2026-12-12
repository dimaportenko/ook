//! The theme: the colours of the whole app (GLOSSARY **Theme**), ook-reader's three.

use super::choice::Choice;

/// The colours of the whole app (#18): the library, the book's chrome and its pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Theme {
    #[default]
    Day,
    Sepia,
    Night,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Day, Theme::Sepia, Theme::Night];

    /// `(background, text)` as sRGB, ook-reader's hex values (`#ffffff`/`#121212`,
    /// `#faf4e8`/`#5b4636`, `#121212`/`#cfcfcf`).
    pub fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Theme::Day => ([0xff, 0xff, 0xff], [0x12, 0x12, 0x12]),
            Theme::Sepia => ([0xfa, 0xf4, 0xe8], [0x5b, 0x46, 0x36]),
            Theme::Night => ([0x12, 0x12, 0x12], [0xcf, 0xcf, 0xcf]),
        }
    }

    /// The accent as sRGB: what tints the controls (through the UI kit). ook-reader had none of
    /// its own (WebKit's controls took the system's), so these are new, and fog: tuned by eye in
    /// the slice's walk (#208). Each holds at least 3:1 against its paper, the contrast a
    /// control's edge needs.
    pub fn accent(self) -> [u8; 3] {
        match self {
            // A blue near the system's, a little deeper on white.
            Theme::Day => [0x1f, 0x5f, 0xc8],
            // A sienna that sits with the sepia ink.
            Theme::Sepia => [0x9a, 0x4f, 0x22],
            // A light blue: a dark one vanishes on the Night paper.
            Theme::Night => [0x8a, 0xb4, 0xf8],
        }
    }

    /// The text selection highlight, `(rgb, alpha)` in sRGB, drawn over the page. ook-reader
    /// leaves it to WebKit, which draws macOS's selected-text blue (`#b3d7ff` on white): that
    /// is system blue `#007aff` at 30% on white. It stays translucent, so the ink under it shows
    /// through; dark Night paper needs more of it.
    pub fn selection(self) -> ([u8; 3], f32) {
        let blue = [0x00, 0x7a, 0xff];
        match self {
            Theme::Day | Theme::Sepia => (blue, 0.30),
            Theme::Night => (blue, 0.45),
        }
    }

    /// Whether the theme is dark (light text on dark paper): the macOS window's appearance and
    /// the iOS status bar's content follow it.
    pub fn is_dark(self) -> bool {
        self == Theme::Night
    }
}

impl Choice for Theme {
    fn all() -> &'static [Self] {
        &Self::ALL
    }

    fn slug(self) -> &'static str {
        match self {
            Theme::Day => "day",
            Theme::Sepia => "sepia",
            Theme::Night => "night",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Theme::Day => "Day",
            Theme::Sepia => "Sepia",
            Theme::Night => "Night",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_theme_has_a_reader_facing_label() {
        assert_eq!(Theme::ALL.map(Theme::label), ["Day", "Sepia", "Night"]);
    }

    /// ook-reader's test compared the CSS each theme pushed; with the CSS gone it compares what
    /// the CSS carried: the paper, the ink and (new) the accent.
    #[test]
    fn the_three_themes_are_actually_different() {
        let looks = Theme::ALL.map(|t| (t.colors(), t.accent()));
        assert_ne!(looks[0], looks[1]);
        assert_ne!(looks[0], looks[2]);
        assert_ne!(looks[1], looks[2]);
    }
}
