//! The font setting: which face sets the book (GLOSSARY **Reading font**).

use super::choice::Choice;

/// The book font. Publisher uses the book's embedded fonts as its `font-family` lists name them,
/// falling back to Literata where it embeds none or one fails to load (#183). The others are
/// bundled faces (#18, #205) that lead every non-monospace run: Old style is Literata, Modern
/// Charter, Sans Source Sans 3 and Humanist Fira Sans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum FontFamily {
    #[default]
    Publisher,
    OldStyle,
    Modern,
    Sans,
    Humanist,
}

impl FontFamily {
    pub const ALL: [FontFamily; 5] = [
        FontFamily::Publisher,
        FontFamily::OldStyle,
        FontFamily::Modern,
        FontFamily::Sans,
        FontFamily::Humanist,
    ];
}

impl Choice for FontFamily {
    fn all() -> &'static [Self] {
        &Self::ALL
    }

    fn slug(self) -> &'static str {
        match self {
            FontFamily::Publisher => "publisher",
            FontFamily::OldStyle => "old-style",
            FontFamily::Modern => "modern",
            FontFamily::Sans => "sans",
            FontFamily::Humanist => "humanist",
        }
    }

    fn label(self) -> &'static str {
        match self {
            FontFamily::Publisher => "Publisher",
            FontFamily::OldStyle => "Old style",
            FontFamily::Modern => "Modern",
            FontFamily::Sans => "Sans",
            FontFamily::Humanist => "Humanist",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_font_family_has_a_reader_facing_label() {
        assert_eq!(
            FontFamily::ALL.map(FontFamily::label),
            ["Publisher", "Old style", "Modern", "Sans", "Humanist"]
        );
    }
}
