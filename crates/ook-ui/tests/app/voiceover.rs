//! VoiceOver turns pages (#220, slice 9's ticket 3): the page's "Next page" and "Previous page"
//! actions, the turn buttons, the announcement and the focus move. VoiceOver follows links, an
//! image link with no `alt` is read by where it goes, and a drop cap before its paragraph (#218,
//! ticket 4). VoiceOver is
//! `Runtime::accessibility_action`, as assistive technology sends it: a custom action by the id
//! the tree publishes, a button's activation as `Click`. Announcements are read where a screen
//! reader hears them, the tree's live region (`Role::Status`).

use ook_core::Spot;
use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::a11y::{Action, ActionData, Node, Role, TreeUpdate};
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
    assert_eq!(announced(&rt), Some(format!("Page 2 of {count} in this chapter")));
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
    assert_eq!(announced(&rt), Some(format!("Page 2 of {count} in this chapter")));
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
    assert_eq!(announced(&rt), Some(format!("Page 3 of {count} in this chapter")));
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

/// Every turn is announced, by key too (#216's decision 6): "Page n of m in this chapter" within a
/// chapter while the book isn't counted (#360; never, here), and
/// with the chapter's label first when the turn crosses into another (page numbers restart in
/// each), forward and back. A turn into a chapter not laid out yet is announced once it lands,
/// with that chapter's count.
#[test]
fn turn_announces_page_and_chapter() {
    let mut rt = league();
    let count = page_count(&rt);
    key(&mut rt, Key::Right);
    assert_eq!(
        announced(&rt),
        Some(format!("Page 2 of {count} in this chapter")),
        "a key turn"
    );

    // From A Case of Identity's first page back into The Red-Headed League's last, and on again.
    let mut rt = mac_at(4);
    let identity = rt.state.book().unwrap().chapter_label().expect("a label");
    let pages = page_count(&rt);
    assert!(act(&mut rt, "page-0", "Previous page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 3);
    let league = rt.state.book().unwrap().chapter_label().expect("a label");
    assert_eq!(
        announced(&rt),
        Some(format!("{league}, page {count} of {count} in this chapter"))
    );
    assert!(act_here(&mut rt, "Next page"));
    settle(&mut rt);
    assert_eq!(
        announced(&rt),
        Some(format!("{identity}, page 1 of {pages} in this chapter"))
    );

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
    assert_eq!(
        announced(&rt),
        Some(format!("{league}, page {count} of {count} in this chapter"))
    );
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

/// An assistive turn into a chapter not laid out yet: once it lands, with the focus on the new
/// page, nothing asks for a frame (#230's review: focus entering the page put Rune's
/// caret-browsing caret there, which blinked at 2 Hz when no turn cleared it in the same frame).
#[test]
fn not_animating_after_assistive_landing() {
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
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 3);
    assert_eq!(focus(&rt), Some(page_key(&rt).as_str()));
    for frame in 0..600 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "frame {frame} after the landing (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// The accessibility shape of the book view as it opens: the chrome first (#198), a toolbar with
/// the labelled close and ToC buttons and the chapter label, then the page (#23): the current page
/// is a document "Page n of m" holding a heading with its level and paragraphs; its raster and
/// the other mounted pages are hidden. Then after VoiceOver's Next page (#220): the new page is
/// the document, with its focus, both turn buttons either side of it, and the announcement in the
/// live region. Counted (#360): "n of m" is the whole book's, in the label and the announcement.
/// The one test that counts pg1661.
#[test]
fn a11y_book_page_and_after_turn() {
    let mut rt = testing::headless(
        testing::counting(Services {
            spine: Some(3),
            ..testing::services()
        }),
        MAC,
        2.0,
    );
    settle(&mut rt);
    testing::count_book(&mut rt);
    assert!(testing::page_counts(&rt).is_some(), "counted");
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/book_page.json",
        &rt.accessibility_json(),
    );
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

/// `fixture` open at spine item `spine` on a Mac-sized runtime, settled.
fn fixture_at(fixture: &str, spine: usize) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(spine),
            ..testing::fixture_services(fixture)
        },
        MAC,
        2.0,
    );
    settle(&mut rt);
    rt
}

