//! The **prompt template** editors, laid out as ook-reader's (`ui/settings.rs`:
//! `PromptTemplateSettings`, `GLOBAL_PROMPT_TEMPLATE_LABELS`, `BOOK_PROMPT_TEMPLATE_LABELS`,
//! `PLACEHOLDER_HINT`): the global one in Settings › AI › Prompt template (#248), and the open
//! book's in the reading settings panel's **This book** group (#249, decision 6 on #244). Each
//! shows the template in effect, its status (*Default* / *Custom*; *Following global* / *Custom
//! template*), and a button that drops the reader's own (**Reset to default**; **Use global**),
//! enabled only while it's custom.
//!
//! **When it saves (decision 5 on #244):** 0.5 s after the last edit, when the editor loses focus,
//! and when its screen or panel closes (or the section is left). ook-reader saved only on blur,
//! which loses an edit if the app is killed mid-typing on the iPhone. The wait is a keyed wake
//! (`Tx::wake_at_key`), never a frame. Each save goes through `Library::save_prompt_template`, whose
//! rule makes a blank text, or the inherited one (the default for the global, the global for a
//! book), not the reader's own. A save is one row write on the UI thread, as the reading settings'
//! is (#207: p99 under 2 ms).
//!
//! The text is read from the library when the section or the panel opens, and written back into the
//! editor only then, on Reset / Use global, and on blur once a save has made the template inherited
//! again (ook-reader's re-keyed textarea): never mid-typing, which would move the caret under the
//! reader's fingers.

use ook_core::library::{PromptTemplateScope, PromptTemplateView};
use rune::{El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::TextArea;

use crate::State;
use crate::theme::{FIELD_PAD, ink, quiet};
use crate::wake::Wake;

/// Under the editor, as ook-reader showed it.
const PLACEHOLDER_HINT: &str = "Placeholders: {title} {author} {chapter} {selection}";

/// How long after the last edit the template is saved (decision 5).
pub(crate) const SAVE_AFTER: f64 = 0.5;

/// The editor's height in lines before it grows: the default template's seven, with room.
const ROWS: usize = 8;

/// Which template an editor edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Which {
    /// Settings › AI's (#248).
    Global,
    /// The open library book's, in the reading settings panel (#249).
    Book,
}

/// What an editor's group says, and the stem its elements are keyed by (ook-reader's
/// `PromptTemplateLabels`).
struct Labels {
    /// `<stem>-group`, `<stem>-heading`, `<stem>-status`, `<stem>-reset`, `<stem>-field`, …
    stem: &'static str,
    heading: &'static str,
    field: &'static str,
    custom: &'static str,
    inherited: &'static str,
    reset: &'static str,
    /// The wake for the save after typing stops.
    wake: Wake,
}

const GLOBAL: Labels = Labels {
    stem: "template",
    heading: "Prompt template",
    field: "Global prompt template",
    custom: "Custom",
    inherited: "Default",
    reset: "Reset to default",
    wake: Wake::GlobalTemplate,
};

const BOOK: Labels = Labels {
    stem: "book-template",
    heading: "This book",
    field: "Book prompt template",
    custom: "Custom template",
    inherited: "Following global",
    reset: "Use global",
    wake: Wake::BookTemplate,
};

impl Which {
    fn labels(self) -> &'static Labels {
        match self {
            Which::Global => &GLOBAL,
            Which::Book => &BOOK,
        }
    }

    /// The key of the editor's field, to reveal it.
    pub(crate) fn field_key(self) -> String {
        format!("{}-field", self.labels().stem)
    }
}

/// A template's editor, kept in `State`.
pub(crate) struct Editor {
    /// The library row it edits, fixed when it's opened: a save never reads which book is open
    /// then, so an edit closed out of the book view by another way (VoiceOver's Close book past
    /// the panel) still lands in its own book (#262's review). `None` before it's opened.
    scope: Option<PromptTemplateScope>,
    /// What's in the editor.
    edit: TextEdit,
    /// Whether the template saved is the reader's own (*Custom*), as last read.
    custom: bool,
    /// The save after typing stops: its deadline on the frame clock, `Some` while an edit isn't
    /// saved yet.
    due: Option<f64>,
    /// Whether the editor has the keyboard focus (the panel's reveals it above the iPhone's
    /// keyboard).
    focused: bool,
}

impl Default for Editor {
    fn default() -> Editor {
        Editor::showing(None, PromptTemplateView::default())
    }
}

impl Editor {
    fn showing(scope: Option<PromptTemplateScope>, view: PromptTemplateView) -> Editor {
        Editor {
            scope,
            edit: TextEdit::new(view.text),
            custom: view.custom,
            due: None,
            focused: false,
        }
    }

    /// Whether the editor has the keyboard focus.
    pub(crate) fn focused(&self) -> bool {
        self.focused
    }

    /// The editor's text.
    #[cfg(feature = "testing")]
    pub(crate) fn text(&self) -> &str {
        &self.edit.text
    }

