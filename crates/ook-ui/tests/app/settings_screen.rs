//! The Settings screen (#206): reached from the library's gear, a third **screen** that replaces
//! the library, with "Reader theme" (the panel's controls, one component) and "Acknowledgements"
//! (#170, the generated notices). A sidebar on a wide window; on a phone a list that opens one
//! section. Input goes in as the platform sends it: a click on the Mac, a finger on the phone.

use ook_core::{Choice, Theme};
use ook_ui::testing::{self, TestLibrary, settle};
use rune::a11y::Action;
use rune::{Key, KeyEvent, Mods, WheelEvent};

use crate::notices::{font_files, hypher_languages};
use crate::settings::{Rt, centre_of, click, press, tap};
use crate::theme::{assert_still_for, capture, paper_of, pixel, run_out};

/// An iPhone in portrait at 3×, with its safe-area insets (top, right, bottom, left).
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

fn mac(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

fn phone(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    // The headless runtime reports the macOS host's traffic lights; an iPhone has none.
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// The accessibility tree as text, for what it names.
fn tree(rt: &Rt) -> String {
    rt.accessibility_json().to_string()
}

fn on_screen(rt: &Rt, key: &str) -> bool {
    rt.presented(key).is_some()
}

/// The library is the screen: its header and the Settings screen's absence.
fn library_shows(rt: &Rt) -> bool {
    on_screen(rt, "library") && !on_screen(rt, "settings-screen")
}

/// The Settings screen is the screen, and the library isn't drawn under it.
fn settings_shows(rt: &Rt) -> bool {
    on_screen(rt, "settings-screen") && !on_screen(rt, "library") && !on_screen(rt, "library-add")
}

/// Picks `option` from the listbox `trigger` opens, then runs out Rune's press and listbox springs.
fn picked(rt: &mut Rt, trigger: &str, option: &str, how: fn(&mut Rt, (f32, f32))) {
    let at = centre_of(rt, trigger);
    how(rt, at);
    run_out(rt);
    let at = centre_of(rt, option);
    how(rt, at);
    run_out(rt);
}

/// The gear in the library's header opens the Settings screen in place of the library, and its
/// back button (and Escape) comes back, by a finger on the phone and a click on the Mac. Edit
/// mode is left on the way in, as Add leaves it.
#[test]
fn settings_screen_opens_from_library_and_back() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("pg1661.epub");
    for (mut rt, press_at) in [
        (phone(&library), tap as fn(&mut Rt, (f32, f32))),
        (mac(&library), click as fn(&mut Rt, (f32, f32))),
    ] {
        assert!(library_shows(&rt));
        // In edit mode: opening Settings leaves it.
        let edit = centre_of(&rt, "edit-toggle");
        press_at(&mut rt, edit);
        assert!(
            on_screen(&rt, &format!("delete-{id}")),
            "edit mode shows the delete buttons"
        );
        let gear = centre_of(&rt, "library-settings");
        press_at(&mut rt, gear);
        assert!(settings_shows(&rt), "the gear opened the Settings screen");
        assert!(rt.state.book().is_none(), "Settings is no book view");

        let back = centre_of(&rt, "settings-back");
        press_at(&mut rt, back);
        assert!(library_shows(&rt), "the back button came back to the library");
        assert!(
            !on_screen(&rt, &format!("delete-{id}")),
            "opening Settings left edit mode"
        );

        // Escape is the same step back.
        let gear = centre_of(&rt, "library-settings");
        press_at(&mut rt, gear);
        assert!(settings_shows(&rt));
        press(&mut rt, Key::Escape);
        assert!(library_shows(&rt), "Escape came back to the library");
    }
}

/// A change made on the Settings screen (the theme and the font size, from the same controls as
/// the panel) is saved and shows on the next book opened: its page is on Night paper and laid out
/// at the larger size.
#[test]
fn settings_screen_changes_apply_to_next_open() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("pg1661.epub");
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    assert!(settings_shows(&rt));
    picked(&mut rt, "theme-trigger", "theme-option-night", click);
    let up = centre_of(&rt, "font-size-up");
    click(&mut rt, up);
    assert_eq!(rt.state.settings().theme, Theme::Night);
    assert_eq!(rt.state.settings().typography.font_size, 125);
    let saved = library.library().settings().unwrap();
    assert_eq!(
        (saved.theme, saved.typography.font_size),
        (Theme::Night, 125),
        "saved on the change"
    );

    let back = centre_of(&rt, "settings-back");
    click(&mut rt, back);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    let book = rt.state.book().expect("the book opened");
    assert_eq!(book.typography().font_size, 125, "the book opened at the larger size");
    let shot = capture(&mut rt, "book");
    let [px, py] = testing::page_origin(&rt);
    assert_eq!(
        paper_of(pixel(&shot, 2.0, (px + 4.0, py + 4.0))),
        Some(Theme::Night),
        "the page is on Night paper"
    );
}