/// `links.epub`'s Chapter I, and its endnotes' spine index.
const LINKS_CHAPTER_1: usize = 1;
const LINKS_ENDNOTES: usize = 3;
/// `images.epub`'s "Image links" (#218), and Chapter I's spine index.
const IMAGE_LINKS: usize = 5;
const IMAGES_CHAPTER_1: usize = 1;

/// VoiceOver activates the link named `name` (VO+Space on the Mac, a double tap on the iPhone):
/// `Click` on its node, as assistive technology sends it. True when Rune took it; it runs in the
/// next frame.
fn activate(rt: &mut Rt, name: &str) -> bool {
    rt.accessibility_action_by_role("link", name, Action::Click, None)
        .unwrap_or_else(|e| panic!("no link {name:?}: {e:?}"))
}

/// A mouse drag across the page on screen's second paragraph: text is selected.
fn select_some_text(rt: &mut Rt) {
    let [x, y, w, h] = rt.presented("text-0-2").expect("a second paragraph").0;
    let (y, x0, x1) = (y + h * 0.5, x + w * 0.3, x + w * 0.5);
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.frame(FRAME);
    for k in 1..=10 {
        rt.pointer_move(x0 + (x1 - x0) * k as f32 / 10.0, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x1, y);
    settle(rt);
    // ⌘C, as the Mac sends it: something is there to copy.
    rt.copy_request = None;
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    assert!(
        rt.copy_request.as_ref().is_some_and(|w| !w.content().text().is_empty()),
        "nothing selected"
    );
}

/// VoiceOver's activation of a text link follows it, as a tap does (#180, #184): a noteref jumps
/// to its note, a web link opens through the platform. It's no tap (`Input::Activate`): no
/// pointer went down, and the link row, which follows only the release of a pointer sequence,
/// would have done nothing.
#[test]
fn voiceover_activates_link() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    assert!(activate(&mut rt, "Project Gutenberg"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);
    assert_eq!(spot(&rt).spine_index, LINKS_CHAPTER_1, "the web link moved the page");

    assert!(activate(&mut rt, "1"), "the noteref");
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, LINKS_ENDNOTES, "the noteref didn't jump");
    assert!(rt.take_url_requests().is_empty());

    // While an edge click waits out Rune's double-press window (#217): the click's turn goes
    // first, then the link opens, at once; nothing turns later.
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    let [x, y, w, h] = rt.presented("turn-next").expect("the Next page button").0;
    let (cx, cy) = (x + w - 4.0, y + h - 30.0);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(FRAME);
    assert!(testing::tap_waiting(&rt), "the edge click isn't waiting");
    assert!(activate(&mut rt, "Project Gutenberg"));
    rt.frame(FRAME);
    assert_eq!(spot(&rt).page, 1, "the waiting click's turn");
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);
    assert!(!testing::tap_waiting(&rt));
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 1, "turned again");
}

/// VoiceOver's activation of an image link follows it (#184): Rune runs the image's press with no
/// point, which is how it's told from a click's or a tap's. A web link opens; one into the book
/// jumps. Not a tap: no double-tap wait, and an edge tap waiting is turned first.
#[test]
fn voiceover_activates_image_link() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    assert!(activate(&mut rt, "An ornament"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/"]);

    let mut rt = fixture_at("images.epub", IMAGE_LINKS);
    assert!(activate(&mut rt, "Chapter I"));
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, IMAGES_CHAPTER_1, "didn't jump");
    assert!(rt.take_url_requests().is_empty());
}

