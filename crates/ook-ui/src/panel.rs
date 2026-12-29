//! The reading settings panel (#203, GLOSSARY **Reading settings panel**): the header's "Aa"
//! button (decisions 1 and 2 on #201) opens a rune-kit popover below it, built as the ToC's is:
//! the same outside-press scrim, our own Escape, and a list that scrolls within the page's
//! height. The page stays in view beside and below it, so a change shows as it's made. It's a
//! **surface** (ADR-0005 rule 1): it takes every press on its area, its scrim takes the presses
//! beside it (closing it, and nothing else), and while it's open the turn keys turn nothing. It
//! and the ToC are never open together. Its surface is glass (#318 §5): a real blur of the page
//! under it, opaque paper under Reduce Transparency ([`popover_glass`]).
//!
//! It holds the **shared reading controls** (#318 §6, [`controls`]: the same component as the
//! Settings screen's Reader theme): the Theme picker (Day, Sepia, Night), the Font picker
//! (Publisher, Old style, Modern, Sans, Humanist: #205, ook-reader's labels in the UI font), and
//! the four typography steppers (#204, [`stepper`](crate::stepper)): Font size, Line height,
//! Margins and Line length, each a label and a washed capsule of one width, so their ends line
//! up, and a picker's chevron sits on the axis of a stepper's +. A listbox is a modal of its own
//! over the panel: Escape or a press outside closes the listbox first, then the panel
//! (`escape_closes_listbox_then_panel`).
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
use rune::{Color, El, Icon, Key, KeyEvent, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Placement, SelectOption, SelectState, headless, popover};

use crate::prompt_template::{self, Which};
use crate::stepper::{SETTINGS, stepper};
use crate::theme::{FOCUS_RING, ink, popover_glass, roles};
use crate::{State, choose_theme, choose_typography, turn_delta};

