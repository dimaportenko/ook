//! The typography steppers (#204, #201's Rune table): our own, since rune-kit's `NumberField` is
//! an editable text field (a caret that blinks, the iOS keyboard) for values that only ever move
//! in steps. Each is two `IconButton`s (−, +) around the value as ook-reader shows it ("125%",
//! "1.40", "1.00", "70"), the row a `group` labelled with the setting. A button at its setting's
//! limit is disabled. Every release over an enabled button is one step: two quick taps step
//! twice. One component: the reading settings panel uses it, and so will the Settings screen
//! (#206).

use ook_core::Typography;
use ook_core::settings::{
    FONT_SIZE_MAX, FONT_SIZE_MIN, LINE_HEIGHT_MAX, LINE_HEIGHT_MIN, MAX_LINE_LENGTH_MAX, MAX_LINE_LENGTH_MIN,
    PAGE_MARGINS_MAX, PAGE_MARGINS_MIN,
};
use rune::{Align, El, Icon, TextStyle, Tx, el, icon, row, text};
use rune_kit::glyphs;

use crate::panel::{CAPSULE, ControlWidth, GLYPH, Rows, capsule_washes, labelled_row};
use crate::theme::{FOCUS_RING, roles};
use crate::{State, choose_typography};

/// One of the four numbers a stepper steps.
#[derive(Clone, Copy)]
pub(crate) struct Setting {
    /// Its keys' stem: `font-size` (`stepper-font-size`, `font-size-down`, `font-size-up`,
    /// `font-size-value`).
    pub(crate) key: &'static str,
    /// Its name, as the row's label: "Font size".
    pub(crate) name: &'static str,
    /// The buttons' labels.
    decrease: &'static str,
    increase: &'static str,
    value: fn(&Typography) -> u16,
    min: u16,
    max: u16,
    shown: fn(&Typography) -> String,
    down: fn(&mut Typography),
    up: fn(&mut Typography),
}

/// The four, in ook-reader's order.
pub(crate) const SETTINGS: [Setting; 4] = [
    Setting {
        key: "font-size",
        name: "Font size",
        decrease: "Decrease font size",
        increase: "Increase font size",
        value: |t| t.font_size,
        min: FONT_SIZE_MIN,
        max: FONT_SIZE_MAX,
        shown: Typography::font_size_label,
        down: Typography::zoom_out,
        up: Typography::zoom_in,
    },
    Setting {
        key: "line-height",
        name: "Line height",
        decrease: "Decrease line height",
        increase: "Increase line height",
        value: |t| t.line_height,
        min: LINE_HEIGHT_MIN,
        max: LINE_HEIGHT_MAX,
        shown: Typography::line_height_label,
        down: Typography::tighter,
        up: Typography::looser,
    },
    Setting {
        key: "margins",
        name: "Margins",
        decrease: "Decrease margins",
        increase: "Increase margins",
        value: |t| t.page_margins,
        min: PAGE_MARGINS_MIN,
        max: PAGE_MARGINS_MAX,
        shown: Typography::page_margins_label,
        down: Typography::narrower,
        up: Typography::wider,
    },
    Setting {
        key: "line-length",
        name: "Line length",
        decrease: "Decrease line length",
        increase: "Increase line length",
        value: |t| t.max_line_length,
        min: MAX_LINE_LENGTH_MIN,
        max: MAX_LINE_LENGTH_MAX,
        shown: Typography::max_line_length_label,
        down: Typography::shorter,
        up: Typography::longer,
    },
];

/// `setting`'s stepper over the reader's typography (#318 §6): its name, then a washed capsule
/// `width` wide (the pickers' width, so the six line up) holding a 44 pt − at its leading end, the
/// value centred in tabular figures, and a 44 pt + at its trailing end, whose glyph's centre is
/// on the pickers' chevron axis. Only the end at its limit is disabled, dimmed to half. Its row
/// sits as `rows` sets it.
pub(crate) fn stepper(s: &State, setting: Setting, width: ControlWidth, rows: Rows) -> El {
    let (theme, typography) = (s.theme(), s.settings.typography);
    let r = roles(theme);
    let [wash, hover, pressed] = capsule_washes(theme);
    let value = (setting.value)(&typography);
    let button = |glyph: &'static Icon, label: &str, at_limit: bool, step: fn(&mut Typography)| {
        let end = el()
            .size(CAPSULE, CAPSULE)
            .shrink_by(0.0)
            .radius(CAPSULE / 2.0)
            .center()
            .hover_fill(hover)
            .press_fill(pressed)
            .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
            .child(icon(glyph, GLYPH).color(r.accent).a11y_hidden());
        rune_kit::headless::Button::new(if at_limit { end.layer_opacity(0.5) } else { end })
            .label(label)
            .disabled(at_limit)
            // A step from the typography as it is at the press: two presses in one frame make two.
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let mut typography = s.settings.typography;
                step(&mut typography);
                choose_typography(s, typography, tx);
            })
            .build()
    };
    let capsule = width
        .apply(row())
        .key(format!("stepper-{}-capsule", setting.key))
        // Keyed for tests only: the row is the stepper's group to a screen reader.
        .role("none")
        .h(CAPSULE)
        .radius(CAPSULE / 2.0)
        .items_center()
        .fill(wash)
        // Increase Contrast's ink edge (#327), as the pickers'.
        .border(1.0, r.strong_edge)
        .child(
            button(&glyphs::MINUS, setting.decrease, value <= setting.min, setting.down)
                .key(format!("{}-down", setting.key)),
        )
        .child(
            text((setting.shown)(&typography))
                .key(format!("{}-value", setting.key))
                .font(TextStyle::new(15.0, 400.0))
                .font_features([(*b"tnum", 1)])
                .color(r.ink)
                .grow(1.0)
                .shrink()
                .align(Align::Center),
        )
        .child(
            button(&glyphs::PLUS, setting.increase, value >= setting.max, setting.up)
                .key(format!("{}-up", setting.key)),
        );
    labelled_row(s, format!("stepper-{}", setting.key), setting.name, capsule, rows)
        .role("group")
        .label(setting.name)
}
