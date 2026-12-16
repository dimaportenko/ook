//! The Settings screen (#206, GLOSSARY **Screen**): a third screen that replaces the library as
//! the book view does, reached from the gear in the library's header, with a back button to the
//! library. It follows the theme (#203), as every screen does.
//!
//! Its sections are ook-reader's (`settings_screen.rs`, decision 6 on #201): "Reader theme", the
//! same controls the "Aa" panel has, as one component ([`panel::controls`](crate::panel)), so a
//! change applies and is saved exactly as from the panel; and "Acknowledgements" (#170), the
//! generated third-party notices. Slice 10 put "AI" between them (#246, [`ai_settings`]): each
//! provider's API key, read from the keychain off the UI thread when the section opens, then the
//! global prompt template (#248, [`prompt_template`]). On a wide window the sections are a
//! sidebar beside the open one's content. On a narrow one (the iPhone) they're a list that opens
//! one section, with a back button to the list.
//!
//! The notices are `NOTICES.txt` (`just notices`), built in with `include_str!`. They run to
//! hundreds of kilobytes, so the section shows them as virtual rows: one row per paragraph, and
//! only those near the viewport are laid out. The rows are selectable text of one selection group.

use std::cell::Cell;
use std::sync::OnceLock;

use rune::{Align, Cx, El, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, glyphs};

use crate::State;
use crate::ai_settings;
use crate::panel::{self, ControlWidth};
use crate::prompt_template;
use crate::theme::{folio, ink, paper, quiet, toc_current, toc_hover};

/// The third-party notices: the file `just notices` writes, shown in Acknowledgements and carried
/// in both apps' bundles. The guard (`tests/app/notices.rs`) reads this against the crates the apps
/// ship, the bundled fonts and the hyphenation patterns.
pub const NOTICES: &str = include_str!("../NOTICES.txt");

/// A section of the Settings screen, in the order they're listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    /// The reading settings' controls. The screen opens on it.
    #[default]
    ReaderTheme,
    /// Each provider's API key (#246).
    Ai,
    /// The third-party notices (#170).
    Acknowledgements,
}

impl Section {
    /// Every section, in order.
    pub(crate) const ALL: [Section; 3] = [Section::ReaderTheme, Section::Ai, Section::Acknowledgements];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Section::ReaderTheme => "Reader theme",
            Section::Ai => "AI",
            Section::Acknowledgements => "Acknowledgements",
        }
    }

    /// The stem of its keys: `section-<stem>` for its entry in the list.
    fn stem(self) -> &'static str {
        match self {
            Section::ReaderTheme => "reader-theme",
            Section::Ai => "ai",
            Section::Acknowledgements => "acknowledgements",
        }
    }
}

/// The Settings screen's state, `Some` in `State` while it's the screen.
#[derive(Default)]
pub(crate) struct Screen {
    /// The section the reader chose. `None` shows a narrow window's list; a wide window shows the
    /// default section then.
    chosen: Option<Section>,
    /// Whether the window was narrow when the view last ran, for Escape and the back button
    /// (the handlers have no window size).
    narrow: Cell<bool>,
}

/// Narrower than this the sections are a list that opens one at a time (ook-reader's `40rem`).
const NARROW: f32 = 640.0;
/// The header row's height, as the library's.
const HEADER: f32 = 44.0;
/// The sidebar's width on a wide window (ook-reader's `14rem`).
const SIDEBAR: f32 = 224.0;
/// The reader theme controls' widest extent (ook-reader's `36rem` is wider than a stepper needs).
const CONTROLS_WIDTH: f32 = 420.0;
/// A section's entry in the list: a comfortable touch target.
const ENTRY: f32 = 44.0;
/// The page's margin.
const PAD: f32 = 16.0;

