//! The system's accessibility preferences on every surface (#327, #318 §2, §3): Reduce
//! Transparency, Increase Contrast and Reduce Motion, each turned on while a surface is open.
//! Looks are read from the pixels the headless runtime draws (Rune's CPU painter) and from the
//! elements laid out; the GPU's own glass is a by-hand check (the simulator, a real window).
//!
//! Under Reduce Transparency and Increase Contrast every piece of glass turns opaque in place: no
//! blur, an opaque fill, nothing of what's behind it in its padding, the same hit bounds and the
//! same focus. Increase Contrast also draws the glass's rim, the controls' edges and quiet text in
//! ink. Under Reduce Motion every surface (the ToC, Aa, each listbox, the chat panel and its scrim,
//! the delete dialog and its scrim) is drawn at rest on the first frame after the press that opens
//! it, and is gone on the first frame after the one that closes it.

use ook_core::Theme;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods};

use crate::chat::{keyed, mac_with};
use crate::paper_and_glass::{contrast, strongest};
use crate::settings::{Rt, centre_of, click};
use crate::theme::{capture, pixel, run_out};

/// The preferences that turn glass opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Opaque {
    ReduceTransparency,
    IncreaseContrast,
}

const OPAQUE: [Opaque; 2] = [Opaque::ReduceTransparency, Opaque::IncreaseContrast];

fn prefer(rt: &mut Rt, pref: Opaque, on: bool) {
    match pref {
        Opaque::ReduceTransparency => rt.set_system_reduced_transparency(on),
        Opaque::IncreaseContrast => rt.set_system_increased_contrast(on),
    };
    settle(rt);
    run_out(rt);
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
    run_out(rt);
}

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn press(rt: &mut Rt, key: &str) {
    let at = centre_of(rt, key);
    click(rt, at);
    run_out(rt);
}

/// A colour as drawn, in sRGB bytes.
fn srgb(c: rune::Color) -> [u8; 3] {
    let e = |v: f32| (rune::color::srgb_encode(v) * 255.0).round() as u8;
    [e(c.r), e(c.g), e(c.b)]
}

/// A piece of glass on screen: what it is, its element, and the keys whose bounds must hold.
struct Surface<'a> {
    what: &'a str,
    glass: &'a str,
    keys: &'a [&'a str],
}

/// Turns each of [`OPAQUE`] on with `surface` open, in a window at 2×, and checks it goes opaque in
/// place: no blur, an opaque fill, its own fill (nothing behind it) 3 pt inside its top edge, the
/// same bounds for `keys` and the same focus. Under Increase Contrast its rim holds 4.5:1 against
/// that fill. Each is turned off again, and the glass's blur (if it had one) comes back.
fn assert_goes_opaque_in_place(rt: &mut Rt, surface: &Surface, root: &str) {
    let Surface { what, glass, keys } = *surface;
    // The pointer off every control, so no hover wash is read as the fill.
    rt.pointer_move(1.0, 1.0);
    run_out(rt);
    let before = info(rt, glass);
    assert!(
        before.fill.a < 1.0,
        "{what}: its glass is opaque already: {:?}",
        before.fill
    );
    let bounds: Vec<[f32; 4]> = keys.iter().map(|k| rect(rt, k)).collect();
    let focus = rt.presented_focus_key().map(str::to_owned);
    for pref in OPAQUE {
        prefer(rt, pref, true);
        let solid = info(rt, glass);
        assert_eq!(solid.backdrop_blur, 0.0, "{what} under {pref:?}: it still blurs");
        assert_eq!(
            solid.fill.a, 1.0,
            "{what} under {pref:?}: its fill {:?} isn't opaque",
            solid.fill
        );
        let [x, y, w, _] = rect(rt, glass);
        let shot = capture(rt, root);
        let inside = pixel(&shot, 2.0, (x + w * 0.5, y + 3.0));
        let fill = srgb(solid.fill);
        assert!(
            (0..3).all(|c| inside[c].abs_diff(fill[c]) <= 2),
            "{what} under {pref:?}: {inside:?} shows inside, not its fill {fill:?}"
        );
        if pref == Opaque::IncreaseContrast {
            let rim = pixel(&shot, 2.0, (x + w * 0.5, y + 0.5));
            let ratio = contrast(rim, inside);
            assert!(ratio >= 4.5, "{what}: its rim is {ratio:.2}:1 ({rim:?} on {inside:?})");
        }
        let moved: Vec<[f32; 4]> = keys.iter().map(|k| rect(rt, k)).collect();
        assert_eq!(moved, bounds, "{what} under {pref:?}: the bounds moved");
        let now = rt.presented_focus_key().map(str::to_owned);
        assert_eq!(now, focus, "{what} under {pref:?}: the focus moved");
        prefer(rt, pref, false);
        let after = info(rt, glass);
        assert!(
            after.backdrop_blur == before.backdrop_blur && after.fill.a < 1.0,
            "{what} after {pref:?}: the glass didn't come back"
        );
    }
}