    /// Whether an edit waits for its save.
    #[cfg(feature = "testing")]
    pub(crate) fn waiting(&self) -> bool {
        self.due.is_some()
    }
}

fn editor(s: &mut State, which: Which) -> &mut Editor {
    match which {
        Which::Global => &mut s.template,
        Which::Book => &mut s.book_template,
    }
}

fn editor_ref(s: &State, which: Which) -> &Editor {
    match which {
        Which::Global => &s.template,
        Which::Book => &s.book_template,
    }
}

/// The status as the group says it.
pub(crate) fn status(s: &State, which: Which) -> &'static str {
    let labels = which.labels();
    if editor_ref(s, which).custom {
        labels.custom
    } else {
        labels.inherited
    }
}

/// The library row `which` stands for now: the global one, or the open library book's. A loose
/// book has none (no row to keep: #244's ticket 5). Read only as the editor opens.
fn open_scope(s: &State, which: Which) -> Option<PromptTemplateScope> {
    match which {
        Which::Global => Some(PromptTemplateScope::Global),
        Which::Book => crate::library::reading_id(s).map(PromptTemplateScope::Book),
    }
}

/// The library row the editor edits, as it was opened.
fn scope(s: &State, which: Which) -> Option<PromptTemplateScope> {
    editor_ref(s, which).scope
}

/// Whether the open book has a template of its own to edit: a library book's.
pub(crate) fn book_has_template(s: &State) -> bool {
    open_scope(s, Which::Book).is_some()
}

/// The template as the library has it, or the default with no library open.
fn read(s: &State, which: Which) -> PromptTemplateView {
    read_scope(s, scope(s, which))
}

/// The template in `scope` as the library has it, or the default.
fn read_scope(s: &State, scope: Option<PromptTemplateScope>) -> PromptTemplateView {
    let (Some(library), Some(scope)) = (crate::library::store(s), scope) else {
        return PromptTemplateView::default();
    };
    library.prompt_template(scope).unwrap_or_else(|e| {
        log::warn!("couldn't read the prompt template: {e}; showing the default");
        PromptTemplateView::default()
    })
}

/// The section or the panel opened: the editor shows the template in effect. (Leaving saved any
/// edit that waited: `settings_screen::choose` and `back`, and `panel::close`, flush first.)
pub(crate) fn opened(s: &mut State, which: Which) {
    let scope = open_scope(s, which);
    *editor(s, which) = Editor::showing(scope, read_scope(s, scope));
}

/// An edit (typing, a paste, an input method's committed text): the save waits for typing to stop.
fn edited(s: &mut State, which: Which, tx: &mut Tx) {
    let due = tx.clock() + SAVE_AFTER;
    editor(s, which).due = Some(due);
    tx.wake_at_key(which.labels().wake.key(), due);
}

/// Saves an edit still waiting, now: the editor lost focus, or the section, the screen or the panel
/// is left.
pub(crate) fn flush(s: &mut State, which: Which, tx: &mut Tx) {
    if editor(s, which).due.take().is_some() {
        tx.cancel_wake(which.labels().wake.key());
        save(s, which);
    }
}

/// The editor lost focus: the edit is saved, and a template that's inherited again shows the
/// inherited text (a blank one fills back in). That refill also runs when the save failed or there
/// is no library: nothing is kept then, so `custom` stays false and the editor shows the inherited
/// text rather than text that was never saved.
fn blurred(s: &mut State, which: Which, tx: &mut Tx) {
    flush(s, which, tx);
    if !editor(s, which).custom {
        let view = read(s, which);
        let editor = editor(s, which);
        if editor.edit.text != view.text {
            editor.edit.replace_text(view.text);
        }
    }
}

/// Writes the editor's text through the library's rule, and reads back whether it's custom. With no
/// library (one that failed to open) nothing can be kept, and the status stays.
fn save(s: &mut State, which: Which) {
    let (Some(library), Some(scope)) = (crate::library::store(s), scope(s, which)) else {
        return;
    };
    match library.save_prompt_template(scope, &editor_ref(s, which).edit.text) {
        Ok(()) => editor(s, which).custom = read(s, which).custom,
        Err(e) => log::warn!("couldn't save the prompt template: {e}"),
    }
}

/// The saves after typing stops, once their wakes come. True when the view has to run again.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for which in [Which::Global, Which::Book] {
        if editor(s, which).due.is_some_and(|due| clock >= due) {
            flush(s, which, tx);
            changed = true;
        }
    }
    changed
}

/// **Reset to default** / **Use global**: drops the reader's template, and the editor shows the
/// inherited one. It lets go of the focus, as Forget does: the button is disabled once it's done.
fn reset_template(s: &mut State, which: Which, tx: &mut Tx) {
    editor(s, which).due = None;
    tx.cancel_wake(which.labels().wake.key());
    if let (Some(library), Some(scope)) = (crate::library::store(s), scope(s, which))
        && let Err(e) = library.reset_prompt_template(scope)
    {
        log::warn!("couldn't reset the prompt template: {e}");
    }
    *editor(s, which) = Editor::showing(scope(s, which), read(s, which));
    tx.blur();
    tx.instant();
}