/// With text selected, VoiceOver's activation still follows (#216's overlap table: it isn't a tap,
/// so rule 4 (a)'s clear doesn't apply; a VoiceOver user selects through the rotor), a text
/// link's and an image link's. A tap on a link with text selected still only clears it
/// (`tap_on_link_with_selection_clears_selection`).
#[test]
fn voiceover_activation_with_selection_follows() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    select_some_text(&mut rt);
    assert!(activate(&mut rt, "Project Gutenberg"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);

    select_some_text(&mut rt);
    assert!(activate(&mut rt, "An ornament"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/"]);
}

/// A tap on a link right after VoiceOver followed one is still a tap: it ends its own pointer
/// sequence, so with text selected it clears the selection and doesn't follow (rule 4 (a)),
/// and without it follows once. A click the window moved during follows nothing (rule 2), though
/// Rune runs the link's press at its release.
#[test]
fn tap_on_link_after_voiceover_is_still_a_tap() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    assert!(activate(&mut rt, "Project Gutenberg"));
    settle(&mut rt);
    rt.take_url_requests();
    let book = rt.state.book().expect("a book");
    let page = &book.pages()[book.current()];
    let region = (page.links.iter())
        .find(|r| r.href == "https://www.gutenberg.org/ebooks/1661")
        .expect("the link");
    let [x, y, w, h] = region.fragments[0].rect;
    let [ox, oy] = testing::page_origin(&rt);
    let (x, y) = (ox + x + w * 0.5, oy + y + h * 0.5);
    let tap = |rt: &mut Rt| {
        rt.touch(1, TouchPhase::Started, x, y, 0.0);
        rt.frame(0.05);
        rt.touch(1, TouchPhase::Ended, x, y, 0.05);
        settle(rt);
    };
    select_some_text(&mut rt);
    tap(&mut rt);
    assert!(rt.take_url_requests().is_empty(), "a tap with text selected followed");
    // Past Rune's double-tap window, so it isn't the second tap of a pair.
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    tap(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);

    // A click the window moved during: Rune still runs the link's press.
    rt.set_window_origin((0.0, 0.0));
    settle(&mut rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    rt.set_window_origin((200.0, 100.0));
    rt.frame(0.05);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(
        rt.take_url_requests().is_empty(),
        "a click that moved the window followed"
    );
}

/// The label of the link node over image link `region`'s image on the page on screen.
fn link_labels(rt: &Rt) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let mut labels: Vec<(String, String)> = (tree.nodes.iter())
        .filter(|(_, n)| n.role() == Role::Link && n.author_id().is_some_and(|k| k.starts_with("image-")))
        .map(|(_, n)| {
            (
                n.author_id().unwrap().to_string(),
                n.label().unwrap_or_default().to_string(),
            )
        })
        .collect();
    labels.sort();
    labels.into_iter().map(|(_, label)| label).collect()
}

/// An image link with no `alt` (or `alt=""`) is read by where it goes (#184, #216's ticket 4):
/// the host of an `http(s)` URL, the address of a `mailto`, the ToC label of an internal link's
/// chapter, and anything else as the book wrote it. An image link with an `alt` keeps it.
#[test]
fn image_link_without_alt_is_labelled_by_target() {
    let rt = fixture_at("images.epub", IMAGE_LINKS);
    assert_eq!(
        link_labels(&rt),
        [
            "example.org",
            "name@example.org",
            "Chapter I",
            "ftp://example.org/netherfield.txt"
        ]
    );
    let rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    assert_eq!(link_labels(&rt), ["An ornament"]);
}

/// A drop cap, an image that opens its paragraph, is read before that paragraph: the paragraph
/// starts where the eye starts (#186, decision 8 on #216, refined on #230). Any other image in a
/// paragraph's lines is read after it, as before (a node can't sit inside a paragraph's text).
#[test]
fn drop_cap_reads_before_its_paragraph() {
    let rt = fixture_at("images.epub", IMAGE_LINKS);
    let tree = rt.accessibility_tree();
    let order: Vec<String> = reading_order(&rt)
        .into_iter()
        .filter(|k| k.starts_with("image-") || k.starts_with("text-"))
        .collect();
    let named = |key: &str| node(&tree, key).and_then(|n| n.label()).unwrap_or_default().to_string();
    let image = |label: &str| {
        order
            .iter()
            .position(|k| k.starts_with("image-") && named(k) == label)
            .unwrap_or_else(|| panic!("no image {label:?} in {order:?}"))
    };
    let paragraph = |starts: &str| {
        order
            .iter()
            .position(|k| k.starts_with("text-") && named(k).trim_start().starts_with(starts))
            .unwrap_or_else(|| panic!("no paragraph {starts:?} in {order:?}"))
    };
    let drop_cap = image("I");
    assert_eq!(drop_cap + 1, paragraph("t is a truth"), "{order:?}");
    assert_eq!(image("A star"), paragraph("However little known") + 1, "{order:?}");
    // Mid-line in a one-line paragraph: after it. Alone on a first line before a `<br/>`, so the
    // paragraph's layer starts on its second line: still just before it (#230's review).
    assert_eq!(image("MID"), paragraph("A short line") + 1, "{order:?}");
    assert_eq!(image("LINEONLY") + 1, paragraph("A caption"), "{order:?}");
}

/// After an assistive turn, a jump to another chapter and back (a link VoiceOver followed, then a
/// jump back) isn't assistive: the screen reader's focus is no longer pinned to the page's first
/// text, though the page's key is the same again (`page-0` in both chapters: #229's re-review).
#[test]
fn jumps_after_an_assistive_turn_let_go_of_its_focus() {
    let mut rt = league();
    key(&mut rt, Key::Right);
    assert!(act_here(&mut rt, "Previous page"));
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 3,
            page: 0
        }
    );
    assert_eq!(native_focus(&rt).as_deref(), Some("text-0-0"), "the assistive turn's");
    testing::jump_to(&mut rt, 5);
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 5);
    testing::jump_to(&mut rt, 3);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 3,
            page: 0
        }
    );
    assert_ne!(
        native_focus(&rt).as_deref(),
        Some("text-0-0"),
        "pinned again after two jumps"
    );

    // The same through VoiceOver: a noteref it followed into the endnotes (their first page,
    // `page-0` too), then back.
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    key(&mut rt, Key::Right);
    assert!(act_here(&mut rt, "Previous page"));
    settle(&mut rt);
    assert_eq!(native_focus(&rt).as_deref(), Some("text-0-0"), "the assistive turn's");
    assert!(activate(&mut rt, "1"), "the noteref");
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: LINKS_ENDNOTES,
            page: 0
        }
    );
    testing::jump_to(&mut rt, LINKS_CHAPTER_1);
    settle(&mut rt);
    assert_eq!(spot(&rt).page, 0);
    assert_ne!(
        native_focus(&rt).as_deref(),
        Some("text-0-0"),
        "pinned again after the noteref and back"
    );
}