/// A reply with a thematic break between two short lines: a rule in the chat's Markdown look.
fn ruled_reply() -> ook_ui::testing::Script {
    let chunk =
        |text: &str| format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n");
    let chunks = [chunk("Above\\n\\n---\\n\\nBelow"), "data: [DONE]\n\n".to_owned()];
    ook_ui::testing::Script::new(ook_core::ai::Provider::OpenAi, chunks.map(String::into_bytes))
}

/// The rim of the glass keyed `key` against its own fill: half a point and 3 pt inside its top
/// edge's middle.
fn rim_ratio(shot: &(usize, Vec<u8>), rt: &Rt, key: &str) -> f32 {
    let [x, y, w, _] = rect(rt, key);
    contrast(
        pixel(shot, 2.0, (x + w * 0.5, y + 0.5)),
        pixel(shot, 2.0, (x + w * 0.5, y + 3.0)),
    )
}

/// The edge of the control keyed `key` against `outside` pt beyond it (to its left, mid-height):
/// the 1 pt edge read half a point in.
fn edge_ratio(shot: &(usize, Vec<u8>), rt: &Rt, key: &str, outside: f32) -> f32 {
    let [x, y, _, h] = rect(rt, key);
    let (edge, beside) = (
        pixel(shot, 2.0, (x + 0.5, y + h * 0.5)),
        pixel(shot, 2.0, (x - outside, y + h * 0.5)),
    );
    contrast(edge, beside)
}