/// The Settings screen is drawn in the theme: its paper, wherever nothing sits, follows a change
/// made on it, and the sidebar's open entry and the controls are drawn too.
#[test]
fn settings_screen_follows_theme() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    // In the margin beside the Reader theme's group.
    let paper = |rt: &mut Rt| paper_of(pixel(&capture(rt, "settings-screen"), 2.0, (795.0, 550.0)));
    assert_eq!(paper(&mut rt), Some(Theme::Day));
    for theme in [Theme::Night, Theme::Sepia, Theme::Day] {
        picked(
            &mut rt,
            "theme-trigger",
            &format!("theme-option-{}", theme.slug()),
            click,
        );
        assert_eq!(rt.state.theme(), theme, "the screen's theme moved");
        assert_eq!(paper(&mut rt), Some(theme), "the paper isn't {theme:?}'s");
    }
}

/// On a phone the sections are a list, and one opens at a time: a section's own back button
/// goes back to the list, and the list's to the library.
#[test]
fn settings_screen_narrow_opens_one_section() {
    let library = TestLibrary::new();
    let mut rt = phone(&library);
    let gear = centre_of(&rt, "library-settings");
    tap(&mut rt, gear);
    assert!(settings_shows(&rt));
    // The list: both sections, no controls, no sidebar.
    assert!(on_screen(&rt, "settings-list"), "a narrow window shows the list");
    assert!(!on_screen(&rt, "settings-sidebar"), "a sidebar doesn't fit a phone");
    assert!(on_screen(&rt, "section-reader-theme") && on_screen(&rt, "section-acknowledgements"));
    assert!(!on_screen(&rt, "font-size-up"), "no controls until a section opens");
    assert!(tree(&rt).contains("Back to library"));

    // Reader theme opens alone, with its controls, and the list is gone.
    let section = centre_of(&rt, "section-reader-theme");
    tap(&mut rt, section);
    assert!(
        on_screen(&rt, "font-size-up") && on_screen(&rt, "theme-trigger"),
        "the controls opened"
    );
    assert!(
        !on_screen(&rt, "settings-list") && !on_screen(&rt, "notices"),
        "one section at a time"
    );
    assert!(tree(&rt).contains("Back to settings"));
    // The same step: its back button goes to the list, not the library.
    let back = centre_of(&rt, "settings-back");
    tap(&mut rt, back);
    assert!(on_screen(&rt, "settings-list") && !on_screen(&rt, "font-size-up"));
    assert!(settings_shows(&rt), "back from a section stays on the Settings screen");

    // Acknowledgements opens alone; Escape goes back as the button does.
    let section = centre_of(&rt, "section-acknowledgements");
    tap(&mut rt, section);
    assert!(on_screen(&rt, "notices") && !on_screen(&rt, "font-size-up"));
    press(&mut rt, Key::Escape);
    assert!(on_screen(&rt, "settings-list"), "Escape went back to the list");
    let back = centre_of(&rt, "settings-back");
    tap(&mut rt, back);
    assert!(library_shows(&rt), "the list's back button went to the library");
}

/// With a picker's listbox open over a section, every way to the back button lands on the listbox
/// first: a tap on the button, Escape and a screen reader's press (rune-kit's listbox is a modal
/// that takes the rest). Each closes only the listbox; the section and the screen stay. Tried as
/// the reach for the "unreachable" listbox resets (#213's review) on this screen: none gets
/// there, so the screen has no reset of its own for it.
#[test]
fn back_closes_only_an_open_listbox_first() {
    let library = TestLibrary::new();
    let mut rt = phone(&library);
    let gear = centre_of(&rt, "library-settings");
    tap(&mut rt, gear);
    let section = centre_of(&rt, "section-reader-theme");
    tap(&mut rt, section);
    let open_font = |rt: &mut Rt| {
        let trigger = centre_of(rt, "font-trigger");
        tap(rt, trigger);
        run_out(rt);
        assert!(on_screen(rt, "font-option-sans"), "the Font listbox opened");
    };
    let in_section = |rt: &Rt| on_screen(rt, "font-size-up") && !on_screen(rt, "settings-list");

    // A finger on the back button.
    open_font(&mut rt);
    let back = centre_of(&rt, "settings-back");
    tap(&mut rt, back);
    run_out(&mut rt);
    assert!(
        !on_screen(&rt, "font-option-sans") && in_section(&rt),
        "a tap on back closed the listbox only"
    );

    // Escape.
    open_font(&mut rt);
    press(&mut rt, Key::Escape);
    run_out(&mut rt);
    assert!(
        !on_screen(&rt, "font-option-sans") && in_section(&rt),
        "Escape closed the listbox only"
    );

    // A screen reader's press on the button, past the scrim: refused, the listbox stays up.
    open_font(&mut rt);
    let pressed = rt.accessibility_action_by_role("button", "Back to settings", Action::Click, None);
    settle(&mut rt);
    assert_ne!(pressed, Ok(true), "a screen reader reached back under the listbox");
    assert!(on_screen(&rt, "font-option-sans") && in_section(&rt));
}