/// The gear's glyph (fog): a ring, a hub and eight teeth, drawn as strokes.
static GEAR: Icon = Icon {
    name: "ook-gear",
    view: 16.0,
    body: r#"<path d="M8 3.8A4.2 4.2 0 1 0 8 12.2A4.2 4.2 0 1 0 8 3.8ZM8 6.4A1.6 1.6 0 1 0 8 9.6A1.6 1.6 0 1 0 8 6.4ZM12.6 8L14.6 8M11.25 11.25L12.67 12.67M8 12.6L8 14.6M4.75 11.25L3.33 12.67M3.4 8L1.4 8M4.75 4.75L3.33 3.33M8 3.4L8 1.4M11.25 4.75L12.67 3.33" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The library header's Settings button: a gear, labelled "Settings".
pub(crate) fn gear_button(kit: &rune_kit::Kit) -> El {
    IconButton::new(&GEAR)
        .variant(IconButtonVariant::Ghost)
        // The header's own height: a touch target (the chrome's buttons are this size).
        .control_size(ControlSize::ExtraLarge)
        .label("Settings")
        .on_press(crate::library::open_settings)
        .build(kit)
        .key("library-settings")
}

/// Opens the Settings screen, on its default section.
pub(crate) fn open(s: &mut State) {
    s.settings_screen = Some(Screen::default());
}

/// The `--snap --scene settings…` scenes: the library, then the Settings screen with `chosen` open.
pub(crate) fn scene(s: &mut State, chosen: Option<Section>) {
    crate::library::show(s);
    s.settings_screen = Some(Screen {
        chosen,
        narrow: Cell::new(false),
    });
    if chosen == Some(Section::Ai) {
        ai_settings::opened(s);
        prompt_template::opened(s, prompt_template::Which::Global);
    }
}

/// Opens `section`: the AI section asks the keychain where the key stands as it opens, the only
/// time anything reads it before chat (decision 9 on #244), and reads the prompt template. A
/// template edit still waiting is saved first: the editor goes with the section it's in, and a
/// field removed from the view never hears its blur.
fn choose(s: &mut State, section: Section, tx: &mut Tx) {
    prompt_template::flush(s, prompt_template::Which::Global, tx);
    let Some(screen) = &mut s.settings_screen else { return };
    let again = screen.chosen == Some(section) && !screen.narrow.get();
    screen.chosen = Some(section);
    if section == Section::Ai && !again {
        ai_settings::opened(s);
        prompt_template::opened(s, prompt_template::Which::Global);
    }
}

/// Back to the library. The pickers' listboxes need no reset here: while one is open, Rune's modal
/// takes every press, key and screen-reader action outside it and closes the listbox itself first
/// (`back_closes_only_an_open_listbox_first`), so the screen is never left with one open.
pub(crate) fn close(s: &mut State) {
    s.settings_screen = None;
}

/// One step back: a narrow window's open section goes back to the list, anything else back to
/// the library.
pub(crate) fn back(s: &mut State, tx: &mut Tx) {
    // A typed key that wasn't saved is dropped, never written (#244's input rows); a template edit
    // still waiting is saved (decision 5): the editor goes, and a field removed from the view never
    // hears its blur.
    ai_settings::clear_draft(s);
    prompt_template::flush(s, prompt_template::Which::Global, tx);
    let Some(screen) = &mut s.settings_screen else { return };
    if screen.narrow.get() && screen.chosen.is_some() {
        screen.chosen = None;
    } else {
        close(s);
    }
    tx.instant();
}

/// A key on the Settings screen when nothing has taken it: Escape goes one step back, as the back
/// button does. (An open picker's listbox takes the first Escape itself, as a surface.) Returns
/// whether it was used.
pub(crate) fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        back(s, tx);
        return true;
    }
    false
}

