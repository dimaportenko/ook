//! Reading settings: the reader's choices, which always win on the reader-owned properties
//! (ADR-0002). ook-reader's `settings` module without its CSS (#18, #203): the same six settings,
//! values, defaults, steps, limits, slugs and labels. A typed override replaces ook-reader's
//! `css_vars`, `user_layer`, `bootstrap_js` and font stacks (ADR-0002).
//!
//! The settings split in two (#203): the [`Theme`], which only paints, and the [`Typography`],
//! which moves text. A layout depends on the typography alone (`LayoutKey`), so a theme change
//! never lays a page out again.

mod choice;
mod font;
mod theme;

pub use choice::Choice;
pub use font::FontFamily;
pub use theme::Theme;

pub const FONT_SIZE_MIN: u16 = 75;
pub const FONT_SIZE_MAX: u16 = 250;
pub const FONT_SIZE_STEP: u16 = 25;

pub const LINE_HEIGHT_MIN: u16 = 100;
pub const LINE_HEIGHT_MAX: u16 = 200;
pub const LINE_HEIGHT_STEP: u16 = 10;

pub const PAGE_MARGINS_MIN: u16 = 50;
pub const PAGE_MARGINS_MAX: u16 = 200;
pub const PAGE_MARGINS_STEP: u16 = 25;

pub const MAX_LINE_LENGTH_MIN: u16 = 45;
pub const MAX_LINE_LENGTH_MAX: u16 = 100;
pub const MAX_LINE_LENGTH_STEP: u16 = 5;

/// `140` as `"1.40"`: hundredths as ook-reader shows them (and `105` as `"1.05"`, not `"1.5"`).
fn hundredths(value: u16) -> String {
    format!("{}.{:02}", value / 100, value % 100)
}

/// All six reading settings: what the `settings` table holds, one row for the whole app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ReadingSettings {
    pub theme: Theme,
    pub typography: Typography,
}

/// The five reading settings that move text: what a layout depends on (`LayoutKey`), unlike the
/// theme. ook-reader's units: percentages and hundredths as integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Typography {
    pub font_family: FontFamily,
    /// Body font size, % of the base size ([`FONT_SIZE_MIN`]–[`FONT_SIZE_MAX`], step
    /// [`FONT_SIZE_STEP`]).
    pub font_size: u16,
    /// Line height in hundredths of the font size (100–200, step 10).
    pub line_height: u16,
    /// Factor on the base page gutter, in hundredths (50–200, step 25).
    pub page_margins: u16,
    /// The widest a line may be, in `ch` of the body font (45–100, step 5).
    pub max_line_length: u16,
}

impl Default for Typography {
    fn default() -> Self {
        Typography {
            font_family: FontFamily::default(),
            font_size: 100,
            line_height: 140,
            page_margins: 100,
            max_line_length: 70,
        }
    }
}

impl Typography {
    pub fn zoom_in(&mut self) {
        self.font_size = self.font_size.saturating_add(FONT_SIZE_STEP).min(FONT_SIZE_MAX);
    }

    pub fn zoom_out(&mut self) {
        self.font_size = self.font_size.saturating_sub(FONT_SIZE_STEP).max(FONT_SIZE_MIN);
    }

    pub fn looser(&mut self) {
        self.line_height = self.line_height.saturating_add(LINE_HEIGHT_STEP).min(LINE_HEIGHT_MAX);
    }

    pub fn tighter(&mut self) {
        self.line_height = self.line_height.saturating_sub(LINE_HEIGHT_STEP).max(LINE_HEIGHT_MIN);
    }

    pub fn wider(&mut self) {
        self.page_margins = self
            .page_margins
            .saturating_add(PAGE_MARGINS_STEP)
            .min(PAGE_MARGINS_MAX);
    }

    pub fn narrower(&mut self) {
        self.page_margins = self
            .page_margins
            .saturating_sub(PAGE_MARGINS_STEP)
            .max(PAGE_MARGINS_MIN);
    }

    pub fn longer(&mut self) {
        self.max_line_length = self
            .max_line_length
            .saturating_add(MAX_LINE_LENGTH_STEP)
            .min(MAX_LINE_LENGTH_MAX);
    }

    pub fn shorter(&mut self) {
        self.max_line_length = self
            .max_line_length
            .saturating_sub(MAX_LINE_LENGTH_STEP)
            .max(MAX_LINE_LENGTH_MIN);
    }