/// The book's glass (the chrome's group, the ToC, the scrubber, Aa, its Theme listbox) and the chat's (its
/// composer and Close, its model listbox) go opaque in place under Reduce Transparency and under
/// Increase Contrast, in Day. Then, under Increase Contrast in each theme, the folio (13 pt quiet
/// text) reads in ink, past the 7:1 Apple asks small text to aim for (Sepia's ink is 8:1), and the
/// six capsules and the chat's Reset (a neutral pill) have edges that hold 3:1 on what's beside
/// them.
#[test]
fn the_book_s_and_chat_s_glass_goes_opaque_in_place() {
    let reply = ruled_reply();
    let mut rt = mac_with(keyed(), [reply.clone()]);
    let current = rt.state.book().unwrap().toc_entry().expect("a current entry");
    let row = format!("toc-{current}");
    let chrome = Surface {
        what: "the chrome",
        glass: "chrome-group",
        keys: &["chrome-group", "chrome-close", "chrome-settings", "chrome-ask-ai"],
    };
    assert_goes_opaque_in_place(&mut rt, &chrome, "book");

    press(&mut rt, "chrome-toc");
    let toc = Surface {
        what: "the ToC",
        glass: "toc-glass",
        keys: &["toc-glass", &row],
    };
    assert_goes_opaque_in_place(&mut rt, &toc, "book");
    // Under Increase Contrast the current entry's tint has an edge (it's 1.1:1 on the glass).
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    let ratio = edge_ratio(&capture(&mut rt, "book"), &rt, &row, 2.0);
    assert!(
        ratio >= 3.0,
        "the current entry's edge is {ratio:.2}:1 on the ToC's glass"
    );
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    key(&mut rt, Key::Escape);

    press(&mut rt, "folio");
    let scrubber = Surface {
        what: "the scrubber",
        glass: "scrubber",
        keys: &["scrubber", "scrubber-track", "scrubber-thumb"],
    };
    assert_goes_opaque_in_place(&mut rt, &scrubber, "book");
    key(&mut rt, Key::Escape);

    press(&mut rt, "chrome-settings");
    let aa = Surface {
        what: "Aa",
        glass: "reading-settings-glass",
        keys: &["reading-settings-glass", "theme-trigger", "font-size-up"],
    };
    assert_goes_opaque_in_place(&mut rt, &aa, "book");
    press(&mut rt, "theme-trigger");
    let listbox = Surface {
        what: "Aa's Theme listbox",
        glass: "theme-content",
        keys: &["theme-content", "theme-option-sepia"],
    };
    assert_goes_opaque_in_place(&mut rt, &listbox, "book");
    // Under Increase Contrast the current option's tint has an edge (it's 1.1:1 on the glass).
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    let ratio = edge_ratio(&capture(&mut rt, "book"), &rt, "theme-option-day", 2.0);
    assert!(ratio >= 3.0, "the current option's edge is {ratio:.2}:1 on the listbox");
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    key(&mut rt, Key::Escape);

    // Increase Contrast in each theme, Aa open: the capsules' edges on its glass, the folio.
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        run_out(&mut rt);
        let shot = capture(&mut rt, "book");
        for capsule in ["theme-trigger", "stepper-font-size-capsule"] {
            let ratio = edge_ratio(&shot, &rt, capsule, 2.0);
            assert!(
                ratio >= 3.0,
                "{theme:?}: {capsule}'s edge is {ratio:.2}:1 on Aa's glass"
            );
        }
        let paper = theme.colors().0;
        let ink = strongest(&shot, 2.0, rect(&rt, "page-label"), paper);
        let ratio = contrast(ink, paper);
        assert!(ratio >= 7.0, "{theme:?}: the folio is {ratio:.2}:1 on the paper");
        let ratio = rim_ratio(&shot, &rt, "reading-settings-glass");
        assert!(ratio >= 4.5, "{theme:?}: Aa's rim is {ratio:.2}:1");
    }
    // Both settings at once: still opaque, the rim still ink.
    prefer(&mut rt, Opaque::ReduceTransparency, true);
    let glass = info(&rt, "reading-settings-glass");
    assert!(
        glass.fill.a == 1.0 && glass.backdrop_blur == 0.0,
        "both on: Aa's glass {glass:?}"
    );
    let ratio = rim_ratio(&capture(&mut rt, "book"), &rt, "reading-settings-glass");
    assert!(ratio >= 4.5, "both on: Aa's rim is {ratio:.2}:1");
    prefer(&mut rt, Opaque::ReduceTransparency, false);
    testing::choose_theme(&mut rt, Theme::Day);
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    key(&mut rt, Key::Escape);

    crate::chat::open_chat(&mut rt);
    crate::chat::ask(&mut rt, "Which city?");
    reply.release_all();
    testing::take_reply(&mut rt, &reply);
    crate::chat::blur(&mut rt);
    run_out(&mut rt);
    // The reply's rule follows Increase Contrast both ways (the chat caches its Markdown look).
    let rule = |rt: &mut Rt| {
        let [x, y, w, h] = rect(rt, "chat-message-1");
        let shot = capture(rt, "book");
        let paper = Theme::Day.colors().0;
        // Down the reply's middle: only the rule crosses it (its words are short).
        contrast(strongest(&shot, 2.0, [x + w * 0.5, y, 1.0, h], paper), paper)
    };
    let usual = rule(&mut rt);
    assert!(usual > 1.05 && usual < 3.0, "no usual rule in the reply: {usual:.2}:1");
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    let firm = rule(&mut rt);
    assert!(firm >= 3.0, "under Increase Contrast the reply's rule is {firm:.2}:1");
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    let back = rule(&mut rt);
    assert!(
        (back - usual).abs() < 0.05,
        "the rule is {back:.2}:1 after, {usual:.2}:1 before"
    );
    let chat = Surface {
        what: "the chat's composer",
        glass: "chat-composer",
        keys: &[
            "chat-header",
            "chat-composer",
            "chat-close",
            "chat-model-trigger",
            "chat-reset",
            "chat-send",
        ],
    };
    assert_goes_opaque_in_place(&mut rt, &chat, "book");
    let close = Surface {
        what: "the chat's Close",
        glass: "chat-close",
        keys: &["chat-close"],
    };
    assert_goes_opaque_in_place(&mut rt, &close, "book");
    // The chat's Reset, a neutral pill on the paper (decided in #327 for all of them): an edge
    // that holds 3:1 in each theme.
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        run_out(&mut rt);
        let shot = capture(&mut rt, "book");
        let ratio = edge_ratio(&shot, &rt, "chat-reset", 2.0);
        assert!(ratio >= 3.0, "{theme:?}: Reset's edge is {ratio:.2}:1 beside it");
    }
    testing::choose_theme(&mut rt, Theme::Day);
    run_out(&mut rt);
    press(&mut rt, "chat-model-trigger");
    let models = Surface {
        what: "the chat's model listbox",
        glass: "chat-model-content",
        keys: &["chat-model-content"],
    };
    assert_goes_opaque_in_place(&mut rt, &models, "book");
}