/// The Settings screen: the header, then the sections, inside the safe area with the paper
/// filling the whole view.
pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    // Below the macOS window's own controls, as the library is (#78).
    let band = crate::top_band(cx);
    let (window_width, _) = cx.window_size();
    let narrow = window_width < NARROW;
    let (theme, kit) = (s.theme(), s.kit());
    let screen = s.settings_screen.as_ref().expect("the Settings screen is the screen");
    screen.narrow.set(narrow);
    let chosen = screen.chosen;
    // A narrow window with no section chosen shows the list; any other shows a section.
    let list = narrow && chosen.is_none();
    let current = chosen.unwrap_or_default();
    // Back goes to the list from a section on a narrow window, else to the library.
    let to_list = narrow && chosen.is_some();

    let mut header = row()
        .key("settings-header")
        .w_full()
        .h(HEADER)
        .pl(PAD - 8.0)
        .pr(PAD)
        .gap(8.0)
        .items_center()
        .child(
            IconButton::new(&glyphs::CHEVRON_LEFT)
                .variant(IconButtonVariant::Ghost)
                // A touch target, as the chrome's Close and the gear are.
                .control_size(ControlSize::ExtraLarge)
                .label(if to_list { "Back to settings" } else { "Back to library" })
                .on_press(back)
                .build(kit)
                .key("settings-back"),
        )
        .child(
            text("Settings")
                .key("settings-title")
                .role("heading")
                .level(1)
                .font(TextStyle::new(17.0, 600.0))
                .color(ink(theme))
                .grow(1.0),
        );
    if let Some(stamp) = s.services.build_stamp {
        header = header.child(
            text(stamp)
                .key("build-stamp")
                .font(TextStyle::new(10.0, 400.0))
                .color(folio(theme)),
        );
    }

    // The listboxes of the Reader theme controls go over everything, as glass (opaque under
    // Reduce Transparency). The controls take 45 % of a row, 148 on a narrow window (#318 §6).
    let mut layer = Vec::new();
    let look = (
        if narrow {
            ControlWidth::Fixed(panel::AA_CONTROL)
        } else {
            ControlWidth::ShareOfRow
        },
        cx.system_reduced_transparency(),
    );
    let body = if list {
        section_list(s)
    } else if narrow {
        content(s, current, look, &mut layer)
    } else {
        row()
            .key("settings-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(PAD)
            .px(PAD)
            .child(sidebar(s, current))
            .child(content(s, current, look, &mut layer))
    };
    let screen = col()
        .key("settings")
        .role("main")
        .label("Settings")
        .pin(Some(left), Some(top + band), Some(right), Some(bottom))
        .min_h(0.0)
        .child(header)
        .child(body);
    el().key("settings-screen")
        .w_full()
        .h_full()
        .fill(paper(theme))
        .child(screen)
        .children(layer)
}

/// The sections as a sidebar, the open one marked.
fn sidebar(s: &State, current: Section) -> El {
    let theme = s.theme();
    col()
        .key("settings-sidebar")
        .role("navigation")
        .label("Settings sections")
        .w(SIDEBAR)
        .gap(4.0)
        .children(Section::ALL.map(|section| {
            let mut entry = entry(section, theme, false);
            if section == current {
                entry = entry.current(rune::Current::Page).fill(toc_current(theme));
            }
            entry
        }))
}

/// The sections as a list on a rounded surface, each with a chevron: a narrow window's way in.
fn section_list(s: &State) -> El {
    let theme = s.theme();
    let entries = Section::ALL.iter().enumerate().flat_map(|(i, &section)| {
        let mut parts = Vec::new();
        if i > 0 {
            parts.push(
                el().key(format!("divider-{}", section.stem()))
                    .w_full()
                    .h(1.0)
                    .fill(toc_hover(theme))
                    .a11y_hidden(),
            );
        }
        parts.push(entry(section, theme, true));
        parts
    });
    col()
        .key("settings-list")
        .role("navigation")
        .label("Settings sections")
        .w_full()
        .px(PAD)
        .child(
            col()
                .w_full()
                .radius(12.0)
                .fill(toc_current(theme))
                .px(PAD)
                .children(entries),
        )
}