/// A key in the editor before it edits: Escape saves, then closes what the editor is in, as it does
/// with nothing focused: the Settings screen goes back (`settings_screen::on_key`), the panel closes
/// (`panel::panel_key`). Rune keeps Escape during an input method's composition for the composition
/// (it cancels it), so this never sees that one. Every other key is the editor's: Enter is a
/// newline, and Space, the arrows and Page Up/Down are text and caret moves, never a turn (ADR-0005
/// rule 6's panel addendum, #249). A focused field sees its keys before the panel's key layer does.
fn editor_key(s: &mut State, which: Which, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    match which {
        Which::Global => crate::settings_screen::back(s, tx),
        Which::Book => crate::panel::close(s, tx),
    }
    true
}

/// The editor gained or lost the keyboard focus (`panel::reveal_above_keyboard` reads it).
fn focus_changed(s: &mut State, which: Which, focused: bool) {
    editor(s, which).focused = focused;
}

/// The group (#318 §9, the study's `.prefs-card`): its heading (17 semibold, 16 above the rest),
/// the status with its button (12 above the editor), the editor in a field's box, and the hint 10
/// below it. One style for both: Settings › AI's global editor (in its group's glass) and the
/// reading settings panel's This book (in the panel's). `compact` steps the pill down (#318 §3).
/// Under Reduce Transparency (`reduced`) the pill is opaque.
pub(crate) fn group(s: &State, which: Which, compact: bool, reduced: bool) -> El {
    let (theme, kit) = (s.theme(), s.kit());
    let labels = which.labels();
    let stem = labels.stem;
    let editor = editor_ref(s, which);
    let status = status(s, which);
    let reset = format!("{stem}-reset");
    let status_row = row()
        .key(format!("{stem}-row"))
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(status)
                .key(format!("{stem}-status"))
                .font(group_note())
                .color(quiet(theme))
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(
            crate::pills::neutral_pill(
                form_pill(compact, theme),
                &reset,
                labels.reset,
                compact,
                !editor.custom,
                theme,
                reduced,
            )
            .on_press(move |s: &mut State, tx: &mut Tx| reset_template(s, which, tx))
            .build()
            .key(reset.clone()),
        );
    let field = TextArea::new(&editor.edit)
        .label(labels.field)
        .description(status)
        .rows(ROWS)
        .width(None)
        // Our own box: [`theme::field`]'s paper, edge, corners and ring.
        .plain()
        .return_inserts_newline(true)
        .spellcheck(false)
        .on_edit(move |s: &mut State| &mut self::editor(s, which).edit)
        .on_change(move |s: &mut State, tx: &mut Tx| edited(s, which, tx))
        .on_blur(move |s: &mut State, tx: &mut Tx| blurred(s, which, tx))
        .on_focus_change(move |s: &mut State, focused, _: &mut Tx| focus_changed(s, which, focused))
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| editor_key(s, which, ev, tx))
        .build(kit)
        .key(which.field_key())
        // The kit's padding is 12 all round; the sides take the field's 14.
        .px(FIELD_PAD.1);
    col()
        .key(format!("{stem}-group"))
        .w_full()
        .child(group_heading(labels.heading, format!("{stem}-heading"), theme))
        .child(status_row.mb(12.0))
        .child(crate::theme::field(field, theme))
        .child(
            text(PLACEHOLDER_HINT)
                .key(format!("{stem}-hint"))
                .font(group_note())
                .color(quiet(theme))
                .wrap()
                .w_full()
                .mt(10.0),
        )
}

/// A group's heading (#318 §3: group headings 17 semibold; the study's `.preferences h3`, tracked
/// −0.3 with 16 below): a heading at level 3 to a screen reader.
pub(crate) fn group_heading(words: &'static str, key: String, theme: ook_core::Theme) -> El {
    text(words)
        .key(key)
        .role("heading")
        .level(3)
        .font(TextStyle::new(17.0, 600.0).tracking(-0.3))
        .color(ink(theme))
        .wrap()
        .w_full()
        .mb(16.0)
}

/// A group's supporting copy: its status lines, notes and hints (#318 §3: 13 at 1.5×, the study's
/// `.prefs-card .quiet`).
pub(crate) fn group_note() -> TextStyle {
    TextStyle::new(13.0, 400.0).lh(13.0 * 1.5)
}

/// A pill in a Settings group (the study's `.prefs-card .pill`): 15 in from its ends, 11 compact.
pub(crate) fn form_pill(compact: bool, theme: ook_core::Theme) -> El {
    crate::pills::pill(compact, crate::theme::roles(theme).focus).px(if compact { 11.0 } else { 15.0 })
}