/// The delete dialog's panel (rune-kit's headless dialog keys it `<key>-dialog`).
const PANEL: &str = "delete-dialog-dialog";

/// A library of ten books with light covers, in Night (so the dark glass is over art that's
/// lighter than its paper), in an 800 × 600 window at 2×.
fn night_library() -> (TestLibrary, Rt, i64) {
    let library = TestLibrary::new();
    let svg = crate::library::solid_svg("#f4f1ea");
    let mut first = 0;
    for i in 0..10 {
        library.set_now(100 + i as i64);
        let cover = Some(("cover.svg", "image/svg+xml", svg.as_slice()));
        first = library.seed(
            &format!("book{i}"),
            &crate::library::epub_with_cover(&format!("Book {i}"), "A. Writer", cover),
        );
    }
    let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    testing::choose_theme(&mut rt, Theme::Night);
    run_out(&mut rt);
    (library, rt, first)
}

/// The library's tools, the delete dialog (over light covers) and Settings' glass (the Reader
/// theme group, its Theme listbox, the AI groups) go opaque in place under Reduce Transparency and
/// under Increase Contrast, in Night. Then Settings › AI's Reset to default, a neutral pill on the
/// group's glass (decided in #327 for all of them), has an edge that holds 3:1 in each theme, off
/// as it is while the template is the default (#318 §3: "the glass keeps its edge").
#[test]
fn the_library_s_and_settings_glass_goes_opaque_in_place() {
    let (_library, mut rt, newest) = night_library();
    let tools = Surface {
        what: "the library's Edit",
        glass: "edit-toggle",
        keys: &["library-add", "edit-toggle", "library-settings"],
    };
    assert_goes_opaque_in_place(&mut rt, &tools, "library");
    press(&mut rt, "edit-toggle");
    press(&mut rt, &format!("delete-{newest}"));
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"));
    let dialog = Surface {
        what: "the delete dialog",
        glass: PANEL,
        keys: &[PANEL, "delete-cancel", "delete-confirm"],
    };
    assert_goes_opaque_in_place(&mut rt, &dialog, "library");
    // Under Increase Contrast Cancel's edge is the ink on the opaque panel (Night's usual edge,
    // made to hold 3:1 on the glass over dimmed art, is 5:1 on the paper), and Delete's red holds
    // 4.5:1 on it.
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    let shot = capture(&mut rt, "library");
    for (pill, least) in [("delete-cancel", 7.0), ("delete-confirm", 4.5)] {
        let ratio = edge_ratio(&shot, &rt, pill, 1.5);
        assert!(ratio >= least, "{pill}'s edge is {ratio:.2}:1 on the panel");
    }
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    key(&mut rt, Key::Escape);
    press(&mut rt, "edit-toggle");

    press(&mut rt, "library-settings");
    let group = Surface {
        what: "Settings' Reader theme group",
        glass: "reader-theme-glass",
        keys: &["reader-theme-glass", "theme-trigger", "settings-back"],
    };
    assert_goes_opaque_in_place(&mut rt, &group, "settings-screen");
    // Under Increase Contrast the open section's tint has an edge, and the group's hairlines
    // hold 3:1 on it.
    prefer(&mut rt, Opaque::IncreaseContrast, true);
    let shot = capture(&mut rt, "settings-screen");
    let ratio = edge_ratio(&shot, &rt, "section-reader-theme", 2.0);
    assert!(ratio >= 3.0, "the open section's edge is {ratio:.2}:1 beside it");
    let [x, y, w, _] = rect(&rt, "reader-rule-1");
    let (line, glass) = (
        pixel(&shot, 2.0, (x + w * 0.5, y + 0.5)),
        pixel(&shot, 2.0, (x + w * 0.5, y + 4.0)),
    );
    let ratio = contrast(line, glass);
    assert!(
        ratio >= 3.0,
        "a hairline is {ratio:.2}:1 on the group ({line:?} on {glass:?})"
    );
    prefer(&mut rt, Opaque::IncreaseContrast, false);
    press(&mut rt, "theme-trigger");
    let listbox = Surface {
        what: "Settings' Theme listbox",
        glass: "theme-content",
        keys: &["theme-content", "theme-option-sepia"],
    };
    assert_goes_opaque_in_place(&mut rt, &listbox, "settings-screen");
    key(&mut rt, Key::Escape);

    press(&mut rt, "section-ai");
    // The template's group is below the keys' in a 600 pt window: scrolled to it.
    rt.pointer_move(500.0, 400.0);
    rt.wheel_event(rune::WheelEvent::new(0.0, -2000.0).at(500.0, 400.0));
    settle(&mut rt);
    run_out(&mut rt);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        run_out(&mut rt);
        let shot = capture(&mut rt, "settings-screen");
        let ratio = edge_ratio(&shot, &rt, "template-reset", 2.0);
        assert!(
            ratio >= 3.0,
            "{theme:?}: Reset to default's edge is {ratio:.2}:1 on the glass"
        );
    }
}

