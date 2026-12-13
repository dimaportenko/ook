//! VoiceOver turns pages (#220, slice 9's ticket 3): the page's "Next page" and "Previous page"
//! actions, the turn buttons, the announcement and the focus move. VoiceOver is
//! `Runtime::accessibility_action`, as assistive technology sends it: a custom action by the id
//! the tree publishes, a button's activation as `Click`. Announcements are read where a screen
//! reader hears them, the tree's live region (`Role::Status`).

use ook_core::Spot;
use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::accesskit::{Action, ActionData, Node, Role, TreeUpdate};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

const FRAME: f64 = 1.0 / 120.0;
/// A Mac window at 2×: its page is 800 × 528 pt, below the titlebar band and the chrome.
const MAC: (f32, f32) = (800.0, 600.0);
/// An iPhone in portrait, at 3×, and its safe-area insets (top, right, bottom, left).
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

/// pg1661's spine item `spine` on a Mac-sized runtime, settled.
fn mac_at(spine: usize) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(spine),
            ..testing::services()
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    rt
}

/// The Red-Headed League (spine 3), on a Mac.
fn league() -> Rt {
    mac_at(3)
}

/// The Red-Headed League on an iPhone-sized runtime, settled.
fn phone() -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::services()
        },
        PHONE,
        3.0,
    );
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

fn spot(rt: &Rt) -> Spot {
    rt.state.book().expect("a book").spot().expect("a page")
}

fn page_count(rt: &Rt) -> usize {
    rt.state.book().expect("a book").pages().len()
}

fn node<'a>(tree: &'a TreeUpdate, key: &str) -> Option<&'a Node> {
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .map(|(_, n)| n)
}

/// The labels of the custom actions the element `key` offers, in order.
fn actions_on(rt: &Rt, key: &str) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let node = node(&tree, key).unwrap_or_else(|| panic!("no node {key}"));
    node.custom_actions().iter().map(|a| a.description.clone()).collect()
}

/// VoiceOver picks `label` from the Actions rotor on element `key`: true when the element offers
/// it and Rune took it. It runs in the next frame.
fn act(rt: &mut Rt, key: &str, label: &str) -> bool {
    let tree = rt.accessibility_tree();
    let Some(id) =
        node(&tree, key).and_then(|n| n.custom_actions().iter().find(|a| a.description == label).map(|a| a.id))
    else {
        return false;
    };
    rt.accessibility_action(key, Action::CustomAction, Some(ActionData::CustomAction(id)))
}

/// [`act`] on the page on screen's document.
fn act_here(rt: &mut Rt, label: &str) -> bool {
    let key = page_key(rt);
    act(rt, &key, label)
}

/// What the screen reader was last asked to say: the live region's words, less the zero-width
/// space Rune adds to every other announcement so that the same words said again are a change.
fn announced(rt: &Rt) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Status)
        .and_then(|(_, n)| n.label().map(|l| l.trim_end_matches('\u{200b}').to_string()))
}

fn focus(rt: &Rt) -> Option<&str> {
    rt.presented_focus_key()
}

/// The key of the node the accessibility tree says has the focus: what a screen reader moves to.
fn native_focus(rt: &Rt) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .and_then(|(_, n)| n.author_id().map(str::to_string))
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Turns to the current chapter's last page by key.
fn to_last_page(rt: &mut Rt) {
    while spot(rt).page + 1 < page_count(rt) {
        key(rt, Key::Right);
    }
}

/// The page's document key for the page on screen (the current chapter's own numbering).
fn page_key(rt: &Rt) -> String {
    format!("page-{}", spot(rt).page)
}

/// VoiceOver's Next page on the page's document turns, and the turn is announced in the frame
/// that turns it (#216's budget: "the announcement and the turn in the same frame").
#[test]
fn next_page_action_turns_and_announces() {
    let mut rt = league();
    let count = page_count(&rt);
    assert_eq!(announced(&rt), None, "something was announced on opening");
    assert!(act(&mut rt, "page-0", "Next page"), "the document offers Next page");
    rt.frame(FRAME);
    assert_eq!(spot(&rt).page, 1, "Next page didn't turn in its frame");
    assert_eq!(announced(&rt), Some(format!("Page 2 of {count}")));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1, "turned more than once");
}