/// A right-click on the page (its release is never the page's), then VoiceOver's activation of a
/// link: it follows, with text selected at the right-click too. Rune gives a link press from a
/// pointer its point (`Tx::press_point`), so a mouse press left open doesn't make the activation
/// its tap (#230's review).
#[test]
fn activation_after_a_right_click_follows() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    select_some_text(&mut rt);
    let [x, y, w, h] = rt.presented("text-0-2").expect("a second paragraph").0;
    let (x, y) = (x + w * 0.4, y + h * 0.5);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.frame(FRAME);
    rt.secondary_up(x, y);
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(activate(&mut rt, "Project Gutenberg"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);
}

/// `links.epub`'s Chapter I on an iPhone-sized runtime, settled.
fn links_phone() -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(LINKS_CHAPTER_1),
            ..testing::fixture_services("links.epub")
        },
        PHONE,
        3.0,
    );
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

/// A finger held for Rune's long press at the middle of `key`'s element, then lifted.
fn long_press(rt: &mut Rt, key: &str) {
    let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
    let (x, y) = (x + w * 0.5, y + h * 0.5);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..72 {
        rt.frame(FRAME);
    }
    rt.touch(1, TouchPhase::Ended, x, y, 0.6);
    settle(rt);
}

/// VoiceOver's activation of a link right after a long press that selected (a finger's sequence
/// whose end the page never hears) follows the link: it's told from a tap by having no press
/// point (`Tx::press_point`, which `on_link` gives a touch since anomalyco/rune#6859), not by
/// whether a finger's sequence is under way, so it isn't read as that finger's tap (#218).
#[test]
fn activation_after_a_long_press_follows() {
    let mut rt = links_phone();
    long_press(&mut rt, "text-0-2");
    long_press(&mut rt, "text-0-3");
    assert!(activate(&mut rt, "Project Gutenberg"));
    settle(&mut rt);
    assert_eq!(rt.take_url_requests(), ["https://www.gutenberg.org/ebooks/1661"]);
}

