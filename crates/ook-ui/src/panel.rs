//! The reading settings panel (#203, GLOSSARY **Reading settings panel**): the header's "Aa"
//! button (decisions 1 and 2 on #201) opens a rune-kit popover below it, built as the ToC's is:
//! the same outside-press scrim, our own Escape, and a list that scrolls within the page's
//! height. The page stays in view beside and below it, so a change shows as it's made. It's a
//! **surface** (ADR-0005 rule 1): it takes every press on its area, its scrim takes the presses
//! beside it (closing it, and nothing else), and while it's open the turn keys turn nothing. It
//! and the ToC are never open together.
//!
//! It holds the Theme picker, a rune-kit `Select` (Day, Sepia, Night), the Font picker, another
//! (Publisher, Old style, Modern, Sans, Humanist: #205, ook-reader's labels in the UI font), and
//! the four typography steppers (#204, [`stepper`](crate::stepper)): Font size, Line height,
//! Margins and Line length. A listbox is a modal of its own over the panel: Escape or a press
//! outside closes the listbox first, then the panel (`escape_closes_listbox_then_panel`).
//!
//! For a library book, a **This book** group follows (#249, decision 6 on #244, as ook-reader's
//! drawer): the book's **prompt template** editor ([`prompt_template`](crate::prompt_template)),
//! *Following global* until the reader edits it, with **Use global**. A loose book has no row to keep
//! one in, so no group. Its editor saves as the global one does (decision 5), and closing the panel,
//! by Escape, the scrim or the "Aa" button, saves first. While it has the focus it sees its keys
//! before the panel's key layer: Space, the arrows and Page Up/Down edit or move the caret, or do
//! nothing, and never turn the page (ADR-0005's #249 addendum). On the iPhone the list ends above
//! the software keyboard (rune-kit fits it), and the editor is revealed in it
//! ([`reveal_above_keyboard`]).

use ook_core::{Choice, FontFamily, Theme, Typography};
use rune::{El, Icon, Key, KeyEvent, TextStyle, Tx, col, row, text};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Placement, Popover, Select, SelectAppearance, SelectOption,
    SelectState, popover,
};

use crate::prompt_template::{self, Which};
use crate::stepper::{SETTINGS, stepper};
use crate::theme::{ink, paper};
use crate::{State, choose_theme, choose_typography, turn_delta};

/// The "Aa" button's glyph (fog: decision 2 on #201): a capital A and a small a, drawn as
/// strokes (an SVG `<text>` would need a font the icon renderer doesn't have).
static TEXT_STYLE: Icon = Icon {
    name: "ook-text-style",
    view: 16.0,
    body: r#"<path d="M1.5 13L5.25 3L9 13M2.9 9.5H7.6M14.5 8.2V13M14.5 10.4C14.5 9 13.6 8.2 12.4 8.2C11.2 8.2 10.3 9.2 10.3 10.6C10.3 12 11.2 13 12.4 13C13.6 13 14.5 12.1 14.5 10.8" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The panel's width: it fits an iPhone's in portrait (390 pt), with room either side (fog).
pub(crate) const PANEL_WIDTH: f32 = 300.0;
/// How far the panel sits below its button (the ToC's gap).
const PANEL_GAP: f32 = 8.0;
/// The width of a row's label column, so the controls line up.
const LABEL_WIDTH: f32 = 96.0;

/// Closes the panel, and its listboxes with it, saving a book template edit that waits first (the
/// editor goes with the panel, and Rune calls no blur for a field removed while focused). No
/// headless test reaches the two listbox resets: while a listbox is open Rune's modal takes every
/// press, key and screen-reader action outside it and closes the listbox itself first (#213's
/// review). They're kept so a panel never reopens on a listbox left open.
pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    prompt_template::flush(s, Which::Book, tx);
    s.panel_open = false;
    s.theme_select = SelectState::new();
    s.font_select = SelectState::new();
    // At once, as the ToC closes: by whatever closed it (a key in its editor too).
    tx.instant();
}

/// The "Aa" button, and the panel below it into `layer` while it's open, its list capped to
/// `max_height` (the page's height less a gap above and below). The pickers' listboxes go into
/// `layer` after the panel, so they're over it.
pub(crate) fn settings_el(s: &State, max_height: f32, layer: &mut Vec<El>) -> El {
    let (theme, kit) = (s.theme(), s.kit());
    let trigger = IconButton::new(&TEXT_STYLE)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::ExtraLarge)
        .label("Reading settings")
        .on_press(|s: &mut State, tx: &mut Tx| {
            let open = !s.panel_open;
            close(s, tx);
            s.panel_open = open;
            // Never both: one surface is in charge of the keys and the taps.
            if open {
                s.toc_open = false;
                // The book's template as it is now: the global one may have changed since.
                prompt_template::opened(s, Which::Book);
            }
            tx.instant();
        })
        .build(kit)
        .key("chrome-settings");
    let mut panel = Popover::new("reading-settings")
        .trigger(trigger)
        .open(s.panel_open)
        .label("Reading settings")
        .placement(Placement::BottomEnd)
        .gutter(PANEL_GAP)
        .padding(12.0)
        .width(PANEL_WIDTH)
        // On the paper, as the chrome is; its border and shadow lift it off the page.
        .surface_fill(paper(theme))
        // A press outside (the scrim) closes it. Escape is `panel_key`'s, as the ToC's is.
        .on_close_tx(|s: &mut State, tx: &mut Tx| {
            close(s, tx);
        });
    let mut listbox = Vec::new();
    if s.panel_open {
        panel = panel.child(rows(s, max_height, &mut listbox));
    }
    let panel = panel.build(kit, layer);
    layer.extend(listbox);
    panel
}