#[test]
fn previous_page_action_turns_back() {
    let mut rt = league();
    let count = page_count(&rt);
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Right);
    assert!(act(&mut rt, "page-2", "Previous page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1);
    assert_eq!(announced(&rt), Some(format!("Page 2 of {count}")));
}

/// At the book's first page there's no Previous page, as an action or a button, and at its last
/// no Next page: VoiceOver never offers a turn that does nothing. Elsewhere, both, Next first.
#[test]
fn actions_absent_at_book_ends() {
    let both = ["Next page", "Previous page"];
    let rt = league();
    assert_eq!(actions_on(&rt, "page-0"), both, "a chapter's first page, mid-book");
    let tree = rt.accessibility_tree();
    assert!(node(&tree, "turn-previous").is_some() && node(&tree, "turn-next").is_some());

    // The cover: the book's first page.
    let rt = mac_at(0);
    assert_eq!(actions_on(&rt, "page-0"), ["Next page"]);
    let tree = rt.accessibility_tree();
    assert!(
        node(&tree, "turn-previous").is_none(),
        "a Previous page button on the first page"
    );
    assert!(node(&tree, "turn-next").is_some());

    // The last chapter's last page: the book's last.
    let spines = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub"))
        .expect("the fixture opens")
        .spine()
        .len();
    let mut rt = mac_at(spines - 1);
    to_last_page(&mut rt);
    let last = page_key(&rt);
    assert_eq!(actions_on(&rt, &last), ["Previous page"]);
    let tree = rt.accessibility_tree();
    assert!(
        node(&tree, "turn-next").is_none(),
        "a Next page button on the last page"
    );
    assert!(node(&tree, "turn-previous").is_some());
    let text = format!("text-{}-0", spot(&rt).page);
    assert_eq!(actions_on(&rt, &text), ["Previous page"], "the last page's text");
}

/// iOS's VoiceOver never lands on the page's document (Rune's iOS bridge flattens it into its
/// paragraphs, and drops its actions: the simulator walk on #220), so every paragraph and heading
/// of the page on screen carries the turns too, and they turn as the document's do.
#[test]
fn paragraphs_carry_turn_actions() {
    let mut rt = league();
    let layers = rt
        .state
        .book()
        .unwrap()
        .layers(spot(&rt))
        .expect("laid out")
        .texts
        .len();
    assert!(layers > 3, "{layers} layers");
    let both = ["Next page", "Previous page"];
    for k in 0..layers {
        assert_eq!(actions_on(&rt, &format!("text-0-{k}")), both, "text-0-{k}");
    }

    // The heading turns, and a paragraph turns.
    assert!(act(&mut rt, "text-0-0", "Next page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1);
    assert!(act(&mut rt, "text-1-2", "Previous page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 0);
}

/// The keys of the tree's nodes in reading order (depth first).
fn reading_order(rt: &Rt) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let mut out = Vec::new();
    let mut stack = vec![tree.tree.as_ref().expect("a tree").root];
    while let Some(id) = stack.pop() {
        let Some((_, n)) = tree.nodes.iter().find(|(i, _)| *i == id) else {
            continue;
        };
        if let Some(key) = n.author_id() {
            out.push(key.to_string());
        }
        stack.extend(n.children().iter().rev());
    }
    out
}

/// The turn buttons (decision 5 on #216): "Previous page" reads after the header and before the
/// page's text, "Next page" after it, so swiping on through a page ends on Next page. Each is a
/// labelled button, and activating it (VoiceOver's double tap, VO+Space) turns that way.
#[test]
fn turn_buttons_read_before_and_after_the_page() {
    let mut rt = league();
    let count = page_count(&rt);
    key(&mut rt, Key::Right);
    let order = reading_order(&rt);
    let at = |key: &str| {
        order
            .iter()
            .position(|k| k == key)
            .unwrap_or_else(|| panic!("{key} in {order:?}"))
    };
    let last_text = order
        .iter()
        .rposition(|k| k.starts_with("text-1-"))
        .expect("the page's text");
    assert!(at("chrome-toc") < at("turn-previous"), "{order:?}");
    assert!(at("turn-previous") < at("page-1"), "{order:?}");
    assert!(last_text < at("turn-next"), "{order:?}");

    let tree = rt.accessibility_tree();
    for (key, label) in [("turn-previous", "Previous page"), ("turn-next", "Next page")] {
        let button = node(&tree, key).expect(key);
        assert_eq!((button.role(), button.label()), (Role::Button, Some(label)));
        assert!(button.supports_action(Action::Click), "{key} can't be activated");
    }

    assert!(rt.accessibility_action("turn-next", Action::Click, None));
    rt.frame(FRAME);
    assert_eq!(spot(&rt).page, 2, "Next page didn't turn in its frame");
    assert_eq!(announced(&rt), Some(format!("Page 3 of {count}")));
    settle(&mut rt);
    assert!(rt.accessibility_action("turn-previous", Action::Click, None));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1);
}

/// The turn buttons take no presses: a tap, a click or a swipe in an edge zone, under a button,
/// is the page's, and turns exactly once (ADR-0005: the arbiter decides, not the button).
#[test]
fn turn_buttons_do_not_take_taps() {
    // A finger: a tap under Next page, then one under Previous page.
    let mut rt = phone();
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    rt.touch(1, TouchPhase::Started, cx, cy, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, cx, cy, 0.0);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1, "a tap under Next page");
    let [x, y, w, h] = rt.presented("turn-previous").expect("the Previous page button").0;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    rt.touch(1, TouchPhase::Started, cx, cy, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, cx, cy, 0.0);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 0, "a tap under Previous page");

    // A swipe to the left that starts under Next page: one page on.
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (x0, y0) = (x + w * 0.5, y + h * 0.5);
    let mut t = 0.0;
    rt.touch(1, TouchPhase::Started, x0, y0, t);
    rt.frame(FRAME);
    for i in 1..=10 {
        t += FRAME;
        rt.touch(1, TouchPhase::Moved, x0 - 15.0 * i as f32, y0, t);
        rt.frame(FRAME);
    }
    rt.touch(1, TouchPhase::Ended, x0 - 150.0, y0, t);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1, "a swipe from under Next page");

    // A click under Next page, on a Mac.
    let mut rt = league();
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1, "a click under Next page");
}