/// A footnote by ear (spec story 22): VoiceOver's activation of a noteref jumps to the note, says
/// where it landed ("Endnotes, page n of m", as an assistive turn across chapters does), and
/// moves the screen reader to the note's own text, not the page's first. A tap on the noteref
/// jumps the same way but moves no focus (as a tap's turn).
#[test]
fn voiceover_noteref_lands_on_the_note() {
    let mut rt = fixture_at("links.epub", LINKS_CHAPTER_1);
    assert!(activate(&mut rt, "1"));
    settle(&mut rt);
    let here = spot(&rt);
    assert_eq!(here.spine_index, LINKS_ENDNOTES);
    let book = rt.state.book().unwrap();
    let chapter = book.chapter_label().expect("a label");
    assert_eq!(
        announced(&rt),
        Some(format!(
            "{chapter}, page {} of {} in this chapter",
            here.page + 1,
            page_count(&rt)
        ))
    );
    assert_eq!(focus(&rt), Some(page_key(&rt).as_str()));
    let native = native_focus(&rt).expect("a screen reader focus");
    let tree = rt.accessibility_tree();
    let text = node(&tree, &native).and_then(|n| n.label()).unwrap_or_default();
    assert!(
        text.starts_with("“Well, it is just as I have been telling you"),
        "{native}: {text:?}"
    );
    // At rest once it has landed, though the page now holds the focus (#216's budget).
    for frame in 0..600 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "frame {frame} after VoiceOver's jump (deadline {:?})",
            rt.wake_deadline()
        );
    }

    // A note just below its noteref, on the same page: nothing to announce (the page didn't
    // change), but the screen reader still goes to the note (#230's review round 2). And a note
    // whose id is on an empty `<a>` before its text: the note's text, as the layout resolves the
    // anchor, not the page's first (the heading).
    let book = crate::images::epub(
        "notes",
        &[
            r##"<p>A noteref to a note on this page<a href="#n1">1</a>, and one to the next chapter<a href="b.xhtml#n3">3</a>.</p><p>Some text between.</p><p id="n1">Note one, just below its noteref.</p>"##,
            r##"<h2>Notes</h2><p>Some text before the note.</p><p><a id="n3"></a>Note three, after an empty anchor.</p>"##,
        ],
        Vec::new(),
    );
    let mut rt = testing::headless(Services::compiled_in(book), MAC, 2.0);
    settle(&mut rt);
    let before = announced(&rt);
    assert!(activate(&mut rt, "1"));
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 0,
            page: 0
        },
        "left the page"
    );
    assert_eq!(announced(&rt), before, "announced a page that didn't change");
    assert_eq!(focus(&rt), Some("page-0"));
    let read = |rt: &Rt| {
        let native = native_focus(rt).expect("a screen reader focus");
        let tree = rt.accessibility_tree();
        node(&tree, &native)
            .and_then(|n| n.label())
            .unwrap_or_default()
            .to_string()
    };
    assert!(read(&rt).starts_with("Note one"), "{:?}", read(&rt));
    assert!(activate(&mut rt, "3"));
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 1);
    assert!(read(&rt).starts_with("Note three"), "{:?}", read(&rt));

    // A tap on the noteref.
    let mut rt = links_phone();
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let region = (page.links.iter())
        .find(|r| r.href == "endnotes.xhtml#note-1")
        .expect("the noteref");
    let [x, y, w, h] = region.fragments[0].rect;
    let [ox, oy] = testing::page_origin(&rt);
    let (x, y) = (ox + x + w * 0.5, oy + y + h * 0.5);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, LINKS_ENDNOTES);
    assert_eq!(focus(&rt), None, "a tap's jump took the focus");
}

