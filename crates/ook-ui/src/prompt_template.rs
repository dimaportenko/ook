//! Settings › AI › Prompt template (#248): the global **prompt template**'s editor, laid out as
//! ook-reader's (`ui/settings.rs`: `PromptTemplateSettings`, `GLOBAL_PROMPT_TEMPLATE_LABELS`,
//! `PLACEHOLDER_HINT`). It shows the template in effect, *Default* or *Custom*, and **Reset to
//! default**, enabled only while it's custom.
//!
//! **When it saves (decision 5 on #244):** 0.5 s after the last edit, when the editor loses focus,
//! and when the screen closes or the section is left. ook-reader saved only on blur, which loses an
//! edit if the app is killed mid-typing on the iPhone. The wait is a keyed wake
//! (`Tx::wake_at_key`), never a frame. Each save goes through `Library::save_prompt_template`, whose
//! rule makes a blank text, or the default again, *Default*. A save is one row write on the UI
//! thread, as the reading settings' is (#207: p99 under 2 ms).
//!
//! The text is read from the library when the section opens, and written back into the editor only
//! then, on Reset, and on blur once a save has made the template *Default* again (ook-reader's
//! re-keyed textarea): never mid-typing, which would move the caret under the reader's fingers.

use ook_core::library::{PromptTemplateScope, PromptTemplateView};
use rune::{El, Key, KeyEvent, TextEdit, TextStyle, Tx, WakeKey, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, TextArea};

use crate::State;
use crate::theme::{ink, quiet};

/// Under the editor, as ook-reader showed it.
const PLACEHOLDER_HINT: &str = "Placeholders: {title} {author} {chapter} {selection}";

/// How long after the last edit the template is saved (decision 5).
pub(crate) const SAVE_AFTER: f64 = 0.5;

/// The wake for the save after typing stops.
const TEMPLATE_SAVE: WakeKey = WakeKey::new(5);

/// The editor's height in lines before it grows: the default template's seven, with room.
const ROWS: usize = 8;

/// The global template's editor, kept in `State` across screens.
pub(crate) struct Editor {
    /// What's in the editor.
    edit: TextEdit,
    /// Whether the template saved is the reader's own (*Custom*), as last read.
    custom: bool,
    /// The save after typing stops: its deadline on the frame clock, `Some` while an edit isn't
    /// saved yet.
    due: Option<f64>,
}

impl Default for Editor {
    fn default() -> Editor {
        Editor::showing(PromptTemplateView::default())
    }
}

impl Editor {
    fn showing(view: PromptTemplateView) -> Editor {
        Editor {
            edit: TextEdit::new(view.text),
            custom: view.custom,
            due: None,
        }
    }