/// The "Aa" button's glyph (fog: decision 2 on #201): a capital A and a small a, drawn as
/// strokes (an SVG `<text>` would need a font the icon renderer doesn't have).
pub(crate) static TEXT_STYLE: Icon = Icon {
    name: "ook-text-style",
    view: 16.0,
    body: r#"<path d="M1.5 13L5.25 3L9 13M2.9 9.5H7.6M14.5 8.2V13M14.5 10.4C14.5 9 13.6 8.2 12.4 8.2C11.2 8.2 10.3 9.2 10.3 10.6C10.3 12 11.2 13 12.4 13C13.6 13 14.5 12.1 14.5 10.8" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The panel's width (#318 §5): it fits an iPhone's in portrait (390 pt), with room either side.
pub(crate) const PANEL_WIDTH: f32 = 300.0;
/// How far the panel sits below its button (the ToC's gap).
const PANEL_GAP: f32 = 8.0;
/// The panel's padding, round its rows (#339): the study's `dialog` padding, 24, and 18 in a
/// narrower window (`max-width: 700px`, which includes 700), so the controls sit that far in from the glass's rim.
const PANEL_PAD: f32 = 24.0;
const PANEL_PAD_COMPACT: f32 = 18.0;
const PANEL_COMPACT: f32 = 700.0;

/// [`PANEL_PAD`] in a window `window_width` wide.
fn panel_pad(window_width: f32) -> f32 {
    if window_width <= PANEL_COMPACT {
        PANEL_PAD_COMPACT
    } else {
        PANEL_PAD
    }
}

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
/// `layer` after the panel, so they're over it. Under Reduce Transparency (`reduced`) the panel
/// and its listboxes are opaque.
pub(crate) fn settings_el(s: &State, max_height: f32, window_width: f32, reduced: bool, layer: &mut Vec<El>) -> El {
    let trigger = crate::chrome_button(s, &TEXT_STYLE, "Reading settings")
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
        .build(s.kit())
        .radius(crate::CHROME_BUTTON / 2.0)
        .key("chrome-settings");
    let mut panel = crate::glass_popover("reading-settings", trigger, PANEL_WIDTH, PANEL_GAP)
        .open(s.panel_open)
        .label("Reading settings")
        // A press outside (the scrim) closes it. Escape is `panel_key`'s, as the ToC's is.
        .on_close_tx(|s: &mut State, tx: &mut Tx| {
            close(s, tx);
        });
    let mut listbox = Vec::new();
    let pad = panel_pad(window_width);
    if s.panel_open {
        panel = panel.child(
            popover_glass(
                col()
                    .key("reading-settings-glass")
                    // Keyed for tests only: no node of its own to a screen reader.
                    .role("none")
                    .w_full()
                    .max_h(max_height)
                    .min_h(0.0)
                    .shrink()
                    .padding(pad),
                s.theme(),
                reduced,
            )
            // As the ToC's: the glass column's `shrink` takes the padding off the list's height.
            .child(rows(
                s,
                max_height,
                window_width <= PANEL_COMPACT,
                reduced,
                &mut listbox,
            )),
        );
    }
    let panel = panel.build(s.kit(), layer);
    layer.extend(listbox);
    panel
}

/// The panel's rows, scrolling inside `max_height`: the controls, with the panel's keys.
fn rows(s: &State, max_height: f32, compact: bool, reduced: bool, layer: &mut Vec<El>) -> El {
    // With focus elsewhere (nothing in the panel has it as it opens), the key layer hears
    // keys before anything else; with focus on a control, the control has them first (Space
    // and Return open the picker) and the rest come here.
    let mut list = controls(
        s,
        "panel",
        (ControlWidth::Fixed(AA_CONTROL), Rows::Panel),
        reduced,
        layer,
    );
    if prompt_template::book_has_template(s) {
        // 18 below the last stepper, as Settings' groups sit apart (#318 §9).
        list = list.child(prompt_template::group(s, Which::Book, compact, reduced).mt(18.0 - 8.0));
    }
    let list = list.key_layer(panel_key).on_key(panel_key);
    popover::fit_scroll(list).max_h(max_height.max(0.0))
}

/// The six controls' capsule (#318 §6): 44 pt high with round ends, the same for the two pickers
/// and the four steppers, so their leading and trailing edges line up.
pub(crate) const CAPSULE: f32 = 44.0;
/// The capsule's width in the Aa panel and a compact Settings row (#318 §6: about 148).
pub(crate) const AA_CONTROL: f32 = 148.0;
/// A picker's text inset from its leading end (#318 §6).
const PICKER_INSET: f32 = 18.0;
/// A picker's chevron and a stepper's − and + (#318 §6: 18 pt). Each sits in a 44 pt box at its
/// capsule's end, so its centre is 22 pt in: one axis for the chevron and the +.
pub(crate) const GLYPH: f32 = 18.0;

/// The pickers' chevron (#318 §6): 18 pt with a 2 pt stroke, drawn in the accent. Our own, as
/// rune-kit's `Select` draws its own 16 pt in a 20 pt box, muted, with a 6 pt trailing pad.
static CHEVRON: Icon = Icon {
    name: "ook-chevron-down",
    view: 18.0,
    body: r#"<path d="M4.5 7L9 11.5L13.5 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// How wide the six capsules are: a fixed column (the Aa panel, a compact Settings row), or 45 %
/// of a Settings row clamped to 150–218 (#318 §6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ControlWidth {
    Fixed(f32),
    ShareOfRow,
}

impl ControlWidth {
    /// Sizes a capsule: every one of the six gets the same, so their ends line up.
    pub(crate) fn apply(self, el: El) -> El {
        match self {
            ControlWidth::Fixed(w) => el.w(w).shrink_by(0.0),
            ControlWidth::ShareOfRow => el.flex_basis_frac(0.45).min_w(150.0).max_w(218.0).shrink_by(0.0),
        }
    }
}

/// The capsule's wash, its hover and its press (#318 §6, the study's `--wash`): 6, 10 and 14 %
/// ink, translucent, so on the glass they tint what's under them as they do on the paper.
pub(crate) fn capsule_washes(theme: Theme) -> [Color; 3] {
    [0.06, 0.10, 0.14].map(|a| Color { a, ..ink(theme) })
}

/// The reading settings' controls, one component for the panel and the Settings screen's Reader
/// theme section (#206, #318 §6): Theme, Font, then the four steppers, each a label and a
/// capsule `width` wide at the row's trailing end. `name` keys the column (`<name>-list`) and the
/// two picker rows (`<name>-theme`, `<name>-font`); the listboxes go into `layer`, as glass
/// (opaque under Reduce Transparency, `reduced`).
pub(crate) fn controls(
    s: &State,
    name: &'static str,
    (width, rows): (ControlWidth, Rows),
    reduced: bool,
    layer: &mut Vec<El>,
) -> El {
    let theme = s.settings.theme;
    let options = Theme::ALL.iter().map(|t| SelectOption::new(t.slug(), t.label()));
    let theme_picker = picker(s, "theme", "Theme", (theme.slug(), theme.label()), width, false)
        .options(options)
        .open_state(&s.theme_select, |s: &mut State| &mut s.theme_select)
        .on_choose(|s: &mut State, slug: &str, tx: &mut Tx| choose_theme(s, Theme::from_slug(slug), tx));
    let theme_picker = with_listbox(s, theme_picker, width, reduced, layer);
    // A font change steps through the typography's path (#204): saved, a new layout key, a
    // restyle, the landing.
    let font = s.settings.typography.font_family;
    let options = FontFamily::ALL.iter().map(|f| SelectOption::new(f.slug(), f.label()));
    let font_picker = picker(s, "font", "Font", (font.slug(), font.label()), width, false)
        .options(options)
        .open_state(&s.font_select, |s: &mut State| &mut s.font_select)
        .on_choose(|s: &mut State, slug: &str, tx: &mut Tx| {
            let typography = Typography {
                font_family: FontFamily::from_slug(slug),
                ..s.settings.typography
            };
            choose_typography(s, typography, tx);
        });
    let font_picker = with_listbox(s, font_picker, width, reduced, layer);
    let list = [
        labelled_row(s, format!("{name}-theme"), "Theme", theme_picker, rows),
        labelled_row(s, format!("{name}-font"), "Font", font_picker, rows),
    ]
    .into_iter()
    .chain(SETTINGS.map(|setting| stepper(s, setting, width, rows)));
    match rows {
        Rows::Panel => col().key(format!("{name}-list")).w_full().gap(8.0).children(list),
        // Hairlines between the rows (the study's `.appearance .bar + .bar`): 13 % ink over the
        // group's glass.
        // Each hairline is the next row's top edge, inside its height (the study's border-box
        // `border-top`), so the rows stay `min_h` apart.
        Rows::Group { min_h } => {
            let rule = roles(s.theme()).rule;
            col()
                .key(format!("{name}-list"))
                .w_full()
                .children(list.enumerate().flat_map(|(i, row)| {
                    let line = (i > 0).then(|| {
                        el().key(format!("{name}-rule-{i}"))
                            .w_full()
                            .h(1.0)
                            .fill(rule)
                            .a11y_hidden()
                    });
                    let row = if i > 0 { row.min_h(min_h - 1.0) } else { row };
                    line.into_iter().chain([row])
                }))
        }
    }
}

/// How the six controls' rows sit: the Aa panel's, 8 apart, or Settings' group (#318 §9): rows
/// at least `min_h` high (74, 66 compact) with hairlines between and labels in medium.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Rows {
    Panel,
    Group { min_h: f32 },
}