/// The centre of the link to `href` on the page on screen, in window points.
fn link_centre(rt: &Rt, href: &str) -> (f32, f32) {
    let book = rt.state.book().expect("a book");
    let page = &book.pages()[book.current()];
    let region = page.links.iter().find(|r| r.href == href).expect("the link");
    let [x, y, w, h] = region.fragments[0].rect;
    let [ox, oy] = testing::page_origin(rt);
    (ox + x + w * 0.5, oy + y + h * 0.5)
}

/// A finger tap at `(x, y)`.
fn tap_at(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

/// #231: after an assistive turn, a tap on a link into another chapter leaves the keyboard focus
/// on the page, never on the header (Space would open the panel, or the ToC). Every chapter's
/// first page is keyed `page-0`, so the page that held focus and the one that took its place
/// have the same key, and Rune, seeing the node change under that key, rescued the focus onto the
/// previous Tab stop. In `links.epub`, Right crosses from the Contents (one page) into Chapter I,
/// VoiceOver's Previous page comes back, a tap on its link goes forward again.
#[test]
fn tap_jump_after_an_assistive_turn_keeps_focus_on_the_page() {
    let mut rt = fixture_at("links.epub", 0);
    key(&mut rt, Key::Right);
    assert!(act_here(&mut rt, "Previous page"));
    settle(&mut rt);
    assert_eq!(spot(&rt).spine_index, 0);
    assert_eq!(focus(&rt), Some("page-0"), "the assistive turn's");
    let at = link_centre(&rt, "chapter-1.xhtml");
    tap_at(&mut rt, at);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 0
        },
        "the tap jumped"
    );
    assert_eq!(focus(&rt), Some("page-0"), "focus left the page");
    key(&mut rt, Key::Text(" ".into()));
    assert!(rt.presented("panel-list").is_none(), "Space opened the panel");
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 1
        },
        "Space turned the page"
    );
}

/// The same drop without VoiceOver (#231's family): a page the keyboard holds, left for another
/// chapter whose first page has the same key, by a key, a ToC jump or a tap, keeps it. A page that
/// held none is left alone (nothing is focused after, as before).
#[test]
fn page_focus_survives_a_move_to_a_chapter_with_the_same_page_key() {
    let tab_to_page = |rt: &mut Rt| {
        while focus(rt) != Some("page-0") {
            key(rt, Key::Tab);
        }
    };
    let mut rt = fixture_at("links.epub", 0);
    tab_to_page(&mut rt);
    key(&mut rt, Key::Right);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 0
        }
    );
    assert_eq!(focus(&rt), Some("page-0"), "a key's turn");

    for to in [2, 3, 1] {
        let mut rt = fixture_at("links.epub", 0);
        tab_to_page(&mut rt);
        testing::jump_to(&mut rt, to);
        settle(&mut rt);
        assert_eq!(
            spot(&rt),
            Spot {
                spine_index: to,
                page: 0
            }
        );
        assert_eq!(focus(&rt), Some("page-0"), "a jump to chapter {to}");
    }

    let mut rt = fixture_at("links.epub", 0);
    key(&mut rt, Key::Right);
    assert_eq!(focus(&rt), None, "a turn takes no focus the page didn't have");
    testing::jump_to(&mut rt, 2);
    settle(&mut rt);
    assert_eq!(focus(&rt), None, "a jump takes no focus the page didn't have");
}