/// Every turn is announced, by key too (#216's decision 6): "Page n of m" within a chapter, and
/// with the chapter's label first when the turn crosses into another (page numbers restart in
/// each), forward and back. A turn into a chapter not laid out yet is announced once it lands,
/// with that chapter's count.
#[test]
fn turn_announces_page_and_chapter() {
    let mut rt = league();
    let count = page_count(&rt);
    key(&mut rt, Key::Right);
    assert_eq!(announced(&rt), Some(format!("Page 2 of {count}")), "a key turn");

    // From A Case of Identity's first page back into The Red-Headed League's last, and on again.
    let mut rt = mac_at(4);
    let identity = rt.state.book().unwrap().chapter_label().expect("a label");
    let pages = page_count(&rt);
    assert!(act(&mut rt, "page-0", "Previous page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 3);
    let league = rt.state.book().unwrap().chapter_label().expect("a label");
    assert_eq!(announced(&rt), Some(format!("{league}, page {count} of {count}")));
    assert!(act_here(&mut rt, "Next page"));
    settle(&mut rt);
    assert_eq!(announced(&rt), Some(format!("{identity}, page 1 of {pages}")));

    // A chapter the worker hasn't laid out yet: nothing until it lands, then its own count.
    let mut rt = testing::headless(
        Services {
            spine: Some(4),
            ..testing::gated_services()
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    let before = announced(&rt);
    assert!(act(&mut rt, "page-0", "Previous page"));
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert_eq!(spot(&rt).spine_index, 4, "landed before its chapter was laid out");
    assert_eq!(announced(&rt), before, "announced before it landed");
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 3,
            page: count - 1
        }
    );
    assert_eq!(announced(&rt), Some(format!("{league}, page {count} of {count}")));
}

/// After an assistive turn (an action, a turn button) the new page's document has the focus, so
/// VoiceOver reads on from it, across a chapter too. A key or a tap turn moves no focus to a page
/// that didn't have it (`focus_follows` keeps a focused page's, #86).
#[test]
fn assistive_turn_focuses_the_new_page() {
    let mut rt = league();
    key(&mut rt, Key::Right);
    assert_eq!(focus(&rt), None, "a key turn took the focus to the page");
    assert!(act(&mut rt, "text-1-1", "Next page"));
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-2"), "after a paragraph's Next page");
    // The screen reader's own focus is the new page's first text (on iOS the document is no
    // element to land on), while the keyboard's is the document; and it follows the keyboard's
    // again once a key turns on.
    assert_eq!(
        native_focus(&rt).as_deref(),
        Some("text-2-0"),
        "VoiceOver reads on from"
    );
    key(&mut rt, Key::Right);
    assert_eq!(focus(&rt), Some("page-3"));
    assert_eq!(native_focus(&rt).as_deref(), Some("page-3"), "after a key turn");
    key(&mut rt, Key::Left);
    assert!(rt.accessibility_action("turn-previous", Action::Click, None));
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-1"), "after Previous page's button");
    assert_eq!(native_focus(&rt).as_deref(), Some("text-1-0"));
    // Tabbing away hands the screen reader's focus back to the keyboard's.
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert_ne!(focus(&rt), Some("page-1"));
    assert_eq!(native_focus(&rt).as_deref(), focus(&rt), "after Shift+Tab");

    // Back into the chapter before, onto its last page.
    let mut rt = mac_at(4);
    assert!(rt.accessibility_action("turn-previous", Action::Click, None));
    settle(&mut rt);
    let last = spot(&rt);
    assert_eq!(last.spine_index, 3);
    assert_eq!(
        focus(&rt),
        Some(format!("page-{}", last.page).as_str()),
        "after a turn across chapters"
    );

    // VoiceOver's Next page while an edge tap waits: the tap's turn goes first (ADR-0005), then
    // VoiceOver's, which takes the focus to where both landed.
    let mut rt = phone();
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    rt.touch(1, TouchPhase::Started, cx, cy, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, cx, cy, 0.0);
    rt.frame(FRAME);
    assert!(testing::tap_waiting(&rt));
    assert!(act(&mut rt, "page-0", "Next page"));
    rt.frame(FRAME);
    assert_eq!(spot(&rt).page, 2, "the tap's turn and VoiceOver's");
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 2);
    assert_eq!(focus(&rt), Some("page-2"), "after a tap's turn fired by VoiceOver's");

    // A tap turn leaves the focus where it was: on no page.
    let mut rt = phone();
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    rt.touch(1, TouchPhase::Started, cx, cy, 0.0);
    rt.frame(FRAME);
    rt.touch(1, TouchPhase::Ended, cx, cy, 0.0);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1);
    assert_eq!(focus(&rt), None, "a tap turn took the focus to the page");
}