/// Each drawn element's path, opacity, scale and rect.
type Pose = Vec<(String, f32, f32, [f32; 4])>;

/// Everything drawn of the surface keyed `key` (it and all inside it) with what holds it. `None`
/// while it isn't drawn.
fn pose(rt: &Rt, key: &str) -> Option<Pose> {
    let elements = rt.elements();
    let surface = elements.iter().find(|e| e.key.as_deref() == Some(key))?;
    let within = format!("{}/", surface.path);
    let mine = |e: &&rune::ElementInfo| {
        e.path == surface.path || e.path.starts_with(&within) || within.starts_with(&format!("{}/", e.path))
    };
    Some(
        elements
            .iter()
            .filter(mine)
            .map(|e| (e.path.clone(), e.opacity * e.layer_opacity, e.scale, e.rect))
            .collect(),
    )
}

/// Under Reduce Motion, a press on `opener` draws each of `surfaces` at rest on the very next
/// frame: as it is once everything has run out. Pressed without `settle`, so the frames play as a
/// window's would.
fn assert_opens_at_rest(rt: &mut Rt, opener: &str, surfaces: &[&str]) {
    let (x, y) = centre_of(rt, opener);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    let first: Vec<Option<Pose>> = surfaces.iter().map(|k| pose(rt, k)).collect();
    run_out(rt);
    for (k, first) in surfaces.iter().zip(first) {
        let first = first.unwrap_or_else(|| panic!("{opener} didn't open {k}"));
        let rest = pose(rt, k).expect("still open");
        // What's drawn in both (the chat's content can change as the store answers on the key).
        let moved: Vec<_> = first
            .iter()
            .filter_map(|f| {
                let r = rest.iter().find(|r| r.0 == f.0)?;
                (r != f).then(|| (f.clone(), r.clone()))
            })
            .collect();
        assert!(
            moved.is_empty(),
            "{k}, opened by {opener}: the first frame isn't at rest (first, rest): {moved:?}"
        );
    }
}