/// One section's entry: its label (and a chevron in the list); a press opens it.
fn entry(section: Section, theme: ook_core::Theme, chevron: bool) -> El {
    let mut entry = row()
        .key(format!("section-{}", section.stem()))
        .role("button")
        .label(section.label())
        .focusable(true)
        .w_full()
        .min_h(ENTRY)
        .items_center()
        .gap(8.0)
        .radius(12.0)
        .hover(toc_hover(theme))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            choose(s, section, tx);
            tx.instant();
        })
        .child(
            text(section.label())
                .a11y_hidden()
                .font(TextStyle::new(15.0, 400.0))
                .color(ink(theme))
                .grow(1.0),
        );
    entry = if chevron {
        entry.radius(0.0).child(
            rune::icon(&glyphs::CHEVRON_RIGHT, 16.0)
                .color(quiet(theme))
                .a11y_hidden(),
        )
    } else {
        entry.px(PAD)
    };
    entry
}

/// The open section's content, in its own scroll.
fn content(s: &State, section: Section, (width, reduced): (ControlWidth, bool), layer: &mut Vec<El>) -> El {
    let theme = s.theme();
    let body = match section {
        Section::ReaderTheme => col()
            .key("section-content")
            .w_full()
            .max_w(CONTROLS_WIDTH)
            .gap(8.0)
            .child(
                text(section.label())
                    .key("section-heading")
                    .role("heading")
                    .level(2)
                    .font(TextStyle::new(20.0, 600.0))
                    .color(ink(theme))
                    .py(8.0),
            )
            .child(panel::controls(s, "reader", width, reduced, layer)),
        Section::Ai => col()
            .key("section-content")
            .w_full()
            .max_w(CONTROLS_WIDTH)
            .gap(8.0)
            .child(
                text(section.label())
                    .key("section-heading")
                    .role("heading")
                    .level(2)
                    .font(TextStyle::new(20.0, 600.0))
                    .color(ink(theme))
                    .py(8.0),
            )
            .child(ai_settings::section(s)),
        // No heading of its own: the notices' first row, their title, is this section's (a second
        // heading right under it read as two).
        Section::Acknowledgements => col().key("section-content").w_full().child(notices()),
    };
    col()
        .key("settings-section")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .px(PAD)
        .pb(PAD)
        .child(body)
}

/// What a row of the notices is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A section's title, after a rule.
    Heading,
    /// A rule between the file's parts.
    Rule,
    Body,
}

struct Row {
    /// What's drawn: a prose paragraph's hard-wrapped lines joined into one, so it wraps to the
    /// window; anything with structure (a crate list, an indented block) keeps its lines.
    shown: String,
    kind: Kind,
}

/// The notices split into rows, one per paragraph, read once.
fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut rows: Vec<Row> = Vec::new();
        let mut after_rule = true;
        for paragraph in NOTICES.split("\n\n").filter(|p| !p.trim().is_empty()) {
            let paragraph = paragraph.trim_end();
            let kind = if paragraph.chars().all(|c| c == '=') {
                Kind::Rule
            } else if after_rule && !paragraph.contains('\n') {
                Kind::Heading
            } else {
                Kind::Body
            };
            after_rule = kind == Kind::Rule;
            rows.push(Row {
                shown: if kind == Kind::Body {
                    reflow(paragraph)
                } else {
                    paragraph.to_owned()
                },
                kind,
            });
        }
        rows
    })
}

/// A paragraph of prose: its lines joined with spaces, so it wraps to the window. A numbered or
/// dashed item starts a line of its own, and so does the text after a short all-capitals heading
/// line (the OFL's "PREAMBLE"). A paragraph with structure (a line that starts with space or a
/// list bullet, a rule of dashes) is left as it is: a crate list, an indented block.
fn reflow(paragraph: &str) -> String {
    let structured = paragraph
        .lines()
        .any(|l| l.starts_with(char::is_whitespace) || l.starts_with("* ") || l.starts_with("--"));
    if structured || !paragraph.contains('\n') {
        return paragraph.to_owned();
    }
    let mut out = String::with_capacity(paragraph.len());
    let mut after_heading = false;
    for (i, line) in paragraph.lines().enumerate() {
        if i > 0 {
            out.push(if after_heading || starts_item(line) { '\n' } else { ' ' });
        }
        out.push_str(line);
        after_heading = is_caps_heading(line);
    }
    out
}