/// No book opens from the Settings screen: the library isn't in the tree under it, so a screen
/// reader's press on a cover's button is refused (the reach tried for "a book opens while the
/// Settings screen shows", which would leave both screens' state set).
#[test]
fn no_cover_is_pressable_from_the_settings_screen() {
    let library = TestLibrary::new();
    library.seed_fixture("pg1661.epub");
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let pressed =
        rt.accessibility_action_by_role("button", "Open The Adventures of Sherlock Holmes", Action::Click, None);
    settle(&mut rt);
    assert_ne!(
        pressed,
        Ok(true),
        "a screen reader pressed a cover under the Settings screen"
    );
    assert!(rt.state.book().is_none() && settings_shows(&rt));
}

/// A wide window shows the sidebar and the Reader theme at once (the screen opens on it), and
/// choosing Acknowledgements swaps the content beside the same sidebar.
#[test]
fn settings_screen_wide_shows_sidebar_beside_the_section() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    assert!(on_screen(&rt, "settings-sidebar") && !on_screen(&rt, "settings-list"));
    assert!(on_screen(&rt, "font-size-up"), "the screen opens on the Reader theme");
    assert!(tree(&rt).contains("Back to library"), "no list to go back to");
    let section = centre_of(&rt, "section-acknowledgements");
    click(&mut rt, section);
    assert!(on_screen(&rt, "notices") && on_screen(&rt, "settings-sidebar"));
    assert!(!on_screen(&rt, "font-size-up"));
    // No list to go back to: back, here, is the library.
    let back = centre_of(&rt, "settings-back");
    click(&mut rt, back);
    assert!(
        library_shows(&rt),
        "a wide window's back button goes to the library from any section"
    );
}

/// The gear is there whatever the library's state: with no data folder the library only says so,
/// and the Settings screen still opens and holds a change in memory (nothing to save it to).
#[test]
fn settings_screen_opens_without_a_library() {
    let mut rt = testing::headless(
        ook_ui::Services {
            data: None,
            ..testing::services()
        },
        (800.0, 600.0),
        2.0,
    );
    // `testing::services()` opens a loose book; Close shows the library's "no folder" notice.
    settle(&mut rt);
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert!(
        on_screen(&rt, "library-notice") && !on_screen(&rt, "library-add"),
        "the library failed to open"
    );
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    assert!(settings_shows(&rt));
    picked(&mut rt, "theme-trigger", "theme-option-night", click);
    assert_eq!(rt.state.theme(), Theme::Night, "the change applied, in memory");
}

/// The crate list keeps its lines and a paragraph of prose wraps to the window (#206): the rows
/// the section draws are the notices' paragraphs, reflowed only where that loses nothing.
#[test]
fn acknowledgements_keep_lists_and_wrap_prose() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let section = centre_of(&rt, "section-acknowledgements");
    click(&mut rt, section);
    let tree = tree(&rt);
    // The intro is two source lines (hard-wrapped at 100) drawn as one paragraph.
    assert!(
        tree.contains("below. Each part keeps"),
        "prose isn't joined: the hard wrap shows"
    );
    // The fonts' block keeps its indented lines apart.
    assert!(tree.contains("Font: Literata\\n"), "a structured block lost its lines");
    // The type (#318 §9): the title is the section's heading, 30 on a 35 line; prose 13 on a
    // 1.5× line, 10 under each paragraph; the parts apart by a 13 % hairline.
    let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
    assert_eq!(rect("notice-0")[3], 35.0, "the title's line");
    let body = rect("notice-1")[3] - 10.0;
    assert!(
        body > 0.0 && (body / 19.5 - (body / 19.5).round()).abs() < 0.01,
        "the intro's {body} pt isn't whole 19.5 pt lines"
    );
    let rule = rect("notice-2");
    assert_eq!(rule[3], 1.0, "the rule");
    let line = pixel(
        &capture(&mut rt, "settings-screen"),
        2.0,
        (rule[0] + 40.0, rule[1] + 0.5),
    );
    let (paper, ink) = Theme::Day.colors();
    assert!(
        (0..3).all(|c| line[c] < paper[c] && line[c] > ink[c]) && paper[0] - line[0] >= 20,
        "no hairline between the parts: {line:?}"
    );
}

