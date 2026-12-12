//! The reading settings panel (#203): the header's "Aa" button, the popover below it and the
//! Theme picker in it, as a surface over the page (ADR-0005 rule 1).

use ook_core::Theme;
use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

pub(crate) type Rt = Runtime<ook_ui::State>;

/// pg1661's "The Red-Headed League" in an 800 × 600 window at 2×, settled.
pub(crate) fn league(services: Services) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..services
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    rt
}

pub(crate) fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

pub(crate) fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub(crate) fn press(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// The centre of the element keyed `key` as presented, in window points.
pub(crate) fn centre_of(rt: &Rt, key: &str) -> (f32, f32) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen"));
    (x + w * 0.5, y + h * 0.5)
}

pub(crate) fn panel_open(rt: &Rt) -> bool {
    rt.presented("panel-list").is_some()
}

/// Whether the Theme listbox is on screen, once a closing one has faded out (rune-kit fades it
/// over about a quarter of a second).
fn listbox_open(rt: &mut Rt) -> bool {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.presented("theme-option-night").is_some()
}

pub(crate) fn toc_open(rt: &Rt) -> bool {
    rt.presented("toc-list").is_some()
}

/// Opens the panel with a tap on the header's "Aa" button.
pub(crate) fn open_panel(rt: &mut Rt) {
    let at = centre_of(rt, "chrome-settings");
    tap(rt, at);
    assert!(panel_open(rt), "the panel opened");
}

/// Opens the Theme picker's listbox with a tap on it.
fn open_listbox(rt: &mut Rt) {
    let at = centre_of(rt, "theme-trigger");
    tap(rt, at);
    assert!(listbox_open(rt), "the Theme listbox opened");
    assert!(panel_open(rt), "the panel stays open under its listbox");
}

/// The page on screen, as an index in its chapter, and its chapter.
pub(crate) fn at(rt: &Rt) -> (Option<usize>, usize) {
    let book = rt.state.book().expect("a book");
    (book.spine_index(), book.current())
}

/// The Rune check (#203, #201's table): a rune-kit `Select` inside the panel's `Popover` opens
/// over it, and picking an option closes only the listbox and applies the pick, by a finger and
/// by the mouse.
#[test]
fn select_inside_panel_opens_and_picks() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    open_listbox(&mut rt);
    let night = centre_of(&rt, "theme-option-night");
    tap(&mut rt, night);
    assert!(!listbox_open(&mut rt), "picking closes the listbox");
    assert!(panel_open(&rt), "picking leaves the panel open");
    assert_eq!(rt.state.settings().theme, Theme::Night);

    let trigger = centre_of(&rt, "theme-trigger");
    click(&mut rt, trigger);
    assert!(listbox_open(&mut rt), "a click opens the listbox");
    let sepia = centre_of(&rt, "theme-option-sepia");
    click(&mut rt, sepia);
    assert!(!listbox_open(&mut rt), "picking closes the listbox");
    assert!(panel_open(&rt), "picking leaves the panel open");
    assert_eq!(rt.state.settings().theme, Theme::Sepia);
}

/// Escape closes the open listbox first and the panel second, and so does a press outside both
/// (the listbox's scrim, then the panel's): neither turns the page (#201's overlap table).
#[test]
fn escape_closes_listbox_then_panel() {
    let mut rt = league(testing::services());
    let before = at(&rt);
    open_panel(&mut rt);
    open_listbox(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!listbox_open(&mut rt), "Escape closes the listbox");
    assert!(panel_open(&rt), "the first Escape leaves the panel open");
    press(&mut rt, Key::Escape);
    assert!(!panel_open(&rt), "the second Escape closes the panel");

    // Outside both, in the page's left edge zone.
    open_panel(&mut rt);
    open_listbox(&mut rt);
    tap(&mut rt, (20.0, 500.0));
    assert!(!listbox_open(&mut rt), "a tap outside closes the listbox");
    assert!(panel_open(&rt), "the first tap outside leaves the panel open");
    tap(&mut rt, (20.0, 500.0));
    assert!(!panel_open(&rt), "the second tap outside closes the panel");
    assert_eq!(at(&rt), before, "a press that closed something turned the page");
    assert_eq!(rt.state.settings().theme, Theme::Day, "nothing was picked");
}
