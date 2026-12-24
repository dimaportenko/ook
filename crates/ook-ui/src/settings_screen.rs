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

use rune::{
    Align, Color, Cx, El, Family, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, icon, row, text,
};

use ook_core::Theme;

use crate::State;
use crate::ai_settings;
use crate::panel::{self, ControlWidth, Rows};
use crate::prompt_template;
use crate::theme::{Backdrop, FOCUS_RING, Layer, folio, glass, ink, paper, quiet, roles};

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

/// Narrower than this the sections are a list that opens one at a time (#318 §9; the study's
/// `max-width: 639px`).
const NARROW: f32 = 640.0;
/// A window this wide or narrower has the compact header (#318 §3: the study's `max-width: 700px`).
const COMPACT: f32 = 700.0;
/// The screen's content is centred, up to this wide (#318 §9).
const MAX_WIDTH: f32 = 1010.0;
/// The sidebar's width: a quarter of the content, clamped (the study's `clamp(210px, 25%, 246px)`).
const SIDEBAR: (f32, f32, f32) = (0.25, 210.0, 246.0);
/// The gap beside it: 5 % of the window, clamped (`clamp(24px, 5vw, 72px)`).
const SIDEBAR_GAP: (f32, f32, f32) = (0.05, 24.0, 72.0);
/// A section's entry in the sidebar, and in the narrow list (#318 §9).
const ENTRY: f32 = 49.0;
const ENTRY_NARROW: f32 = 60.0;
/// The section glyphs, 21 pt as every line glyph (#318 §3).
const GLYPH: f32 = 21.0;
/// A group of glass's corners (#318 §9) and the room under each.
const GROUP_RADIUS: f32 = 23.0;
const GROUP_GAP: f32 = 18.0;
/// The space under the last group (the study's `#app.preferences` `padding-bottom`).
const BOTTOM: f32 = 44.0;

