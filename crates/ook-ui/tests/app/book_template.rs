//! The book's prompt template in the reading settings panel (#249, decision 6 on #244): the
//! **This book** group under the reading settings, for a library book only, *Following global*
//! until the reader edits it, with **Use global**. It saves as the global editor does (decision 5:
//! 0.5 s after typing stops, on blur, on close), and its keys are the editor's, never the page's
//! (ADR-0005's #249 addendum). Input goes in as the platform sends it: typing as key events, a
//! composition as IME events, a click on the Mac and a finger on the phone. What's asserted is what
//! the reader notices: the status and the text, what the library keeps (through its own
//! connection, as the next launch reads it), the page on screen, and whether the panel is open.

use ook_core::ai::DEFAULT_PROMPT_TEMPLATE;
use ook_core::library::PromptTemplateScope;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Ime, Key, KeyEvent, Mods, TouchPhase};

use crate::settings::{Rt, at, centre_of, click, league, open_panel, panel_open, press, tap};
use crate::theme::{assert_still_for, run_out};

/// A Mac window tall enough to show the whole panel, at 2×.
const MAC: (f32, f32) = (800.0, 1100.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
const LANDSCAPE: (f32, f32) = (844.0, 390.0);
const LANDSCAPE_INSETS: [f32; 4] = [0.0, 59.0, 21.0, 59.0];
/// The software keyboard in landscape, from the view's bottom edge.
const LANDSCAPE_KEYBOARD: f32 = 209.0;
/// An iPhone's software keyboard in portrait, from the view's bottom edge (the home indicator's
/// 34 pt included), as UIKit reports it to Rune.
const KEYBOARD: f32 = 336.0;

/// A frame at 60 Hz.
const FRAME: f64 = 1.0 / 60.0;

type Press = fn(&mut Rt, (f32, f32));

fn mac(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    settle(&mut rt);
    rt
}

fn phone(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// Opens library book `id` from its cover, then its reading settings panel, each by `press_at`.
fn open_book_panel(rt: &mut Rt, id: i64, press_at: Press) {
    let cover = centre_of(rt, &format!("cover-{id}"));
    press_at(rt, cover);
    assert!(rt.state.book().is_some(), "the cover opened its book");
    let aa = centre_of(rt, "chrome-settings");
    press_at(rt, aa);
    assert!(panel_open(rt), "the panel opened");
}

/// Runs `seconds` of frames.
fn wait(rt: &mut Rt, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as usize {
        rt.frame(FRAME);
    }
}

fn typed(rt: &mut Rt, text: &str) {
    rt.key(KeyEvent {
        key: Key::Text(text.to_owned()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
}

/// Focuses the book's editor with `press_at` and replaces what it holds with `text` (⌘A, then the
/// text as one key event).
fn retype(rt: &mut Rt, press_at: Press, text: &str) {
    let field = centre_of(rt, "book-template-field");
    press_at(rt, field);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    typed(rt, text);
}

/// The template the library keeps as book `id`'s own, or `None` while it follows the global one.
fn saved(library: &TestLibrary, id: i64) -> Option<String> {
    let view = library
        .library()
        .prompt_template(PromptTemplateScope::Book(id))
        .expect("the template reads");
    view.custom.then_some(view.text)
}

/// The accessibility node keyed `key`, if it's in the tree.
fn node(rt: &Rt, key: &str) -> Option<serde_json::Value> {
    fn find(v: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
        if v.get("key").and_then(|k| k.as_str()) == Some(key) {
            return Some(v.clone());
        }
        v.get("children")?.as_array()?.iter().find_map(|c| find(c, key))
    }
    find(&rt.accessibility_json(), key)
}

fn status(rt: &Rt) -> String {
    let node = node(rt, "book-template-status").expect("the status is in the tree");
    node.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_owned()
}

fn use_global_disabled(rt: &Rt) -> bool {
    let node = node(rt, "book-template-reset").expect("Use global is in the tree");
    let states = node.get("states").cloned().unwrap_or_default();
    states.as_array().is_some_and(|s| s.iter().any(|v| v == "disabled"))
}

/// The editor has let go of the keyboard focus, so the iPhone's keyboard goes down: it's back on
/// the "Aa" button, where the closing popover returns it, or nowhere.
fn assert_focus_left_the_editor(rt: &Rt, how: &str) {
    let focus = rt.presented_focus_key();
    assert!(
        matches!(focus, None | Some("chrome-settings")),
        "{how}: the focus is on {focus:?}"
    );
}

/// A library book follows the global template until the reader edits its own: the editor shows the
/// global text, *Following global*, Use global disabled, under the heading "This book" with the
/// placeholders listed. An edit is saved as the book's own once typing stops (*Custom template*),
/// and the global one is untouched. Typing the global text back makes the book follow again (the
/// library's `is_unset` rule).
#[test]
fn book_template_follows_global_until_edited() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    library
        .library()
        .save_prompt_template(PromptTemplateScope::Global, "Global {selection}")
        .unwrap();
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);

    assert_eq!(testing::book_template_text(&rt), "Global {selection}");
    assert_eq!(status(&rt), "Following global");
    assert!(use_global_disabled(&rt));
    // Its group sits 18 below the last stepper, as Settings' groups sit apart (#318 §9).
    let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
    let (stepper, group) = (rect("stepper-line-length"), rect("book-template-group"));
    assert_eq!(group[1] - (stepper[1] + stepper[3]), 18.0, "This book's gap");
    let tree = rt.accessibility_json().to_string();
    for text in [
        "This book",
        "Book prompt template",
        "Placeholders: {title} {author} {chapter} {selection}",
    ] {
        assert!(tree.contains(text), "{text:?} is in the panel");
    }

    retype(&mut rt, click, "Book {selection}");
    wait(&mut rt, 0.6);

    assert_eq!(saved(&library, id).as_deref(), Some("Book {selection}"));
    assert_eq!(status(&rt), "Custom template");
    assert!(!use_global_disabled(&rt));
    let global = library.library().prompt_template(PromptTemplateScope::Global).unwrap();
    assert_eq!(global.text, "Global {selection}", "the global template is untouched");

    retype(&mut rt, click, "Global {selection}");
    wait(&mut rt, 0.6);

    assert_eq!(saved(&library, id), None, "the global text back means following");
    assert_eq!(status(&rt), "Following global");
}

/// Use global drops the book's own template: the editor shows the global one (the default here),
/// *Following global*, Use global disabled, and the library keeps nothing for the book. By finger.
#[test]
fn use_global_clears_override() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    library
        .library()
        .save_prompt_template(PromptTemplateScope::Book(id), "Book {selection}")
        .unwrap();
    let mut rt = phone(&library);
    open_book_panel(&mut rt, id, tap);
    assert_eq!(testing::book_template_text(&rt), "Book {selection}");
    assert_eq!(status(&rt), "Custom template");

    let use_global = centre_of(&rt, "book-template-reset");
    tap(&mut rt, use_global);

    assert_eq!(saved(&library, id), None);
    assert_eq!(testing::book_template_text(&rt), DEFAULT_PROMPT_TEMPLATE);
    assert_eq!(status(&rt), "Following global");
    assert!(use_global_disabled(&rt));
    assert!(panel_open(&rt), "the panel stays open");
}

/// A change to the global template in Settings › AI shows in a book that follows it, the next time
/// its panel opens; a book with its own template keeps it.
#[test]
fn global_change_shows_in_a_following_book() {
    let library = TestLibrary::new();
    let following = library.seed_fixture("following");
    let own = library.seed_fixture("own");
    library
        .library()
        .save_prompt_template(PromptTemplateScope::Book(own), "Own {selection}")
        .unwrap();
    let mut rt = mac(&library);
    // Settings › AI: the global template, edited, then back to the library (which saves it).
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let ai = centre_of(&rt, "section-ai");
    click(&mut rt, ai);
    let field = centre_of(&rt, "template-field");
    click(&mut rt, field);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    typed(&mut rt, "New global {selection}");
    let back = centre_of(&rt, "settings-back");
    click(&mut rt, back);

    open_book_panel(&mut rt, following, click);
    assert_eq!(testing::book_template_text(&rt), "New global {selection}");
    assert_eq!(status(&rt), "Following global");

    press(&mut rt, Key::Escape);
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    open_book_panel(&mut rt, own, click);
    assert_eq!(testing::book_template_text(&rt), "Own {selection}");
    assert_eq!(status(&rt), "Custom template");
}

/// Keys typed in the book's editor are the editor's (ADR-0005's #249 addendum, rule 6 with the
/// panel open): Space is a space, the arrows move the caret, and Page Up/Down, Home and End do
/// nothing to the page. None of them turns it, and the panel stays open. Closed, → turns again.
#[test]
fn book_template_keys_never_turn_the_page() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);
    let before = at(&rt);
    retype(&mut rt, click, "ab");

    press(&mut rt, Key::Left);
    typed(&mut rt, "X");
    press(&mut rt, Key::Text(" ".into()));
    press(&mut rt, Key::Right);
    typed(&mut rt, "!");
    for key in [
        Key::PageDown,
        Key::PageUp,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::Left,
        Key::Right,
    ] {
        press(&mut rt, key.clone());
        assert_eq!(at(&rt), before, "{key:?} in the editor turned the page");
        assert!(panel_open(&rt), "{key:?} in the editor closed the panel");
    }

    assert_eq!(testing::book_template_text(&rt), "aX b!", "Space and the arrows edited");
    assert_eq!(at(&rt), before);
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt));
    press(&mut rt, Key::Right);
    assert_ne!(at(&rt), before, "closed, → turns");
}