/// Scrolls the open section by `dy` with a wheel over it.
fn scroll(rt: &mut Rt, dy: f32) {
    let (x, y) = (500.0, 300.0);
    rt.pointer_move(x, y);
    rt.wheel_event(WheelEvent::new(0.0, dy).at(x, y));
    settle(rt);
}

/// Acknowledgements lists every font and every hyphenation pattern the app bundles, with their
/// copyright lines: read from the screen, scrolling to them. The lists come from the tree
/// (`font_files`, `hypher_languages`), so a font or pattern added there and missing here fails.
#[test]
fn acknowledgements_list_every_bundled_font_and_pattern() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let section = centre_of(&rt, "section-acknowledgements");
    click(&mut rt, section);

    // The families the faces' files name: `Literata-Bold.ttf` is "Literata".
    let mut needles: Vec<String> = font_files()
        .into_iter()
        .map(|(name, _)| name.split('-').next().unwrap().to_owned())
        .collect();
    needles.sort();
    needles.dedup();
    let families = needles.len();
    needles.extend(hypher_languages().into_iter().map(|l| format!("hypher language: {l}")));
    needles.push("Reserved Font Name".into());
    assert!(families >= 5, "the fonts were read: {needles:?}");

    let mut missing: Vec<&String> = needles.iter().collect();
    let mut seen = String::new();
    for step in 0..120 {
        let tree = tree(&rt);
        // The tree spells font names as the files do (no spaces): match them loosely.
        let squashed = tree.replace(' ', "");
        missing.retain(|n| !(tree.contains(n.as_str()) || squashed.contains(&n.replace(' ', ""))));
        if missing.is_empty() {
            break;
        }
        seen = format!("after {step} scrolls: {missing:?}");
        scroll(&mut rt, -600.0);
    }
    assert!(missing.is_empty(), "never shown on the Acknowledgements screen: {seen}");
}

/// The highest-numbered notice row on screen, and its element.
fn last_notice_shown(rt: &Rt) -> Option<(usize, rune::ElementInfo)> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let i = e.key.as_deref()?.strip_prefix("notice-")?.parse::<usize>().ok()?;
            Some((i, e))
        })
        .max_by_key(|(i, _)| *i)
}

/// Words alone: the drawn row joins the file's hard wraps.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Wheels the open Acknowledgements to its end, over the section, until another wheel moves
/// nothing; then the last row drawn is the notices' last paragraph (the end of the file, found by
/// being last, not by its index), and it sits whole inside the section's scroll and the window.
fn assert_last_notice_in_view(rt: &mut Rt, (width, height): (f32, f32), place: &str) {
    let ([sx, sy, sw, sh], _) = rt.presented("settings-section").expect("the section's scroll");
    let (x, y) = (sx + sw * 0.5, sy + sh * 0.5);
    let mut was = None;
    for _ in 0..400 {
        rt.pointer_move(x, y);
        rt.wheel_event(WheelEvent::new(0.0, -20_000.0).at(x, y));
        settle(rt);
        let now = last_notice_shown(rt).map(|(i, e)| (i, e.rect));
        if now.is_some() && now == was {
            break;
        }
        was = now;
    }
    let (_, last) = last_notice_shown(rt).expect("a notice row");
    let end = ook_ui::NOTICES
        .split("\n\n")
        .filter(|p| !p.trim().is_empty())
        .last()
        .expect("the notices end in a paragraph");
    assert_eq!(
        words(last.text.as_deref().unwrap_or_default()),
        words(end),
        "{place}: the scroll stopped short of the last notice"
    );
    let [x, y, w, h] = last.rect;
    assert!(
        y >= sy && y + h <= (sy + sh).min(height) && x >= sx && x + w <= (sx + sw).min(width),
        "{place}: the last notice {:?} isn't whole in the scroll {:?}",
        last.rect,
        [sx, sy, sw, sh]
    );
}

