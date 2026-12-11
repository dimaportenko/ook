//! Reading settings: the reader's choices, which always win on the reader-owned properties
//! (ADR-0002). Same six settings, values and defaults as ook-reader (#18). No persistence or UI
//! yet; the steppers and their clamps come with the settings slice.

/// The colours of the whole app (#18). Only Day is drawn until slice 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Theme {
    #[default]
    Day,
    Sepia,
    Night,
}

impl Theme {
    /// `(background, text)` as sRGB, ook-reader's hex values.
    pub fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Theme::Day => ([0xff, 0xff, 0xff], [0x12, 0x12, 0x12]),
            Theme::Sepia => ([0xfa, 0xf4, 0xe8], [0x5b, 0x46, 0x36]),
            Theme::Night => ([0x12, 0x12, 0x12], [0xcf, 0xcf, 0xcf]),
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
}

/// The book font. Publisher uses the book's embedded fonts as its `font-family` lists name them,
/// falling back to Literata where it embeds none or one fails to load (#183). The others are
/// bundled faces (#18); only Literata (Old style) is bundled so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum FontFamily {
    #[default]
    Publisher,
    OldStyle,
    Modern,
    Sans,
    Humanist,
}

/// ook-reader's `Settings`, with the same units: percentages and hundredths as integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReadingSettings {
    pub theme: Theme,
    pub font_family: FontFamily,
    /// Body font size, % of the base size (75–250, step 25).
    pub font_size: u16,
    /// Line height in hundredths of the font size (100–200, step 10).
    pub line_height: u16,
    /// Factor on the base page gutter, in hundredths (50–200, step 25).
    pub page_margins: u16,
    /// The widest a line may be, in `ch` of the body font (45–100, step 5).
    pub max_line_length: u16,
}

impl Default for ReadingSettings {
    fn default() -> Self {
        ReadingSettings {
            theme: Theme::default(),
            font_family: FontFamily::default(),
            font_size: 100,
            line_height: 140,
            page_margins: 100,
            max_line_length: 70,
        }
    }
}