/// The panel's rows, scrolling inside `max_height`: the controls, with the panel's keys.
fn rows(s: &State, max_height: f32, layer: &mut Vec<El>) -> El {
    // With focus elsewhere (nothing in the panel has it as it opens), the key layer hears
    // keys before anything else; with focus on a control, the control has them first (Space
    // and Return open the picker) and the rest come here.
    let mut list = controls(s, "panel", layer);
    if prompt_template::book_has_template(s) {
        list = list.child(prompt_template::group(s, Which::Book));
    }
    let list = list.key_layer(panel_key).on_key(panel_key);
    popover::fit_scroll(list)
        .max_h(max_height)
        // The viewport, keyed for the editor's reveal above the keyboard to read its room.
        .key(PANEL_SCROLL)
}

/// The reading settings' controls, one component for the panel and the Settings screen's Reader
/// theme section (#206): Theme, Font, then the four steppers. `name` keys the column
/// (`<name>-list`) and the two picker rows (`<name>-theme`, `<name>-font`); the listboxes go into
/// `layer`.
pub(crate) fn controls(s: &State, name: &'static str, layer: &mut Vec<El>) -> El {
    let options = Theme::ALL.iter().map(|t| SelectOption::new(t.slug(), t.label()));
    let theme_picker = Select::options("theme", options)
        .current(Some(s.settings.theme.slug()))
        // The control's name; a screen reader reads the chosen theme as its value.
        .label("Theme")
        .appearance(SelectAppearance::Field)
        .fill()
        .open_state(&s.theme_select, |s: &mut State| &mut s.theme_select)
        .on_choose(|s: &mut State, slug: &str, tx: &mut Tx| choose_theme(s, Theme::from_slug(slug), tx))
        .build(s.kit(), layer);
    // A font change steps through the typography's path (#204): saved, a new layout key, a
    // restyle, the landing.
    let options = FontFamily::ALL.iter().map(|f| SelectOption::new(f.slug(), f.label()));
    let font_picker = Select::options("font", options)
        .current(Some(s.settings.typography.font_family.slug()))
        .label("Font")
        .appearance(SelectAppearance::Field)
        .fill()
        .open_state(&s.font_select, |s: &mut State| &mut s.font_select)
        .on_choose(|s: &mut State, slug: &str, tx: &mut Tx| {
            let typography = Typography {
                font_family: FontFamily::from_slug(slug),
                ..s.settings.typography
            };
            choose_typography(s, typography, tx);
        })
        .build(s.kit(), layer);
    col()
        .key(format!("{name}-list"))
        .w_full()
        .gap(8.0)
        .child(picker_row(s, format!("{name}-theme"), "Theme", theme_picker))
        .child(picker_row(s, format!("{name}-font"), "Font", font_picker))
        .children(SETTINGS.map(|setting| stepper(s, setting, LABEL_WIDTH)))
}

/// A picker's row: its label, hidden from a screen reader (the picker carries the name), and the
/// picker.
fn picker_row(s: &State, key: String, label: &'static str, picker: El) -> El {
    row()
        .key(key)
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(label)
                .a11y_hidden()
                .font(TextStyle::new(15.0, 400.0))
                .color(ink(s.theme()))
                .w(LABEL_WIDTH),
        )
        .child(picker)
}

/// A key while the panel is open: Escape closes it, and the page-turn keys stay here and turn
/// nothing (ADR-0005 rule 1, as the ToC's). An open listbox is a modal above the panel: it takes
/// its own Escape first.
pub(crate) fn panel_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        close(s, tx);
        return true;
    }
    turn_delta(ev).is_some()
}

/// Reveals the panel's focused book template editor in the panel's list when the software keyboard
/// comes up or changes height (iPhone, #249): rune-kit's popover fits the list above the keyboard
/// (`popover::fit_scroll`), so the editor may now be under its bottom, or taller than the list's
/// room, when its top is what's shown. UIKit raises the keyboard
/// after the focus moved, so this, not the focus, is when to reveal. `poll` runs it every frame; it
/// asks only on a change.
pub(crate) fn reveal_above_keyboard(s: &mut State, tx: &mut Tx) {
    let keyboard = s.keyboard.get();
    if keyboard == s.keyboard_seen {
        return;
    }
    s.keyboard_seen = keyboard;
    if s.panel_open && keyboard > 0.0 && s.book_template.focused() {
        // Read the list's room once this frame's layout has it: the keyboard just shrank it.
        tx.read_layout(PANEL_SCROLL, |s: &mut State, room: Option<[f32; 4]>, tx: &mut Tx| {
            let field = Which::Book.field_key();
            let room = room.map_or(0.0, |[_, _, _, h]| h);
            // Taller than the room (landscape, a small phone: #262's review), revealing it whole
            // would show its bottom and hide its first lines: show its top instead, just below
            // the list's fading edge. Typing further down, Rune keeps the caret in view.
            if s.book_template.height() > room - 2.0 * SCROLL_FADE {
                tx.scroll_key_to(field, SCROLL_FADE);
            } else {
                tx.scroll_into_view(field);
            }
        });
    }
}

/// rune-kit's fade at a popover list's scrolling edges (`popover::fit_scroll`'s `FADE`), which a
/// revealed row stops clear of.
const SCROLL_FADE: f32 = 16.0;

/// The panel list's scroll viewport (rune-kit keys it `scroll`; ours is unique in the window).
const PANEL_SCROLL: &str = "panel-scroll";