/// With the ToC open (a surface holding the keyboard, ADR-0005 rule 6) VoiceOver's turns do
/// nothing: they aren't offered (no action, no turn button: VoiceOver swiping through the ToC never
/// lands on a dead "Next page", #229's review), and one sent in the frame the ToC opens, before the
/// page drops its offer, is refused by the arbiter. The page under it stays; nothing is announced.
#[test]
fn assistive_turn_with_toc_open_does_nothing() {
    let mut rt = league();
    let before = announced(&rt);
    // The ToC's button and the page's Next page in one frame: the ToC opens first.
    assert!(rt.accessibility_action("chrome-toc", Action::Click, None));
    assert!(act(&mut rt, "page-0", "Next page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 0, "turned under the ToC");
    assert_eq!(announced(&rt), before);

    assert!(actions_on(&rt, "page-0").is_empty(), "turns offered under the ToC");
    assert!(actions_on(&rt, "text-0-1").is_empty(), "turns offered under the ToC");
    let tree = rt.accessibility_tree();
    assert!(node(&tree, "turn-next").is_none() && node(&tree, "turn-previous").is_none());
}

/// An assistive turn into a chapter not laid out yet that lands after the ToC opened leaves the
/// focus in the ToC, as a key's turn does (#229's review; ADR-0005 rule 6): the landing is announced,
/// and VoiceOver stays where the reader is, in the list.
#[test]
fn assistive_turn_landing_under_the_toc_keeps_its_focus() {
    let mut rt = testing::headless(
        Services {
            spine: Some(4),
            ..testing::gated_services()
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    assert!(act(&mut rt, "page-0", "Previous page"));
    rt.frame(FRAME);
    assert!(rt.accessibility_action("chrome-toc", Action::Click, None));
    rt.frame(FRAME);
    let row = focus(&rt).map(str::to_string);
    assert!(
        row.as_deref().is_some_and(|k| k.starts_with("toc-")),
        "the ToC has the focus: {row:?}"
    );
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 3, "the turn landed");
    assert_eq!(
        focus(&rt).map(str::to_string),
        row,
        "the landing took the focus from the ToC"
    );
    let tree = rt.accessibility_tree();
    let native = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .and_then(|(_, n)| n.author_id());
    assert_eq!(native, row.as_deref(), "the screen reader's focus left the ToC");
}

/// The reading settings panel opened after an assistive turn: the screen reader's focus isn't
/// left pinned to the page's text under it (#229's review).
#[test]
fn panel_takes_the_native_focus_from_the_page() {
    let mut rt = league();
    assert!(act(&mut rt, "page-0", "Next page"));
    settle(&mut rt);
    assert_eq!(native_focus(&rt).as_deref(), Some("text-1-0"));
    assert!(rt.accessibility_action("chrome-settings", Action::Click, None));
    settle(&mut rt);
    assert_ne!(native_focus(&rt).as_deref(), Some("text-1-0"), "pinned under the panel");
}

/// A turn into a chapter not laid out yet, then a key back before it landed: the reader is where
/// they were, so nothing is said and the focus doesn't move (#229's review).
#[test]
fn turns_that_come_back_say_nothing() {
    let mut rt = testing::headless(
        Services {
            spine: Some(4),
            ..testing::gated_services()
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    let before = announced(&rt);
    assert!(act(&mut rt, "page-0", "Previous page"));
    rt.frame(FRAME);
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(FRAME);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 4,
            page: 0
        }
    );
    assert_eq!(announced(&rt), before, "announced a page that never changed");
    assert_eq!(focus(&rt), None, "the focus moved to a page that never changed");
}

/// Once an assistive turn's slide has settled nothing asks for a frame, though the page now holds
/// the focus (#216's budget: 0 frames at rest after a VoiceOver turn).
#[test]
fn not_animating_after_assistive_turn() {
    let mut rt = league();
    assert!(act(&mut rt, "page-0", "Next page"));
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-1"));
    for frame in 0..600 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "frame {frame} after an assistive turn (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// The accessibility shape of the book view after VoiceOver's Next page (#220): the new page is
/// the document, with its focus, both turn buttons either side of it, and the announcement in the
/// live region.
#[test]
fn a11y_book_page_after_turn() {
    let mut rt = league();
    assert!(act(&mut rt, "page-0", "Next page"));
    settle(&mut rt);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/book_page_after_turn.json",
        &rt.accessibility_json(),
    );
}

/// `just perf` (#216's budget, macOS, recorded): the time `Runtime::accessibility_tree()` takes to
/// build the whole tree after a VoiceOver turn (its first call after each of 20), on pg1661's The Red-Headed League and on the Eliot poems'
/// page 10 (the page with the most paragraphs), with and without the paragraphs' turn actions.
/// Flag over 4 ms (a quarter of a 60 Hz frame). Printed; gates nothing.
#[test]
#[ignore = "timing: just perf"]
fn a11y_tree_after_turn_league_and_eliot() {
    // The corpus's Eliot (`just corpus` fetches it), as `first_open`'s rows read it.
    let dir = std::env::var_os("OOK_CORPUS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ook_testkit::workspace_root().join("corpus"));
    let eliot = dir.join("se-t-s-eliot-poetry.epub");
    let mut cases = vec![(
        "pg1661 spine 3",
        Services {
            spine: Some(3),
            ..testing::services()
        },
        1,
    )];
    match ook_core::Publication::open(&eliot) {
        Ok(book) => {
            let poetry = (book.spine().iter())
                .position(|href| href.ends_with("poetry.xhtml"))
                .expect("Eliot has poetry.xhtml");
            cases.push((
                "eliot poetry.xhtml",
                Services {
                    spine: Some(poetry),
                    ..Services::new(&eliot)
                },
                10,
            ));
        }
        Err(_) => eprintln!(
            "a11y_tree_after_turn eliot: skipped, no {}: run `just corpus`",
            eliot.display()
        ),
    }
    for (name, services, page) in cases {
        let mut rt = testing::headless(services, MAC, 2.0);
        settle(&mut rt);
        for _ in 1..page {
            key(&mut rt, Key::Right);
        }
        for paragraphs in [true, false] {
            testing::paragraph_turn_actions(&mut rt, paragraphs);
            settle(&mut rt);
            // The first tree after each of 20 turns, alternately on and back: the build a screen
            // reader's next read pays for. (`act` reads the tree before its turn, not after.)
            let mut times = Vec::new();
            let mut nodes = 0;
            for i in 0..20 {
                let label = if i % 2 == 0 { "Next page" } else { "Previous page" };
                assert!(act_here(&mut rt, label));
                settle(&mut rt);
                let start = std::time::Instant::now();
                let tree = rt.accessibility_tree();
                times.push(start.elapsed());
                nodes = tree.nodes.len();
            }
            times.sort();
            println!(
                "a11y_tree_after_turn {name}, page {} ({} nodes), paragraph actions {}: median {:?}, max {:?}{}",
                spot(&rt).page + 1,
                nodes,
                if paragraphs { "on" } else { "off" },
                times[times.len() / 2],
                times[times.len() - 1],
                if times[times.len() / 2] > std::time::Duration::from_millis(4) {
                    "  FLAG: over 4 ms"
                } else {
                    ""
                }
            );
        }
    }
}