/// Escape during an input method's composition is the composition's: the panel stays open and
/// nothing is closed or saved. Once the composition is done, Escape saves and closes.
#[test]
fn escape_during_composition_does_not_close() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);
    retype(&mut rt, click, "Book ");

    // A dead key's composition (⌥E on a US layout): the cheapest marked text to draw.
    rt.ime(Ime::Preedit("´".to_owned(), Some((2, 2)), Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(panel_open(&rt), "the composition took Escape");

    rt.ime(Ime::Preedit(String::new(), None, Vec::new()));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt), "then Escape closed the panel");
    assert_eq!(saved(&library, id).as_deref(), Some("Book "));
}

/// Escape in the editor saves an edit still waiting at once, then closes the panel; the page doesn't
/// turn, and nothing holds the keyboard focus after (the iPhone's keyboard goes down).
#[test]
fn escape_saves_then_closes() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);
    let before = at(&rt);
    retype(&mut rt, click, "Book {selection}");
    assert!(testing::book_template_waiting(&rt));

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);

    assert_eq!(
        saved(&library, id).as_deref(),
        Some("Book {selection}"),
        "saved in Escape's frame"
    );
    assert!(!testing::book_template_waiting(&rt));
    assert!(!panel_open(&rt));
    assert_focus_left_the_editor(&rt, "Escape");
    assert_eq!(at(&rt), before, "Escape turned the page");
}