    /// The font size as a stepper shows it: `"125%"`.
    pub fn font_size_label(&self) -> String {
        format!("{}%", self.font_size)
    }

    /// The line height as a stepper shows it: `"1.40"`.
    pub fn line_height_label(&self) -> String {
        hundredths(self.line_height)
    }

    /// The margins as a stepper shows them: `"1.00"`.
    pub fn page_margins_label(&self) -> String {
        hundredths(self.page_margins)
    }

    /// The line length as a stepper shows it, in characters: `"70"`.
    pub fn max_line_length_label(&self) -> String {
        self.max_line_length.to_string()
    }
}

/// Whether a stored number is one this build can lay out: inside its setting's limits. One that
/// isn't (a newer Ook's wider range, a damaged row) reads as that setting's default.
pub fn in_range(value: i64, min: u16, max: u16) -> Option<u16> {
    u16::try_from(value).ok().filter(|v| (min..=max).contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_font_size_is_100_percent() {
        // Not a style preference: a derived `Default` gives `0`, a font size of 0%.
        assert_eq!(Typography::default().font_size, 100);
    }

    #[test]
    fn the_publisher_is_the_default_font() {
        // The book's own fonts by default: any other default would replace a designed book's
        // faces before the reader asked (ADR-0002).
        assert_eq!(Typography::default().font_family, FontFamily::Publisher);
    }

    #[test]
    fn the_font_size_steps_and_clamps() {
        let mut t = Typography {
            font_size: 150,
            ..Typography::default()
        };
        t.zoom_out();
        assert_eq!(t.font_size, 150 - FONT_SIZE_STEP);
        t.zoom_in();
        assert_eq!(t.font_size, 150);
        assert_eq!(t.font_size_label(), "150%");
        for _ in 0..20 {
            t.zoom_out();
        }
        assert_eq!(t.font_size, FONT_SIZE_MIN, "zooming out past the floor clamps");
        for _ in 0..20 {
            t.zoom_in();
        }
        assert_eq!(t.font_size, FONT_SIZE_MAX, "zooming in past the ceiling clamps");
    }

    #[test]
    fn the_line_height_steps_and_clamps() {
        let mut t = Typography {
            line_height: 150,
            ..Typography::default()
        };
        t.tighter();
        assert_eq!(t.line_height, 150 - LINE_HEIGHT_STEP);
        t.looser();
        assert_eq!(t.line_height, 150);
        // 105 hundredths is 1.05, not 1.5: the leading zero is kept.
        assert_eq!(Typography { line_height: 105, ..t }.line_height_label(), "1.05");
        for _ in 0..20 {
            t.tighter();
        }
        assert_eq!(t.line_height, LINE_HEIGHT_MIN);
        assert_eq!(t.line_height_label(), "1.00");
        for _ in 0..20 {
            t.looser();
        }
        assert_eq!(t.line_height, LINE_HEIGHT_MAX);
    }

    #[test]
    fn the_page_margins_step_and_clamp() {
        let mut t = Typography {
            page_margins: 150,
            ..Typography::default()
        };
        t.narrower();
        assert_eq!(t.page_margins, 150 - PAGE_MARGINS_STEP);
        t.wider();
        assert_eq!(t.page_margins, 150);
        assert_eq!(t.page_margins_label(), "1.50");
        for _ in 0..20 {
            t.narrower();
        }
        assert_eq!(t.page_margins, PAGE_MARGINS_MIN);
        for _ in 0..20 {
            t.wider();
        }
        assert_eq!(t.page_margins, PAGE_MARGINS_MAX);
    }

    #[test]
    fn the_measure_steps_and_clamps() {
        let mut t = Typography::default();
        t.shorter();
        assert_eq!(t.max_line_length, 70 - MAX_LINE_LENGTH_STEP);
        t.longer();
        assert_eq!(t.max_line_length, 70);
        assert_eq!(t.max_line_length_label(), "70");
        for _ in 0..20 {
            t.shorter();
        }
        assert_eq!(t.max_line_length, MAX_LINE_LENGTH_MIN);
        for _ in 0..20 {
            t.longer();
        }
        assert_eq!(t.max_line_length, MAX_LINE_LENGTH_MAX);
    }
}
