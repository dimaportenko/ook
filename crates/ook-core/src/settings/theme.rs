//! The theme: the colours of the whole app (GLOSSARY **Theme**): ook-reader's three, Day and
//! Night warmed by slice 13's palette (#318 §2).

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

    /// `(paper, ink)` as sRGB. Sepia's are ook-reader's (`#faf4e8`/`#5b4636`). Day's and Night's
    /// are slice 13's warmer pair (#318 §2, confirmed by the user over #18 and #201's exact
    /// colours): `#faf9f6`/`#242321` and `#191918`/`#eeeae3`, where ook-reader had
    /// `#ffffff`/`#121212` and `#121212`/`#cfcfcf`.
    pub fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Theme::Day => ([0xfa, 0xf9, 0xf6], [0x24, 0x23, 0x21]),
            Theme::Sepia => ([0xfa, 0xf4, 0xe8], [0x5b, 0x46, 0x36]),
            Theme::Night => ([0x19, 0x19, 0x18], [0xee, 0xea, 0xe3]),
        }
    }

    /// The accent as sRGB: what tints the controls (through the UI kit) and draws the focus
    /// ring. ook-reader had none of its own (WebKit's controls took the system's). Sepia's
    /// sienna is #208's; Day's terracotta and Night's apricot are slice 13's (#318 §2). Each holds
    /// at least 3:1 against its paper, the contrast a control's edge and a focus ring need (Day's
    /// is 4.54:1).
    pub fn accent(self) -> [u8; 3] {
        match self {
            Theme::Day => [0xbf, 0x50, 0x29],
            Theme::Sepia => [0x9a, 0x4f, 0x22],
            Theme::Night => [0xff, 0xab, 0x7e],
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

    /// Slice 13's palette (#318 §2, decision 1) moved Day's and Night's colours only: Sepia keeps
    /// ook-reader's paper and ink and #208's accent, and the saved slugs and the Day default stay,
    /// so saved settings read back as they were, with no migration.
    #[test]
    fn palette_change_keeps_sepia_and_the_saved_slugs() {
        assert_eq!(
            (Theme::Sepia.colors(), Theme::Sepia.accent()),
            (([0xfa, 0xf4, 0xe8], [0x5b, 0x46, 0x36]), [0x9a, 0x4f, 0x22])
        );
        assert_eq!(Theme::ALL.map(Theme::slug), ["day", "sepia", "night"]);
        assert_eq!(Theme::default(), Theme::Day);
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