/// The last notice can be reached (#318 §9): scrolled to the end, the end of the file's last
/// notice sits whole in view, on a Mac window and on the phone. On the phone the title is the
/// narrow section heading, 26 on a 30 line.
#[test]
fn the_last_notice_scrolls_into_view() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let section = centre_of(&rt, "section-acknowledgements");
    click(&mut rt, section);
    assert_last_notice_in_view(&mut rt, (800.0, 600.0), "800 × 600");

    let mut rt = phone(&library);
    let gear = centre_of(&rt, "library-settings");
    tap(&mut rt, gear);
    let section = centre_of(&rt, "section-acknowledgements");
    tap(&mut rt, section);
    let ([.., h], _) = rt.presented("notice-0").expect("the title");
    assert_eq!(h, 30.0, "the narrow title's line");
    assert_last_notice_in_view(&mut rt, PHONE, "390 × 844");
}

/// Cmd-C, as the window sends it: the clipboard write it asks for, if any.
fn copy(rt: &mut Rt) -> Option<String> {
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    rt.copy_request.as_ref().map(|w| w.content().text().to_owned())
}

/// The notices are selectable text (#206): a mouse drag from the title's start into the first
/// paragraph, then Cmd-C, asks the clipboard for the title and the paragraph's start.
#[test]
fn acknowledgements_text_is_selectable() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    let section = centre_of(&rt, "section-acknowledgements");
    click(&mut rt, section);
    let ([x, y, _, h], _) = rt.presented("notice-0").expect("the title row");
    let ([_, y1, _, h1], _) = rt.presented("notice-1").expect("the first paragraph");
    // From a hair inside the title's first letter to the first paragraph's first line.
    let (from, to) = ((x + 2.0, y + h * 0.5), (x + 200.0, y1 + h1.min(40.0) * 0.5));
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(0.05);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
    let copied = copy(&mut rt).expect("Cmd-C asked for a copy");
    assert!(copied.starts_with("Ook: third-party notices"), "{copied:?}");
    assert!(
        copied.contains("Ook is built from"),
        "the selection reached the next row: {copied:?}"
    );
}

/// On the iPhone one tap closes the edit menu and clears the selection in the notices too, as on the
/// page (#417).
#[test]
fn tap_with_edit_menu_up_clears_selection_in_acknowledgements() {
    let library = TestLibrary::new();
    let services = ook_ui::Services {
        ios: true,
        ..library.services()
    };
    let mut rt = testing::headless(services, PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    settle(&mut rt);
    for key in ["library-settings", "section-acknowledgements"] {
        let at = centre_of(&rt, key);
        click(&mut rt, at);
    }
    let (x, y) = centre_of(&rt, "notice-0");
    crate::selection::long_press(&mut rt, (x, y));
    assert!(rt.selected_text().is_some(), "nothing selected");
    let (_, below) = centre_of(&rt, "notice-1");
    crate::speak::tap_closing_menu(&mut rt, (x, below));
    assert_eq!(rt.selected_text(), None);
}

/// The Settings screen draws nothing at rest, in each state: the list on a phone, a section
/// open, the Theme listbox open over it, after a change, and Acknowledgements.
#[test]
fn not_animating_on_settings_screen() {
    let library = TestLibrary::new();
    let mut rt = phone(&library);
    let gear = centre_of(&rt, "library-settings");
    tap(&mut rt, gear);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "the list");
    let section = centre_of(&rt, "section-reader-theme");
    tap(&mut rt, section);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "Reader theme");
    let trigger = centre_of(&rt, "font-trigger");
    tap(&mut rt, trigger);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "the Font listbox open");
    let night = centre_of(&rt, "font-option-sans");
    tap(&mut rt, night);
    run_out(&mut rt);
    let up = centre_of(&rt, "font-size-up");
    tap(&mut rt, up);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "after a change");
    let back = centre_of(&rt, "settings-back");
    tap(&mut rt, back);
    let section = centre_of(&rt, "section-acknowledgements");
    tap(&mut rt, section);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "Acknowledgements");
    // Scrolled: virtual rows mount and unmount, and the frame after must be the last.
    let mut wide = mac(&library);
    let gear = centre_of(&wide, "library-settings");
    click(&mut wide, gear);
    let section = centre_of(&wide, "section-acknowledgements");
    click(&mut wide, section);
    scroll(&mut wide, -900.0);
    run_out(&mut wide);
    assert_still_for(&mut wide, 10.0, "Acknowledgements, scrolled");
}

/// The Settings screen's accessibility shape: a main region named "Settings", the back button,
/// the heading, the sections as navigation, and the Reader theme's controls named with their
/// values ("Font size, 100%", "Decrease font size").
#[test]
fn a11y_settings() {
    let library = TestLibrary::new();
    let mut rt = mac(&library);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    ook_testkit::assert_json_golden("crates/ook-ui/tests/golden/a11y/settings.json", &crate::a11y_json(&rt));
}