/// Under Reduce Motion, Escape takes `surface` away on the very next frame: no fade out.
fn assert_closes_at_once(rt: &mut Rt, surface: &str) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    let left = rt.elements().into_iter().any(|e| e.key.as_deref() == Some(surface));
    assert!(!left, "{surface} is still drawn the frame after Escape");
    settle(rt);
    run_out(rt);
}

/// Reduce Motion in the book (#327; Apple: no animating into and out of blurs): the ToC, the
/// scrubber (#362), Aa, its
/// Theme listbox, the chat panel with its scrim and its model listbox each show at rest on the
/// first frame after the press that opens them, and the listboxes and the ToC go on the first
/// frame after Escape. (The listboxes fade over a quarter of a second otherwise, and Rune's Reduce
/// Motion alone only shortens that fade, the blur building up with it.)
#[test]
fn reduce_motion_draws_the_book_s_surfaces_at_rest_at_once() {
    let mut rt = mac_with(keyed(), []);
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    assert_opens_at_rest(&mut rt, "chrome-toc", &["toc-glass"]);
    assert_closes_at_once(&mut rt, "toc-glass");
    assert_opens_at_rest(&mut rt, "folio", &["scrubber"]);
    assert_closes_at_once(&mut rt, "scrubber");
    assert_opens_at_rest(&mut rt, "chrome-settings", &["reading-settings-glass"]);
    assert_opens_at_rest(&mut rt, "theme-trigger", &["theme-content"]);
    assert_closes_at_once(&mut rt, "theme-content");
    key(&mut rt, Key::Escape);
    assert_opens_at_rest(&mut rt, "chrome-ask-ai", &["chat-panel", "chat-scrim"]);
    settle(&mut rt);
    assert_opens_at_rest(&mut rt, "chat-model-trigger", &["chat-model-content"]);
    assert_closes_at_once(&mut rt, "chat-model-content");
}

/// Reduce Motion in the library and Settings (#327): the delete dialog and its scrim show at rest
/// on the first frame after the trash's press and go on the first after Escape, and Settings'
/// Theme listbox shows at rest at once.
#[test]
fn reduce_motion_draws_the_dialog_and_settings_listbox_at_rest_at_once() {
    let (_library, mut rt, newest) = night_library();
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    press(&mut rt, "edit-toggle");
    assert_opens_at_rest(&mut rt, &format!("delete-{newest}"), &[PANEL, "delete-dialog-scrim"]);
    assert_closes_at_once(&mut rt, PANEL);
    press(&mut rt, "edit-toggle");
    press(&mut rt, "library-settings");
    assert_opens_at_rest(&mut rt, "theme-trigger", &["theme-content"]);
    assert_closes_at_once(&mut rt, "theme-content");
}