/// A row of the six: its label, hidden from a screen reader (the control carries the name), then
/// the control at the trailing end, as `rows` sets them.
pub(crate) fn labelled_row(s: &State, key: String, label: &'static str, control: El, rows: Rows) -> El {
    let (min_h, weight) = match rows {
        Rows::Panel => (0.0, 400.0),
        Rows::Group { min_h } => (min_h, 500.0),
    };
    row()
        .key(key.clone())
        .w_full()
        .min_h(min_h)
        .gap(12.0)
        .items_center()
        .child(
            // Its own width (a test reads its type from it), cut short only if it must be.
            text(label)
                .key(format!("{key}-label"))
                .a11y_hidden()
                .font(TextStyle::new(15.0, weight))
                .color(ink(s.theme()))
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(control)
}

/// A picker (#318 §6): Rune's headless select (the native listbox's roles, keys, focus and
/// dismissal) on our own capsule, so the whole pill is one target and one accessibility element
/// (a combobox, its value the choice: `(id, label)` of `current`) and its chevron is only drawn:
/// 18 pt in the accent, centred in the last 44 pt, the text 18 pt in from the leading end. The
/// chat's model picker is one too (#325). A `disabled` one keeps its place, mutes to half (#318
/// §3) and doesn't open.
pub(crate) fn picker(
    s: &State,
    key: &'static str,
    label: &'static str,
    (id, shown): (&str, &str),
    width: ControlWidth,
    disabled: bool,
) -> headless::Select {
    let theme = s.theme();
    let r = roles(theme);
    let [wash, hover, pressed] = capsule_washes(theme);
    let capsule = width
        .apply(row())
        .h(CAPSULE)
        .radius(CAPSULE / 2.0)
        .pl(PICKER_INSET)
        .items_center()
        .fill(wash)
        .hover_fill(hover)
        .press_fill(pressed)
        // Increase Contrast's ink edge (#327): the wash alone holds no 3:1 on the glass.
        .border(1.0, r.strong_edge)
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
        .child(
            text(shown.to_owned())
                .key(format!("{key}-value"))
                .a11y_hidden()
                .font(TextStyle::new(15.0, 400.0))
                .color(r.ink)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(
            el().key(format!("{key}-chevron"))
                .size(CAPSULE, CAPSULE)
                .shrink_by(0.0)
                .center()
                .a11y_hidden()
                .child(icon(&CHEVRON, GLYPH).color(r.accent)),
        )
        .opacity(if disabled { 0.5 } else { 1.0 });
    headless::Select::new(key)
        .disabled(disabled)
        .current(Some(id))
        // The control's name; a screen reader reads the chosen option as its value.
        .label(label)
        .placement(Placement::BottomEnd)
        .gap(4.0)
        .emit_active_descendant(false)
        .trigger(capsule)
}

/// A listbox's padding round its rows (#339): the current option's tint sits this far from the
/// glass's rim. A row's text inset is 10 (it was 14 under a 4 pt padding), so the options' text
/// stays on the picker's own (18 in).
const LISTBOX_PAD: f32 = 8.0;
/// The listbox's tallest before it scrolls: five 44 pt rows (both lists, whole), their gaps and
/// its padding.
const LISTBOX_MAX: f32 = 5.0 * CAPSULE + 4.0 * 2.0 + 2.0 * LISTBOX_PAD;

/// Builds a picker, and while it's open its listbox into `layer`: glass over the panel or the
/// screen under it (a real blur, decision 5 on #318), its capsule's width, rows of 44 pt, the
/// current option tinted, in the accent ink and checked, the keyboard's option ringed. Options in
/// groups (the chat's models, under their providers) follow their group's name, quiet and small.
pub(crate) fn with_listbox(
    s: &State,
    select: headless::Select,
    width: ControlWidth,
    reduced: bool,
    layer: &mut Vec<El>,
) -> El {
    let theme = s.theme();
    let r = roles(theme);
    // As wide as its pill: the trigger's laid-out width (read only while open, as rune-kit's
    // `MenuWidth::apply_listbox` reads it), else the fixed column. A share of the row can't size
    // it: in the overlay a fraction resolves against the window, not the row.
    let trigger = format!("{}-trigger", select.key());
    let measured = select
        .is_open()
        .then(|| rune::memo::layout_with(&trigger, |[_, _, w, _]| w.to_bits()))
        .flatten()
        .map(f32::from_bits)
        .filter(|w| w.is_finite() && *w > 0.0);
    let fallback = match width {
        ControlWidth::Fixed(w) => w,
        ControlWidth::ShareOfRow => AA_CONTROL,
    };
    let surface = popover_glass(
        col()
            .w(measured.unwrap_or(fallback))
            .max_h(LISTBOX_MAX)
            .min_h(0.0)
            .shrink(),
        theme,
        reduced,
    );
    let [_, hover, _] = capsule_washes(theme);
    let (ink, accent_ink, current, focus, quiet) = (r.ink, r.accent_ink, r.current, r.focus, r.quiet);
    let edge = r.strong_edge;
    let key = select.key().to_owned();
    // Under Reduce Motion it shows and goes at once (#327): rune-kit's listbox fades in and out
    // otherwise (about a quarter of a second), and under Reduce Motion it still fades, with the
    // blur building up as it does (Apple: no animating into and out of blurs). Its surface goes
    // at once however it closes (a choice, Escape, a press outside), and the press that opens it
    // lands it whole, its rows too (they'd each take Rune's short entrance fade).
    let select = if s.reduced_motion.get() {
        select
            .transition(rune::Transition::none())
            .on_toggle_tx(|_: &mut State, tx: &mut Tx| tx.instant())
    } else {
        select
    };
    select
        .surface(surface)
        // On the options' text (10 in, the rows' own), above the rows it names.
        .render_group(move |i, name| {
            row()
                .key(format!("group{i}"))
                .pl(10.0)
                .pt(8.0)
                .pb(4.0)
                .child(text(name.to_owned()).font(TextStyle::new(13.0, 600.0)).color(quiet))
        })
        .rows_container(col().key("rows").padding(LISTBOX_PAD).gap(2.0).items_stretch())
        .render_option(move |opt| {
            let item = row()
                .h(CAPSULE)
                .pl(10.0)
                .pr(6.0)
                .gap(8.0)
                .items_center()
                .radius(18.0)
                // A wash over the row's own fill, so the current option keeps its tint under it.
                .hover(hover)
                // Keyboard focus is a ring inside the row, apart from the current option's tint.
                .focus_ring(FOCUS_RING.width, -FOCUS_RING.width, focus)
                .child(
                    text(opt.label.to_owned())
                        .key(format!("option-label-{}", opt.label))
                        .a11y_hidden()
                        .font(TextStyle::new(15.0, if opt.selected { 600.0 } else { 400.0 }))
                        .color(if opt.selected { accent_ink } else { ink })
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    icon(&rune_kit::glyphs::CHECK_SMALL, 14.0)
                        .color(accent_ink)
                        .opacity(if opt.selected { 1.0 } else { 0.0 })
                        .a11y_hidden(),
                );
            if opt.selected {
                let (content, option) = (format!("{key}-content"), format!("{key}-option-{}", opt.id));
                item.fill(current)
                    .border(1.0, edge)
                    // The ring is the keyboard's. In a listbox opened by a press, Rune rings the
                    // current option too since `003833fd`, as the list mounts, just before this:
                    // the option keeps the focus, without the ring (#440).
                    .on_mount(move |_: &mut State, tx: &mut Tx| {
                        if !tx.focus_visible() {
                            tx.focus_in(content.clone(), option.clone(), false);
                        }
                        tx.live_only();
                    })
            } else {
                item
            }
        })
        .build_with(layer, popover::fit_scroll)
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
/// (`popover::fit_scroll`), so the editor may now be under its bottom. Its top goes just below the
/// list's fading edge: a whole reveal of an editor taller than the room left (landscape, a small
/// phone: 88–132 pt against its 208) would show its bottom and hide its first lines (#262's review).
/// Typing further down, Rune keeps the caret in view. UIKit raises the keyboard after the focus
/// moved, so this, not the focus, is when to reveal. `poll` runs it every frame; it asks only on a
/// change.
pub(crate) fn reveal_above_keyboard(s: &mut State, tx: &mut Tx) {
    let keyboard = s.keyboard.get();
    if keyboard == s.keyboard_seen {
        return;
    }
    s.keyboard_seen = keyboard;
    if s.panel_open && keyboard > 0.0 && s.book_template.focused() {
        tx.scroll_key_to(Which::Book.field_key(), SCROLL_FADE);
    }
}

/// rune-kit's fade at a popover list's scrolling edges (`popover::fit_scroll`'s `FADE`), which a
/// revealed row stops clear of.
const SCROLL_FADE: f32 = 16.0;