/// A press outside the panel (its scrim) saves the edit, then closes the panel, with the keyboard up
/// on the phone: the editor lets go of the focus, so the keyboard goes down, and the press never
/// reaches the page (no turn, though it lands in the left edge zone). By finger and by click. So
/// does opening the panel's Theme listbox: the editor loses the focus, which saves (the listbox is a
/// modal of its own, #205).
#[test]
fn outside_press_saves_and_closes() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let cases: [(&str, Press); 2] = [("a tap", tap), ("a click", click)];
    for (i, (how, press_at)) in cases.into_iter().enumerate() {
        let mut rt = if how == "a tap" { phone(&library) } else { mac(&library) };
        open_book_panel(&mut rt, id, press_at);
        let text = format!("Book {i}");
        retype(&mut rt, press_at, &text);
        if how == "a tap" {
            rt.set_keyboard_inset(KEYBOARD);
            settle(&mut rt);
        }
        let before = at(&rt);

        // In an edge zone beside the panel: the left one on the Mac, the right one on the phone,
        // where the panel reaches the left edge (it hangs from "Aa", left of the ToC and Ask AI).
        press_at(&mut rt, if how == "a tap" { (380.0, 300.0) } else { (20.0, 300.0) });

        assert_eq!(saved(&library, id), Some(text), "{how}");
        assert!(!panel_open(&rt), "{how} closed the panel");
        assert_focus_left_the_editor(&rt, how);
        assert_eq!(at(&rt), before, "{how} turned the page");
    }

    // Opening the Theme listbox blurs the editor: the edit is saved before the typing stops.
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);
    retype(&mut rt, click, "Book listbox");
    assert!(testing::book_template_waiting(&rt));
    let trigger = centre_of(&rt, "theme-trigger");
    click(&mut rt, trigger);
    assert_eq!(saved(&library, id).as_deref(), Some("Book listbox"));
    assert!(panel_open(&rt));
}

/// VoiceOver can press Close book past the panel (the panel isn't modal, #262's review): Close
/// closes the panel first, so the edit still waiting is saved at once, to the book it was made in
/// and only that one. Opening another book after shows that book's own template.
#[test]
fn closing_the_book_by_voiceover_saves_to_its_own_book() {
    let library = TestLibrary::new();
    let first = library.seed_fixture("first");
    let second = library.seed_fixture("second");
    let mut rt = mac(&library);
    open_book_panel(&mut rt, first, click);
    retype(&mut rt, click, "First {selection}");
    assert!(testing::book_template_waiting(&rt));

    assert!(rt.accessibility_action("chrome-close", rune::a11y::Action::Click, None));
    settle(&mut rt);
    assert!(rt.state.book().is_none(), "Close book went back to the library");
    // Saved as Close went, not by the wake 0.5 s on.
    assert_eq!(saved(&library, first).as_deref(), Some("First {selection}"));
    assert!(!testing::book_template_waiting(&rt));
    open_book_panel(&mut rt, second, click);
    wait(&mut rt, 0.6);

    assert_eq!(saved(&library, first).as_deref(), Some("First {selection}"));
    assert_eq!(saved(&library, second), None, "the edit stayed out of the second book");
    assert_eq!(status(&rt), "Following global");
}