    /// *Default* or *Custom*, as the status says it.
    pub(crate) fn status(&self) -> &'static str {
        if self.custom { "Custom" } else { "Default" }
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

/// The global template as the library has it, or the default with no library open.
fn read(s: &State) -> PromptTemplateView {
    let Some(library) = crate::library::store(s) else {
        return PromptTemplateView::default();
    };
    library
        .prompt_template(PromptTemplateScope::Global)
        .unwrap_or_else(|e| {
            log::warn!("couldn't read the prompt template: {e}; showing the default");
            PromptTemplateView::default()
        })
}

/// The AI section opened: the editor shows the template in effect. (Leaving it saved any edit that
/// waited: `settings_screen::choose` and `back` flush first.)
pub(crate) fn opened(s: &mut State) {
    s.template = Editor::showing(read(s));
}

/// An edit (typing, a paste, an input method's committed text): the save waits for typing to stop.
fn edited(s: &mut State, tx: &mut Tx) {
    let due = tx.clock() + SAVE_AFTER;
    s.template.due = Some(due);
    tx.wake_at_key(TEMPLATE_SAVE, due);
}

/// Saves an edit still waiting, now: the editor lost focus, or the section or the screen is left.
pub(crate) fn flush(s: &mut State, tx: &mut Tx) {
    if s.template.due.take().is_some() {
        tx.cancel_wake(TEMPLATE_SAVE);
        save(s);
    }
}

/// The editor lost focus: the edit is saved, and a template that's *Default* again shows the
/// default's text (a blank one fills back in). That refill also runs when the save failed or there
/// is no library: nothing is kept then, so `custom` stays false and the editor shows the default
/// rather than text that was never saved.
fn blurred(s: &mut State, tx: &mut Tx) {
    flush(s, tx);
    if !s.template.custom {
        let view = read(s);
        if s.template.edit.text != view.text {
            s.template.edit.replace_text(view.text);
        }
    }
}

/// Writes the editor's text through the library's rule, and reads back whether it's custom. With no
/// library (one that failed to open) nothing can be kept, and the status stays.
fn save(s: &mut State) {
    let Some(library) = crate::library::store(s) else {
        return;
    };
    match library.save_prompt_template(PromptTemplateScope::Global, &s.template.edit.text) {
        Ok(()) => s.template.custom = read(s).custom,
        Err(e) => log::warn!("couldn't save the prompt template: {e}"),
    }
}

/// The save after typing stops, once its wake comes. True when the view has to run again.
pub(crate) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    match s.template.due {
        Some(due) if clock >= due => {
            flush(s, tx);
            true
        }
        _ => false,
    }
}

/// **Reset to default**: drops the reader's template, and the editor shows the default. It lets go
/// of the focus, as Forget does: the button is disabled once it's done.
fn reset(s: &mut State, tx: &mut Tx) {
    s.template.due = None;
    tx.cancel_wake(TEMPLATE_SAVE);
    if let Some(library) = crate::library::store(s)
        && let Err(e) = library.reset_prompt_template(PromptTemplateScope::Global)
    {
        log::warn!("couldn't reset the prompt template: {e}");
    }
    s.template = Editor::showing(read(s));
    tx.blur();
    tx.instant();
}

/// A key in the editor before it edits: Escape saves, then goes back, as it does with nothing
/// focused (`settings_screen::on_key`). Rune keeps Escape during an input method's composition for
/// the composition (it cancels it), so this never sees that one. Enter is the editor's: a newline.
fn editor_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        crate::settings_screen::back(s, tx);
        return true;
    }
    false
}

/// The group: its heading, the status with **Reset to default**, the editor and the hint.
pub(crate) fn group(s: &State) -> El {
    let (theme, kit) = (s.theme(), s.kit());
    let status = s.template.status();
    let status_row = row()
        .key("template-row")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(status)
                .key("template-status")
                .font(TextStyle::new(15.0, 400.0))
                .color(quiet(theme))
                .grow(1.0),
        )
        .child(
            Button::new("Reset to default")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .disabled(!s.template.custom)
                .on_press(reset)
                .build(kit)
                .key("template-reset"),
        );
    let editor = TextArea::new(&s.template.edit)
        .label("Global prompt template")
        .description(status)
        .rows(ROWS)
        .width(None)
        .return_inserts_newline(true)
        .spellcheck(false)
        .on_edit(|s: &mut State| &mut s.template.edit)
        .on_change(edited)
        .on_blur(blurred)
        .on_key(editor_key)
        .build(kit)
        .key("template-field");
    col()
        .key("template-group")
        .w_full()
        .gap(8.0)
        .child(
            text("Prompt template")
                .key("template-heading")
                .role("heading")
                .level(3)
                .font(TextStyle::new(17.0, 600.0))
                .color(ink(theme))
                .pt(8.0),
        )
        .child(status_row)
        .child(editor)
        .child(
            text(PLACEHOLDER_HINT)
                .key("template-hint")
                .font(TextStyle::new(13.0, 400.0))
                .color(quiet(theme))
                .wrap()
                .w_full(),
        )
}