/// A turn or a jump into a chapter not laid out yet, from a page that held the focus: the spot
/// moves only when the chapter lands, and the focus is on the page that lands, not the header's.
#[test]
fn page_focus_survives_a_chapter_landing_late() {
    let gated = |spine: usize| {
        let mut rt = testing::headless(
            testing::gate_neighbours(Services {
                spine: Some(spine),
                ..testing::fixture_services("links.epub")
            }),
            MAC,
            2.0,
        );
        settle(&mut rt);
        rt
    };
    let mut rt = gated(0);
    while focus(&rt) != Some("page-0") {
        key(&mut rt, Key::Tab);
    }
    key(&mut rt, Key::Right);
    assert_eq!(announced(&rt), None, "nothing said before the chapter lands");
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 0
        }
    );
    assert_eq!(focus(&rt), Some("page-0"), "a key's turn, landed late");
    // A jump into a chapter not laid out yet (a link's, the ToC's).
    let mut rt2 = gated(0);
    while focus(&rt2) != Some("page-0") {
        key(&mut rt2, Key::Tab);
    }
    testing::jump_to(&mut rt2, 2);
    settle(&mut rt2);
    testing::open_gate(&mut rt2);
    settle(&mut rt2);
    assert_eq!(
        spot(&rt2),
        Spot {
            spine_index: 2,
            page: 0
        }
    );
    assert_eq!(focus(&rt2), Some("page-0"), "a jump, landed late");
    // And the Tab order after a key's turn: forward leaves the page, back returns to it.
    key(&mut rt, Key::Tab);
    assert_ne!(focus(&rt), Some("page-0"));
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-0"), "Shift+Tab came back");
}

/// #231's family, a regression guard that is green at main: an assistive turn into a chapter
/// not laid out yet, then a key's turn and a
/// finger's swipe after it lands. The page the screen reader was put on keeps the
/// keyboard focus through each, the swipe's turn included (a swipe is Rune's drag, which takes
/// no focus), and Tab goes on from the page, not from the header.
#[test]
fn turns_after_an_assistive_turn_into_an_unlaid_chapter_keep_page_focus() {
    let mut rt = testing::headless(
        testing::gate_neighbours(Services {
            spine: Some(0),
            ..testing::fixture_services("links.epub")
        }),
        MAC,
        2.0,
    );
    settle(&mut rt);
    assert!(act_here(&mut rt, "Next page"));
    settle(&mut rt);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 0
        }
    );
    assert_eq!(focus(&rt), Some("page-0"), "the landing's");
    key(&mut rt, Key::Right);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 1
        }
    );
    assert_eq!(focus(&rt), Some("page-1"), "a key's turn");
    let [ox, oy] = testing::page_origin(&rt);
    let (y, x0) = (oy + 200.0, ox + 600.0);
    rt.touch(1, TouchPhase::Started, x0, y, 0.0);
    for k in 1..=10 {
        rt.frame(FRAME);
        rt.touch(1, TouchPhase::Moved, x0 - 40.0 * k as f32, y, 0.0);
    }
    rt.touch(1, TouchPhase::Ended, x0 - 400.0, y, 0.0);
    settle(&mut rt);
    assert_eq!(
        spot(&rt),
        Spot {
            spine_index: 1,
            page: 2
        },
        "the swipe turned"
    );
    assert_eq!(focus(&rt), Some("page-2"), "a swipe's turn");
    // Past the last page of the chapter into the next, by key, then Tab and back.
    while spot(&rt).spine_index == 1 {
        key(&mut rt, Key::Right);
    }
    assert_eq!(focus(&rt), Some("page-0"), "a key's turn across a chapter");
    key(&mut rt, Key::Tab);
    assert_ne!(focus(&rt), Some("page-0"), "Tab leaves the page");
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-0"), "Shift+Tab is back");
}

/// #231's review: a page that holds the focus is asked for it when the chapter changes, once, not
/// at every poll after (each ask is a commit, and a rebuild could reset the caret's blink).
#[test]
fn page_focus_is_asked_for_once_per_chapter_move() {
    let mut rt = fixture_at("links.epub", 0);
    while focus(&rt) != Some("page-0") {
        key(&mut rt, Key::Tab);
    }
    testing::jump_to(&mut rt, 2);
    settle(&mut rt);
    assert_eq!(focus(&rt), Some("page-0"));
    let commits = rt.frame_damage().commit;
    for _ in 0..120 {
        rt.frame(FRAME);
    }
    assert_eq!(
        rt.frame_damage().commit,
        commits,
        "the page's focus was asked for again at rest"
    );
}