/// A line that starts a list item ("- …", "1) …", "2. …") or a copyright line, which keeps its own.
fn starts_item(line: &str) -> bool {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    line.starts_with("- ") || line.starts_with("Copyright") || (digits > 0 && line[digits..].starts_with([')', '.']))
}

/// A short line in capitals, such as the OFL's section headings.
fn is_caps_heading(line: &str) -> bool {
    line.len() <= 40 && line.chars().any(char::is_alphabetic) && !line.chars().any(char::is_lowercase)
}

/// The notices as virtual rows in one selection group.
fn notices() -> El {
    let rows = rows();
    col()
        .key("notices")
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            72.0,
            |_: &State, i| format!("notice-{i}").into(),
            move |s: &State, i| notice_row(s, i),
        )
}

fn notice_row(s: &State, i: usize) -> El {
    let theme = s.theme();
    let row = &rows()[i];
    match row.kind {
        Kind::Rule => el()
            .key(format!("notice-{i}"))
            .w_full()
            .h(1.0)
            .fill(toc_hover(theme))
            .my(16.0)
            .a11y_hidden(),
        // The first row is the file's title, the section's heading; the rest are its parts'.
        Kind::Heading => text(row.shown.clone())
            .key(format!("notice-{i}"))
            .role("heading")
            .level(if i == 0 { 2 } else { 3 })
            .font(TextStyle::new(if i == 0 { 20.0 } else { 17.0 }, 600.0))
            .color(ink(theme))
            .selectable(true)
            .wrap()
            .w_full()
            .pb(8.0),
        Kind::Body => text(row.shown.clone())
            .key(format!("notice-{i}"))
            .font(TextStyle::new(13.0, 400.0))
            .color(quiet(theme))
            .selectable(true)
            .wrap()
            .w_full()
            .pb(10.0)
            .align(Align::Start),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Acknowledgements section's reflow: prose wraps to the window, a crate list and an
    /// indented block keep their lines, and an all-capitals heading line keeps its own.
    #[test]
    fn reflow_joins_prose_and_keeps_structure() {
        assert_eq!(
            reflow("a hard-wrapped\nparagraph of prose"),
            "a hard-wrapped paragraph of prose"
        );
        assert_eq!(reflow("Used by:\n* a 1.0\n* b 2.0"), "Used by:\n* a 1.0\n* b 2.0");
        assert_eq!(reflow("Font: X\n  Files: x.ttf"), "Font: X\n  Files: x.ttf");
        assert_eq!(reflow("----\nTITLE\n----"), "----\nTITLE\n----");
        assert_eq!(
            reflow("PREAMBLE\nThe goals of the\nOpen Font License"),
            "PREAMBLE\nThe goals of the Open Font License"
        );
        // Consecutive copyright lines stay apart.
        assert_eq!(
            reflow("Copyright 1\nCopyright 2\nall rights"),
            "Copyright 1\nCopyright 2 all rights"
        );
        // The OFL's numbered conditions: each item is a line, its hard wraps join.
        assert_eq!(
            reflow("1) Neither the Font\nSoftware may be sold.\n2) Original or\nModified Versions"),
            "1) Neither the Font Software may be sold.\n2) Original or Modified Versions"
        );
    }

    /// Ported from ook-reader: the screen opens on Reader theme.
    #[test]
    fn settings_open_on_the_reader_theme() {
        assert_eq!(Section::default(), Section::ReaderTheme);
    }
}