/// A loose book (`ook-macos <path>`) has no row to keep a template in, so its panel has no This
/// book group.
#[test]
fn loose_book_has_no_book_template() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);

    assert!(rt.presented("panel-theme").is_some(), "the reading settings are there");
    assert!(rt.presented("book-template-group").is_none());
    assert!(!rt.accessibility_json().to_string().contains("This book"));
}

/// With the This book group in the panel and its editor unfocused, nothing draws at rest: as the
/// panel opens, and after an edit has been saved and the editor let go (the focused editor's caret
/// blinks on wakes of its own, as the global one's does).
#[test]
fn not_animating_with_the_panel_editor_unfocused() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    open_book_panel(&mut rt, id, click);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "the panel open with its This book group");

    retype(&mut rt, click, "Book {selection}");
    wait(&mut rt, 0.6);
    assert_eq!(saved(&library, id).as_deref(), Some("Book {selection}"));
    // Shift-Tab, back to Use global (a press on the panel's empty paper keeps the editor's focus).
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    run_out(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("book-template-reset"));
    assert_still_for(&mut rt, 10.0, "after the save, the editor let go");
}

/// On the iPhone the panel's list ends above the software keyboard (rune-kit's popover fits it), and
/// the focused editor is revealed in it once the keyboard is up: the whole field shows between the
/// chrome and the keyboard's top.
#[test]
fn book_template_editor_clears_the_keyboard() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book_panel(&mut rt, id, tap);
    let field = centre_of(&rt, "book-template-field");
    tap(&mut rt, field);

    // UIKit raises the keyboard after the focus moved.
    rt.set_keyboard_inset(KEYBOARD);
    settle(&mut rt);
    run_out(&mut rt);

    let keyboard_top = PHONE.1 - KEYBOARD;
    let ([_, chrome_y, _, chrome_h], _) = rt.presented("chrome").expect("the chrome");
    let ([_, y, _, h], _) = rt.presented("book-template-field").expect("the editor");
    assert!(
        y + h <= keyboard_top + 0.5,
        "the editor's bottom {} is under the keyboard's top {keyboard_top}",
        y + h
    );
    assert!(
        y >= chrome_y + chrome_h,
        "the editor's top {y} is under the chrome, above the panel's list"
    );
    assert!(panel_open(&rt), "the panel stays open while editing");
}

/// In landscape (or on a small phone) the room left above the keyboard is shorter than the editor
/// (#262's review: 88–132 pt against its 208), so the reveal shows the editor's top, where a caret
/// put on its first line is, rather than its bottom.
#[test]
fn a_tall_editor_shows_its_top_above_the_keyboard() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(library.services(), LANDSCAPE, 3.0);
    rt.set_safe_area(LANDSCAPE_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    open_book_panel(&mut rt, id, tap);
    // The editor starts below the list's bottom: a finger scrolls the list up, then taps the
    // editor's first line.
    let (x, _) = centre_of(&rt, "panel-theme");
    rt.touch(1, TouchPhase::Started, x, 300.0, 0.0);
    for (i, y) in [280.0, 220.0, 160.0, 100.0, 60.0].into_iter().enumerate() {
        rt.frame(FRAME);
        rt.touch(1, TouchPhase::Moved, x, y, (i + 1) as f64 * FRAME);
    }
    rt.frame(0.3);
    rt.touch(1, TouchPhase::Ended, x, 60.0, 0.4);
    settle(&mut rt);
    run_out(&mut rt);
    let ([fx, fy, fw, _], _) = rt.presented("book-template-field").expect("the editor");
    tap(&mut rt, (fx + fw * 0.5, fy + 16.0));
    assert!(testing::book_template_focused(&rt), "the tap focused the editor");

    rt.set_keyboard_inset(LANDSCAPE_KEYBOARD);
    settle(&mut rt);
    run_out(&mut rt);

    let keyboard_top = LANDSCAPE.1 - LANDSCAPE_KEYBOARD;
    let ([_, chrome_y, _, chrome_h], _) = rt.presented("chrome").expect("the chrome");
    let ([_, y, _, h], _) = rt.presented("book-template-field").expect("the editor");
    assert!(
        h > keyboard_top - (chrome_y + chrome_h),
        "the editor ({h} pt) is taller than the room"
    );
    assert!(
        y >= chrome_y + chrome_h && y + 30.0 <= keyboard_top,
        "the editor's top {y} shows between the chrome's bottom {} and the keyboard's top {keyboard_top}",
        chrome_y + chrome_h
    );
}