/// The back button's glyph: the study's `back`, a 1.7 pt chevron.
static BACK: Icon = Icon {
    name: "ook-back",
    view: 24.0,
    body: r#"<path d="M15 5L8 12L15 19" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Acknowledgements' glyph: the study's `info`, a ring with an i.
static INFO: Icon = Icon {
    name: "ook-info",
    view: 24.0,
    body: r#"<path d="M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M12 11V17M12 7.3V7.6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The narrow list's trailing chevron: the study's `forward`.
static FORWARD: Icon = Icon {
    name: "ook-forward",
    view: 24.0,
    body: r#"<path d="M9 5L16 12L9 19" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The screen's geometry in a window `window` wide with `usable` inside its safe area (the
/// study's `#app.preferences` and `.prefs-layout`): the content's width and its margin either
/// side, and on a wide window the sidebar's width and the gap after it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    narrow: bool,
    compact: bool,
    width: f32,
    side: f32,
    sidebar: f32,
    gap: f32,
}

impl Frame {
    fn at(window: f32, usable: f32) -> Frame {
        // The library's grid width (#318 §4): 89 % above 1050, else 92 %; capped at 1010 here.
        let share = if usable > 1050.0 { 0.89 } else { 0.92 };
        let width = (usable * share).min(MAX_WIDTH);
        let clamp = |(share, lo, hi): (f32, f32, f32), of: f32| (of * share).clamp(lo, hi);
        Frame {
            narrow: window < NARROW,
            compact: window <= COMPACT,
            width,
            side: ((usable - width) / 2.0).max(0.0),
            sidebar: clamp(SIDEBAR, width),
            gap: clamp(SIDEBAR_GAP, window),
        }
    }

    /// The open section's width: beside the sidebar, or the whole content.
    fn detail(self) -> f32 {
        if self.narrow {
            self.width
        } else {
            (self.width - self.sidebar - self.gap).max(0.0)
        }
    }

    /// A group's padding, above and below then at the sides (#318 §9: 21 × 24, 17 × 14 narrow).
    fn group_pad(self) -> (f32, f32) {
        if self.narrow { (17.0, 14.0) } else { (21.0, 24.0) }
    }
}

/// The gear's glyph (fog): a ring, a hub and eight teeth, drawn as strokes.
static GEAR: Icon = Icon {
    name: "ook-gear",
    view: 16.0,
    body: r#"<path d="M8 3.8A4.2 4.2 0 1 0 8 12.2A4.2 4.2 0 1 0 8 3.8ZM8 6.4A1.6 1.6 0 1 0 8 9.6A1.6 1.6 0 1 0 8 6.4ZM12.6 8L14.6 8M11.25 11.25L12.67 12.67M8 12.6L8 14.6M4.75 11.25L3.33 12.67M3.4 8L1.4 8M4.75 4.75L3.33 3.33M8 3.4L8 1.4M11.25 4.75L12.67 3.33" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The library header's Settings button: a gear in a 44 pt circle of flat glass, labelled
/// "Settings".
pub(crate) fn gear_button(theme: Theme, reduced: bool) -> El {
    rune_kit::headless::Button::new(crate::pills::round_tool(theme, reduced, &GEAR))
        .label("Settings")
        .on_press(crate::library::open_settings)
        .build()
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

/// The Settings screen (#318 §9): the header, then the sections, centred up to 1010 wide inside
/// the safe area, with the paper filling the whole view. The header stays put; the open section
/// scrolls, and its scroll runs out to the window's edge, so nothing in it (a group's shadow, a
/// ring) is clipped at the content's.
pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    // Below the macOS window's own controls, as the library is (#78).
    let band = crate::top_band(cx);
    let (window_width, _) = cx.window_size();
    let frame = Frame::at(window_width, (window_width - left - right).max(0.0));
    let narrow = frame.narrow;
    let reduced = cx.system_reduced_transparency();
    let theme = s.theme();
    let screen = s.settings_screen.as_ref().expect("the Settings screen is the screen");
    screen.narrow.set(narrow);
    let chosen = screen.chosen;
    // A narrow window with no section chosen shows the list; any other shows a section.
    let list = narrow && chosen.is_none();
    let current = chosen.unwrap_or_default();
    // Back goes to the list from a section on a narrow window, else to the library.
    let to_list = narrow && chosen.is_some();

    // The study's header: the back button's glass, then the screen heading, 16 apart (12 narrow);
    // 40 above and 32 below, 24 above on a compact window, 22 each side narrow.
    let (pt, pb, gap) = if narrow {
        (22.0, 22.0, 12.0)
    } else if frame.compact {
        (24.0, 32.0, 16.0)
    } else {
        (40.0, 32.0, 16.0)
    };
    let mut header = row()
        .key("settings-header")
        .w_full()
        .px(frame.side)
        .pt(pt)
        .pb(pb)
        .gap(gap)
        .items_center()
        .child(
            rune_kit::headless::Button::new(crate::pills::round_tool(theme, reduced, &BACK))
                .label(if to_list { "Back to settings" } else { "Back to library" })
                .on_press(back)
                .build()
                .key("settings-back"),
        )
        .child(
            crate::pills::screen_heading("Settings", frame.compact, theme)
                .key("settings-title")
                .grow(1.0)
                .min_w(0.0),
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
    // Reduce Transparency).
    let mut layer = Vec::new();
    let body = if list {
        scroll(frame, frame.side).child(section_list(s, reduced))
    } else if narrow {
        scroll(frame, frame.side).child(content(s, current, frame, reduced, &mut layer))
    } else {
        row()
            .key("settings-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pl(frame.side)
            .child(sidebar(s, current, frame))
            .child(scroll(frame, frame.gap).child(content(s, current, frame, reduced, &mut layer)))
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

/// The open section's scroll: from `leading` before the content to the window's edge, its own
/// margin (`frame.side`) after it.
fn scroll(frame: Frame, leading: f32) -> El {
    col()
        .key("settings-section")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .pl(leading)
        .pr(frame.side)
        .pb(BOTTOM)
}

/// The sections as a sidebar (#318 §9): rows 49 high, 5 apart, the open one tinted, in the
/// accent's ink and marked current.
fn sidebar(s: &State, current: Section, frame: Frame) -> El {
    let theme = s.theme();
    col()
        .key("settings-sidebar")
        .role("navigation")
        .label("Settings sections")
        .w(frame.sidebar)
        .shrink_by(0.0)
        .gap(5.0)
        .children(Section::ALL.map(|section| entry(section, theme, section == current, false)))
}

/// The sections as a list on a group of glass, each with a trailing chevron, hairlines between
/// (#318 §9), 60 apart: a narrow window's way in.
fn section_list(s: &State, reduced: bool) -> El {
    let theme = s.theme();
    let rule = roles(theme).rule;
    let entries = Section::ALL.iter().enumerate().flat_map(|(i, &section)| {
        let line = (i > 0).then(|| {
            el().key(format!("divider-{}", section.stem()))
                .w_full()
                .h(1.0)
                .fill(rule)
                .a11y_hidden()
        });
        // The hairline is the next row's top edge, inside its 60 (the study's border-box
        // `border-top`), so the rows stay 60 apart.
        let entry = entry(section, theme, false, true);
        let entry = if i > 0 { entry.h(ENTRY_NARROW - 1.0) } else { entry };
        line.into_iter().chain([entry])
    });
    col()
        .key("settings-list")
        .role("navigation")
        .label("Settings sections")
        .w_full()
        .child(glass(
            col()
                .key("settings-list-glass")
                .role("none")
                .w_full()
                .radius(22.0)
                .px(15.0)
                .children(entries),
            theme,
            Layer::Popover,
            Backdrop::Uniform,
            reduced,
        ))
}

/// One section's entry: its glyph and label (and a chevron in the narrow list); a press opens
/// it. The open one (`current`, in the sidebar) is tinted and in the accent's ink.
fn entry(section: Section, theme: Theme, current: bool, in_list: bool) -> El {
    let r = roles(theme);
    let color = if current { r.accent_ink } else { r.ink };
    let glyph: &'static Icon = match section {
        Section::ReaderTheme => &crate::panel::TEXT_STYLE,
        Section::Ai => &crate::chat::ASK_AI_ICON,
        Section::Acknowledgements => &INFO,
    };
    let mut entry = row()
        .key(format!("section-{}", section.stem()))
        .role("button")
        .label(section.label())
        .focusable(true)
        .w_full()
        .h(if in_list { ENTRY_NARROW } else { ENTRY })
        .items_center()
        .gap(12.0)
        .hover(Color { a: 0.06, ..r.ink })
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            choose(s, section, tx);
            tx.instant();
        })
        .child(rune::icon(glyph, GLYPH).color(color).a11y_hidden())
        .child(
            // Its own width (a test reads its type from it), cut short only if it must be.
            text(section.label())
                .key(format!("section-{}-label", section.stem()))
                .a11y_hidden()
                .font(TextStyle::new(if in_list { 16.0 } else { 15.0 }, 500.0))
                .color(color)
                .truncate()
                .shrink(),
        );
    if in_list {
        entry = entry
            .px(2.0)
            .child(el().grow(1.0))
            .child(icon(&FORWARD, 17.0).color(r.quiet).a11y_hidden());
    } else {
        entry = entry.px(14.0).radius(16.0);
    }
    if current {
        entry = entry
            .current(rune::Current::Page)
            .fill(r.current)
            .border(1.0, r.strong_edge);
    }
    entry
}

/// A group of glass round `content` (#318 §9): the flat composite (it sits on the paper, decision
/// 5), rounded 23, padded `(vertical, horizontal)`, 18 above the next; opaque paper under Reduce
/// Transparency.
fn group(key: String, content: El, (py, px): (f32, f32), theme: Theme, reduced: bool) -> El {
    glass(
        col()
            .key(key)
            // Keyed for tests only: no node of its own to a screen reader.
            .role("none")
            .w_full()
            .radius(GROUP_RADIUS)
            .py(py)
            .px(px)
            .child(content),
        theme,
        Layer::Popover,
        Backdrop::Uniform,
        reduced,
    )
    .mb(GROUP_GAP)
}

/// The open section's content: its heading, then its groups (or the notices).
fn content(s: &State, section: Section, frame: Frame, reduced: bool, layer: &mut Vec<El>) -> El {
    let theme = s.theme();
    let pad = frame.group_pad();
    match section {
        Section::ReaderTheme => {
            // The six controls (#318 §6): 45 % of a row, clamped to 150–218, or 148 narrow; rows
            // at least 74 high (66 narrow) and the group 2 above and below (the study's
            // `.appearance`).
            let look = if frame.narrow {
                (ControlWidth::Fixed(panel::AA_CONTROL), Rows::Group { min_h: 66.0 })
            } else {
                (ControlWidth::ShareOfRow, Rows::Group { min_h: 74.0 })
            };
            col()
                .key("section-content")
                .w_full()
                .child(section_heading(section.label(), frame.narrow, theme).key("section-heading"))
                .child(group(
                    "reader-theme-glass".into(),
                    panel::controls(s, "reader", look, reduced, layer),
                    (2.0, pad.1),
                    theme,
                    reduced,
                ))
        }
        Section::Ai => {
            let form = ai_settings::Form {
                // Inside the group's padding and its 1 pt rim.
                inner: frame.detail() - 2.0 * (pad.1 + 1.0),
                compact: frame.narrow,
                reduced,
            };
            col()
                .key("section-content")
                .w_full()
                .child(section_heading(section.label(), frame.narrow, theme).key("section-heading"))
                .child(ai_settings::section(s, form, |content, key| {
                    group(format!("{key}-glass"), content, pad, theme, reduced)
                }))
        }
        // No heading of its own: the notices' first row, their title, is this section's (a second
        // heading right under it read as two).
        Section::Acknowledgements => col()
            .key("section-content")
            .w_full()
            .child(crate::selection_menu::plain(notices())),
    }
}

/// A section's heading (#318 §3: 30/35 in Literata, tracked −0.6; 26/30 `narrow`), 6 above and
/// 22 below (17 narrow): a heading at level 2. Acknowledgements' is the notices' title.
fn section_heading(words: &str, narrow: bool, theme: Theme) -> El {
    let (size, line, below) = if narrow { (26.0, 30.0, 17.0) } else { (30.0, 35.0, 22.0) };
    text(words.to_owned())
        .role("heading")
        .level(2)
        .font(
            TextStyle::new(size, 600.0)
                .lh(line)
                .tracking(-0.6)
                .family(Family::Named("Literata")),
        )
        .color(ink(theme))
        .wrap()
        .w_full()
        .mt(6.0)
        .mb(below)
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
            .fill(roles(theme).rule)
            .my(16.0)
            .a11y_hidden(),
        // The first row is the file's title: the section's heading, as the others' are.
        Kind::Heading if i == 0 => {
            let narrow = s.settings_screen.as_ref().is_some_and(|screen| screen.narrow.get());
            section_heading(&row.shown, narrow, theme)
                .key(format!("notice-{i}"))
                .selectable(true)
        }
        // The parts' titles: group headings (#318 §9: 17 semibold).
        Kind::Heading => text(row.shown.clone())
            .key(format!("notice-{i}"))
            .role("heading")
            .level(3)
            .font(TextStyle::new(17.0, 600.0))
            .color(ink(theme))
            .selectable(true)
            .wrap()
            .w_full()
            .pb(8.0),
        // #318 §9: 13 pt at 1.5×.
        Kind::Body => text(row.shown.clone())
            .key(format!("notice-{i}"))
            .font(TextStyle::new(13.0, 400.0).lh(13.0 * 1.5))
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
