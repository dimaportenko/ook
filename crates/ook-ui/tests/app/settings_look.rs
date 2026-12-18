//! Settings, AI and Acknowledgements in paper and glass (slice 13, #326; #318 §9): the screen
//! centred up to 1010 wide, a sidebar from 640 pt and a list below, the groups of flat glass, the
//! shared controls in rows with hairlines, the key fields and the template editors on paper with
//! a 3:1 edge, and the pills. Geometry is read from the elements laid out, looks from the pixels
//! the headless runtime draws, in small regions. A key here is a made-up one in a `Memory` store.

use std::sync::Arc;

use ook_core::Theme;
use ook_core::ai::Provider;
use ook_core::secrets::{Memory, SecretStore};
use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods};

use crate::paper_and_glass::contrast;
use crate::settings::{Rt, centre_of, click, tap};
use crate::theme::{capture, flat_glass, pixel, run_out};

type Shot = (usize, Vec<u8>);

/// A made-up key, never a real one.
const MADE_UP: &str = "not-a-real-key";
/// "Acknowledgements" as the sidebar sets it (15 pt medium) and the narrow list (16 pt medium),
/// in the bundled UI face: their widths pin the type.
const ACK_WIDE: f32 = 142.0;
const ACK_NARROW: f32 = 151.5;
/// "Line length" as a Reader theme row sets it (15 pt medium).
const LINE_LENGTH_MEDIUM: f32 = 79.1;

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

/// The library over a `Memory` store, OpenAI's key set when `key_set`, in a Mac window of `size`
/// at `scale`, settled, with the Settings screen open.
fn settings(library: &TestLibrary, key_set: bool, size: (f32, f32), scale: f32) -> Rt {
    let store = Arc::new(Memory::default());
    if key_set {
        store.set("openai-api-key", MADE_UP).expect("the memory store writes");
    }
    settings_over(library, store, size, scale)
}

/// [`settings`] over `store`.
fn settings_over(library: &TestLibrary, store: ook_ui::Secrets, size: (f32, f32), scale: f32) -> Rt {
    let mut rt = testing::headless(testing::with_secrets(library.services(), store), size, scale);
    settle(&mut rt);
    let gear = centre_of(&rt, "library-settings");
    click(&mut rt, gear);
    run_out(&mut rt);
    rt
}

fn open(rt: &mut Rt, section: &str) {
    let at = centre_of(rt, &format!("section-{section}"));
    click(rt, at);
    run_out(rt);
}

/// The content's margin either side at a usable width (#318 §9: centred up to 1010, the
/// library's 89 % above 1050, else 92 %).
fn side_at(usable: f32) -> f32 {
    let share = if usable > 1050.0 { 0.89 } else { 0.92 };
    (usable - (usable * share).min(1010.0)) / 2.0
}

/// Every control on screen, by its target: the focusable elements a press reaches, less the
/// section's scroll.
fn controls(rt: &Rt) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| e.focusable && !e.inert && !e.exiting && e.key.as_deref() != Some("settings-section"))
        .map(|e| (e.key.clone().unwrap_or(e.path), e.target))
        .collect()
}

/// No two controls' targets overlap, each is inside the window with room for its ring (2 pt, 3 pt
/// out: 5), and each in the section's scroll has that room inside the scroll too, so no ring is
/// clipped at its edges (#318 §3).
fn assert_fits(rt: &Rt, (width, _): (f32, f32), place: &str) {
    let controls = controls(rt);
    assert!(!controls.is_empty(), "{place}: no controls");
    let scroll = rt.presented("settings-section").map(|(r, _)| r);
    for (i, (key, r)) in controls.iter().enumerate() {
        assert!(
            r[0] >= 5.0 && right(*r) <= width - 5.0,
            "{place}: {key} at {r:?} leaves no room for its ring in a {width} pt window"
        );
        if let Some(s) = scroll
            && r[0] >= s[0]
            && right(*r) <= right(s)
        {
            assert!(
                r[0] - s[0] >= 5.0 && right(s) - right(*r) >= 5.0,
                "{place}: {key} at {r:?} is too near its scroll's edge {s:?}"
            );
        }
        for (other, o) in &controls[i + 1..] {
            let apart = right(*r) <= o[0] || right(*o) <= r[0] || bottom(*r) <= o[1] || bottom(*o) <= r[1];
            assert!(apart, "{place}: {key} {r:?} overlaps {other} {o:?}");
        }
    }
}

/// #318 §9's geometry at 1280 and 1100 (89 % under the 1010 cap), on both sides of 640 and 720,
/// and at the phone's sizes (320 × 568, 390 × 844 and 844 × 390): the content centred up to
/// 1010; from 640 a sidebar of 210–246 with rows 49 high and 5 apart, below it a list with rows
/// 60 high; and in every section no target overlaps another, and every one keeps room for its
/// ring. Settings › AI's actions stack below
/// a field that would be too narrow beside them (320 pt, Save and Forget). The section open and a
/// key typed but not saved survive every width change on the way.
#[test]
fn settings_fit_every_width_and_keep_the_section_through_a_resize() {
    let library = TestLibrary::new();
    let mut rt = settings(&library, true, (1280.0, 900.0), 1.0);
    open(&mut rt, "ai");
    // A key typed and not saved (opening a section drops it, by design: #244's input rows).
    let type_key = |rt: &mut Rt| {
        let field = centre_of(rt, "openai-key-field");
        click(rt, field);
        rt.key(KeyEvent {
            key: Key::Text("typed".into()),
            mods: Mods::default(),
        });
        settle(rt);
    };
    type_key(&mut rt);
    for size in [
        (1280.0, 900.0),
        // Between 1050 and the cap: 89 % of the window, not 92 %.
        (1100.0, 800.0),
        (720.0, 700.0),
        (719.0, 700.0),
        (640.0, 700.0),
        (639.0, 700.0),
        (844.0, 390.0),
        (390.0, 844.0),
        (320.0, 568.0),
    ] {
        rt.set_viewport(size, 1.0);
        settle(&mut rt);
        run_out(&mut rt);
        let place = format!("{size:?}");
        let narrow = size.0 < 640.0;
        // Still on AI, with the key typed.
        assert!(rt.presented("openai-key-field").is_some(), "{place}: AI was left");
        assert!(
            !testing::provider_key_draft_is_empty(&rt, Provider::OpenAi),
            "{place}: the typed key was dropped"
        );
        let side = side_at(size.0);
        let back = rect(&rt, "settings-back");
        assert!((back[0] - side).abs() <= 0.5, "{place}: back at {} for {side}", back[0]);
        let group = rect(&rt, "openai-glass");
        assert!(
            (right(group) - (size.0 - side)).abs() <= 0.5,
            "{place}: the group ends at {} for {}",
            right(group),
            size.0 - side
        );
        if narrow {
            assert!(rt.presented("settings-sidebar").is_none(), "{place}");
        } else {
            let sidebar = rect(&rt, "settings-sidebar");
            assert!((210.0..=246.0).contains(&sidebar[2]), "{place}: sidebar {}", sidebar[2]);
            let (ai, ack) = (rect(&rt, "section-ai"), rect(&rt, "section-acknowledgements"));
            assert_eq!((ai[3], ack[1] - bottom(ai)), (49.0, 5.0), "{place}: the sidebar's rows");
            // The gap beside it: 5 % of the window, within 24–72.
            let gap = (size.0 * 0.05).clamp(24.0, 72.0);
            assert!(
                (group[0] - right(sidebar) - gap).abs() <= 0.5,
                "{place}: the gap is {} for {gap}",
                group[0] - right(sidebar)
            );
        }
        // The header's room above: 40, 24 on a compact window (≤ 700), 22 narrow.
        let above = if narrow {
            22.0
        } else if size.0 <= 700.0 {
            24.0
        } else {
            40.0
        };
        let header = rect(&rt, "settings-header");
        let top = rect(&rt, "settings-title")[1].min(back[1]);
        assert_eq!(top - header[1], above, "{place}: the header's room above");
        // Beside the field, the actions leave it at least 160 wide; under it (a wide window keeps
        // them beside, the 320 pt phone stacks them), they end at its trailing edge.
        let (field, save) = (rect(&rt, "openai-key-field"), rect(&rt, "openai-key-save"));
        let stacked = save[1] >= bottom(field);
        if stacked {
            let forget = rect(&rt, "openai-key-forget");
            assert!((right(forget) - right(field)).abs() <= 0.5, "{place}: {forget:?}");
        } else {
            assert!(
                field[2] >= 160.0,
                "{place}: the field is {} beside its actions",
                field[2]
            );
        }
        if size.0 == 1280.0 || size.0 == 320.0 {
            assert_eq!(
                stacked,
                size.0 == 320.0,
                "{place}: Save at {save:?}, the field {field:?}"
            );
        }
        assert_fits(&rt, size, &format!("{place} AI"));
        // The other two sections, then back to AI.
        for section in ["reader-theme", "acknowledgements"] {
            if narrow {
                let back = centre_of(&rt, "settings-back");
                tap(&mut rt, back);
                let list = rect(&rt, "settings-list-glass");
                // Rows 60 apart, each hairline inside the next one's 60 (the study's border-box).
                let (first, last) = (rect(&rt, "section-reader-theme"), rect(&rt, "section-acknowledgements"));
                assert_eq!(
                    (first[3], bottom(last) - first[1]),
                    (60.0, 180.0),
                    "{place}: the list's rows"
                );
                assert!((list[0] - side).abs() <= 0.5, "{place}: the list at {list:?}");
                let at = centre_of(&rt, &format!("section-{section}"));
                tap(&mut rt, at);
                run_out(&mut rt);
            } else {
                open(&mut rt, section);
            }
            if section == "reader-theme" {
                // The six capsules: 45 % of a row within 150–218, or 148 narrow (#318 §6).
                let capsule = rect(&rt, "theme-trigger")[2];
                let row = rect(&rt, "reader-theme")[2];
                let want = if narrow {
                    148.0
                } else {
                    (row * 0.45).clamp(150.0, 218.0)
                };
                assert!(
                    (capsule - want).abs() <= 1.0,
                    "{place}: a capsule is {capsule} for {want}"
                );
            }
            assert_fits(&rt, size, &format!("{place} {section}"));
        }
        if narrow {
            let back = centre_of(&rt, "settings-back");
            tap(&mut rt, back);
            let at = centre_of(&rt, "section-ai");
            tap(&mut rt, at);
            run_out(&mut rt);
        } else {
            open(&mut rt, "ai");
        }
        type_key(&mut rt);
    }
}

/// How far `p` is from `from` toward `to` (0 to 1), channel-wise.
fn toward(p: [u8; 3], from: [u8; 3], to: [u8; 3]) -> f32 {
    let (mut num, mut den) = (0.0, 0.0);
    for c in 0..3 {
        let d = to[c] as f32 - from[c] as f32;
        num += (p[c] as f32 - from[c] as f32) * d;
        den += d * d;
    }
    (num / den).clamp(0.0, 1.0)
}

fn near(a: [u8; 3], b: [u8; 3], within: u8) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= within)
}

/// The colour of `key`'s fill, `dx` in from its leading edge, half-way down.
fn fill_of(rt: &Rt, shot: &Shot, key: &str, dx: f32) -> [u8; 3] {
    let [x, y, _, h] = rect(rt, key);
    pixel(shot, 2.0, (x + dx, y + h * 0.5))
}

/// The screen's look at 900 × 700 in Day (#318 §9, the study's `.preferences`): the header 40
/// above and 32 below its 46 pt heading; the sidebar's open row tinted with its words in the
/// accent's ink, a row under the pointer washed; Reader theme's group of flat glass rounded 23,
/// 24 in, its rows at least 74 high with hairlines between; the section heading 35 high, 6 below
/// the header and 22 above its group. Then Settings › AI: each group 21 × 24 in and 18 apart, its
/// heading 16 above the key row, the key row 12 above the form and the note 10 below it; the key
/// field on paper, 48 high, rounded 15, its text 14 in, its edge 3:1 against the paper and the
/// glass, and its ring the accent's 3 pt out; Save in ink (muted halfway while blank) and Forget
/// destructive, 15 pt in; the template's editor in the same box, 12 × 14 in.
#[test]
fn settings_groups_fields_and_pills_take_the_study_s_look() {
    let library = TestLibrary::new();
    // OpenAI's key kept, its writes held until the test opens them: a Save in flight.
    let store = Arc::new(crate::ai_settings::WriteGated::with_key(MADE_UP));
    let mut rt = settings_over(&library, store.clone(), (900.0, 700.0), 2.0);
    let r = Theme::Day;
    let (paper, ink) = r.colors();
    let glass = flat_glass(r);

    // The header.
    let (header, title) = (rect(&rt, "settings-header"), rect(&rt, "settings-title"));
    assert_eq!(
        (title[1] - header[1], title[3], bottom(header) - bottom(title)),
        (40.0, 46.0, 32.0),
        "the header's room"
    );
    let back = rect(&rt, "settings-back");
    assert_eq!((back[2], title[0] - right(back)), (44.0, 16.0), "the back button");
    // Its label's type: "Acknowledgements" in 15 pt medium measures this wide.
    let label = rect(&rt, "section-acknowledgements-label");
    assert!(
        (label[2] - ACK_WIDE).abs() <= 0.5,
        "the sidebar's label is {} wide",
        label[2]
    );

    // The sidebar: the open row tinted, its words in the accent's ink; a hovered row washed.
    let ai = centre_of(&rt, "section-ai");
    rt.pointer_move(ai.0, ai.1);
    run_out(&mut rt);
    let shot = capture(&mut rt, "settings-screen");
    let tint = fill_of(&rt, &shot, "section-reader-theme", 6.0);
    assert!(
        toward(tint, paper, r.accent()) > 0.05,
        "the open row {tint:?} isn't tinted"
    );
    let hovered = fill_of(&rt, &shot, "section-ai", 6.0);
    let spread = hovered.iter().max().unwrap() - hovered.iter().min().unwrap();
    assert!(
        toward(hovered, paper, ink) > 0.03 && spread <= 5,
        "the hovered row {hovered:?} isn't washed in ink"
    );
    let plain = fill_of(&rt, &shot, "section-acknowledgements", 6.0);
    assert!(near(plain, paper, 2), "a plain row {plain:?} isn't on the paper");
    // Each row's glyph: 21 pt, 14 in.
    let [x, y, ..] = rect(&rt, "section-acknowledgements");
    let glyph = crate::paper_and_glass::strongest(&shot, 2.0, [x + 14.0, y + 14.0, 21.0, 21.0], paper);
    assert!(contrast(glyph, paper) > 4.5, "no glyph on the row: {glyph:?}");
    // The back button: a circle of flat glass.
    let inside = pixel(&shot, 2.0, (back[0] + 5.0, back[1] + 22.0));
    assert!(
        near(inside, glass, 3),
        "the back button {inside:?} isn't flat glass {glass:?}"
    );
    let words = crate::paper_and_glass::strongest(&shot, 2.0, rect(&rt, "section-reader-theme"), tint);
    assert!(
        words[0] > words[1] + 40 && contrast(words, tint) >= 4.5,
        "the open row's words {words:?} aren't the accent's ink"
    );
    let words = crate::paper_and_glass::strongest(&shot, 2.0, rect(&rt, "section-acknowledgements"), paper);
    assert!(near(words, ink, 24), "a plain row's words {words:?} aren't the ink");

    // Reader theme's group: flat glass, rounded 23, 24 in, rows of at least 74, hairlines.
    let group = rect(&rt, "reader-theme-glass");
    let heading = rect(&rt, "section-heading");
    assert_eq!(
        (heading[1] - bottom(header), heading[3], group[1] - bottom(heading)),
        (6.0, 35.0, 22.0),
        "the section heading's room"
    );
    let (theme_row, font_row) = (rect(&rt, "reader-theme"), rect(&rt, "reader-font"));
    assert_eq!(
        (theme_row[0] - group[0], theme_row[1] - group[1]),
        (24.0, 2.0),
        "the group's padding"
    );
    // Rows 74 apart, each hairline inside the next row's 74 (the study's border-box `border-top`).
    let size = rect(&rt, "stepper-font-size");
    assert_eq!(
        (
            theme_row[3],
            bottom(font_row) - bottom(theme_row),
            bottom(size) - bottom(font_row)
        ),
        (74.0, 74.0, 74.0),
        "the rows' pitch"
    );
    // Its label in 15 pt medium: "Line length" measures this wide.
    let label = rect(&rt, "stepper-line-length-label")[2];
    assert!(
        (label - LINE_LENGTH_MEDIUM).abs() <= 0.5,
        "a row's label is {label} wide"
    );
    let inside = pixel(&shot, 2.0, (group[0] + 8.0, theme_row[1] + 37.0));
    assert!(
        near(inside, glass, 3),
        "the group {inside:?} isn't flat glass {glass:?}"
    );
    let corner = pixel(&shot, 2.0, (group[0] + 2.0, group[1] + 2.0));
    assert!(near(corner, paper, 3), "the group's corner {corner:?} isn't round");
    let rule = rect(&rt, "reader-rule-1");
    assert_eq!((rule[1], rule[3]), (bottom(theme_row), 1.0), "the hairline");
    assert_eq!(font_row[1], bottom(rule), "the next row");
    let line = pixel(&shot, 2.0, (group[0] + 60.0, rule[1] + 0.5));
    assert!(
        toward(line, glass, ink) > 0.08,
        "no hairline between the rows: {line:?} on {glass:?}"
    );

    // The sidebar's keyboard ring: 2 pt in the accent, 3 pt out.
    rt.focus_by_role_in("settings-sidebar", "button", "AI");
    run_out(&mut rt);
    let shot = capture(&mut rt, "settings-screen");
    let ai = rect(&rt, "section-ai");
    let ring = pixel(&shot, 2.0, (ai[0] - 4.0, ai[1] + ai[3] * 0.5));
    assert!(
        toward(ring, paper, r.accent()) > 0.5,
        "no ring on the focused row: {ring:?}"
    );

    // Settings › AI.
    open(&mut rt, "ai");
    let field = centre_of(&rt, "openai-key-field");
    click(&mut rt, field);
    run_out(&mut rt);
    let shot = capture(&mut rt, "settings-screen");
    let (openai, gemini, template) = (
        rect(&rt, "openai-glass"),
        rect(&rt, "gemini-glass"),
        rect(&rt, "template-glass"),
    );
    assert_eq!(
        (gemini[1] - bottom(openai), template[1] - bottom(gemini)),
        (18.0, 18.0),
        "the groups' gaps"
    );
    let (heading, status_row, form, note) = (
        rect(&rt, "openai-heading"),
        rect(&rt, "openai-key-row"),
        rect(&rt, "openai-key-form"),
        rect(&rt, "openai-note"),
    );
    assert_eq!(
        (
            heading[0] - openai[0],
            heading[1] - openai[1],
            bottom(openai) - bottom(note)
        ),
        (24.0, 21.0, 21.0),
        "the group's padding"
    );
    assert_eq!(
        (
            status_row[1] - bottom(heading),
            form[1] - bottom(status_row),
            note[1] - bottom(form)
        ),
        (16.0, 12.0, 10.0),
        "the group's rhythm"
    );
    assert_eq!(note[3], 19.5, "the note is 13 at 1.5×");
    let key_field = rect(&rt, "openai-key-field");
    assert_eq!(key_field[3], 48.0, "the key field's height");
    let editor = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("input") && e.path.contains("openai-key-field"))
        .expect("the key field's editor");
    assert_eq!(editor.rect[0] - key_field[0], 14.0, "the key's text inset");
    assert!(
        (editor.rect[3] - 16.0 * 1.4).abs() < 0.01,
        "the key's line is {}",
        editor.rect[3]
    );
    let field_paper = pixel(&shot, 2.0, (key_field[0] + 8.0, key_field[1] + 24.0));
    assert!(
        near(field_paper, paper, 2),
        "the field {field_paper:?} isn't on the paper"
    );
    let edge =
        crate::paper_and_glass::strongest(&shot, 2.0, [key_field[0] - 0.5, key_field[1] + 20.0, 2.0, 8.0], paper);
    assert!(
        contrast(edge, paper) >= 3.0 && contrast(edge, glass) >= 3.0,
        "the field's edge {edge:?} doesn't hold 3:1"
    );
    let corner = pixel(&shot, 2.0, (key_field[0] + 1.5, key_field[1] + 1.5));
    assert!(!near(corner, paper, 2), "the field's corner {corner:?} isn't round");
    // A click puts the focus and the caret in the field, and no ring (#351); out and back by
    // the keys, its ring.
    let ring = pixel(&shot, 2.0, (key_field[0] - 4.0, key_field[1] + 24.0));
    assert!(
        toward(ring, glass, r.accent()) < 0.2,
        "a ring round the field a click focused: {ring:?}"
    );
    crate::chat_look::tab_out_and_back(&mut rt);
    let ring = pixel(
        &capture(&mut rt, "settings-screen"),
        2.0,
        (key_field[0] - 4.0, key_field[1] + 24.0),
    );
    assert!(
        toward(ring, glass, r.accent()) > 0.5,
        "no ring 3 pt out of the field the keys focused: {ring:?}"
    );

    // Save: blank, it's the ink muted halfway to the paper; Forget is destructive.
    let save = fill_of(&rt, &shot, "openai-key-save", 6.0);
    let muted = toward(save, ink, paper);
    assert!((0.4..0.6).contains(&muted), "blank Save {save:?} isn't muted halfway");
    let forget = fill_of(&rt, &shot, "openai-key-forget", 6.0);
    assert!(near(forget, [0xc8, 0x39, 0x30], 2), "Forget {forget:?}");
    for pill in ["openai-key-save", "openai-key-forget"] {
        let (p, label) = (rect(&rt, pill), rect(&rt, &format!("{pill}-label")));
        assert_eq!((label[0] - p[0], p[3]), (15.0, 44.0), "{pill}'s padding and height");
    }
    // Forget under the pointer: #AD3029.
    let at = centre_of(&rt, "openai-key-forget");
    rt.pointer_move(at.0, at.1);
    run_out(&mut rt);
    let shot = capture(&mut rt, "settings-screen");
    let forget = fill_of(&rt, &shot, "openai-key-forget", 6.0);
    assert!(
        near(forget, [0xad, 0x30, 0x29], 2),
        "Forget under the pointer {forget:?}"
    );
    rt.key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    run_out(&mut rt);
    let shot = capture(&mut rt, "settings-screen");
    let save = fill_of(&rt, &shot, "openai-key-save", 6.0);
    assert!(near(save, ink, 2), "Save with a key typed {save:?} isn't the ink");
    // While that Save is written, Forget is off: muted halfway to the paper.
    let at = centre_of(&rt, "openai-key-save");
    crate::ai_settings::click_now(&mut rt, at);
    let shot = capture(&mut rt, "settings-screen");
    let forget = fill_of(&rt, &shot, "openai-key-forget", 6.0);
    let muted = toward(forget, [0xc8, 0x39, 0x30], paper);
    assert!(
        (0.4..0.6).contains(&muted),
        "Forget while busy {forget:?} isn't muted halfway"
    );
    store.open();
    settle(&mut rt);

    // The template's editor: the same box, 12 above and 14 in.
    let field = rect(&rt, "template-field");
    let editor = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("input") && e.path.contains("template-field"))
        .expect("the template's editor");
    assert_eq!(
        (editor.rect[0] - field[0], editor.rect[1] - field[1]),
        (14.0, 12.0),
        "the editor's inset"
    );
    let (heading, status_row, hint) = (
        rect(&rt, "template-heading"),
        rect(&rt, "template-row"),
        rect(&rt, "template-hint"),
    );
    assert_eq!(
        (
            status_row[1] - bottom(heading),
            field[1] - bottom(status_row),
            hint[1] - bottom(field)
        ),
        (16.0, 12.0, 10.0),
        "the template group's rhythm"
    );
    let reset = rect(&rt, "template-reset");
    assert_eq!(
        (rect(&rt, "template-reset-label")[0] - reset[0], reset[3]),
        (15.0, 44.0),
        "Reset's pill"
    );
}

/// A narrow window (390 × 844): the list on a group of glass rounded 22, its rows 60 high with
/// hairlines between and a quiet chevron at each one's end; the header 22 above and below its
/// 38 pt heading; a section's heading 30 high and 17 above its group, the group 17 × 14 in.
#[test]
fn a_narrow_settings_list_and_its_groups_take_the_study_s_look() {
    let library = TestLibrary::new();
    let mut rt = settings(&library, false, (390.0, 844.0), 2.0);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    let r = Theme::Day;
    let (paper, ink) = r.colors();
    let glass = flat_glass(r);
    // The 38 pt heading is centred on the 44 pt button: the button sets the row.
    let (header, title, back) = (
        rect(&rt, "settings-header"),
        rect(&rt, "settings-title"),
        rect(&rt, "settings-back"),
    );
    assert_eq!(
        (back[1] - header[1], title[3], bottom(header) - bottom(back)),
        (22.0, 38.0, 22.0),
        "the narrow header's room"
    );
    assert_eq!(title[0] - right(back), 12.0, "the narrow header's gap");
    let label = rect(&rt, "section-acknowledgements-label");
    assert!(
        (label[2] - ACK_NARROW).abs() <= 0.5,
        "the list's label is {} wide",
        label[2]
    );
    let list = rect(&rt, "settings-list-glass");
    let (first, second) = (rect(&rt, "section-reader-theme"), rect(&rt, "section-ai"));
    assert_eq!(
        (first[0] - list[0], first[3], bottom(second) - bottom(first)),
        (15.0, 60.0, 60.0),
        "the list's rows, 60 apart with the hairline inside"
    );
    // The list's glass is only drawn: no node of its own between the navigation and its rows.
    let tree = rt.accessibility_json().to_string();
    assert!(
        !tree.contains("settings-list-glass"),
        "the list's glass is a node to a screen reader"
    );
    let divider = rect(&rt, "divider-ai");
    assert_eq!(
        (divider[1], divider[3], second[1]),
        (bottom(first), 1.0, bottom(divider)),
        "the hairline"
    );
    let shot = capture(&mut rt, "settings-screen");
    let inside = pixel(&shot, 2.0, (list[0] + 6.0, first[1] + 30.0));
    assert!(near(inside, glass, 3), "the list {inside:?} isn't flat glass");
    let corner = pixel(&shot, 2.0, (list[0] + 2.0, list[1] + 2.0));
    assert!(near(corner, paper, 3), "the list's corner {corner:?} isn't round");
    let line = pixel(&shot, 2.0, (first[0] + 60.0, divider[1] + 0.5));
    assert!(toward(line, glass, ink) > 0.08, "no hairline: {line:?}");
    // The chevron: quiet, in the last 20 pt of the row.
    let chevron =
        crate::paper_and_glass::strongest(&shot, 2.0, [right(first) - 20.0, first[1] + 20.0, 18.0, 20.0], glass);
    assert!(
        contrast(chevron, glass) > 2.0 && contrast(chevron, glass) < contrast(ink, glass) * 0.8,
        "no quiet chevron: {chevron:?}"
    );

    let at = centre_of(&rt, "section-ai");
    tap(&mut rt, at);
    run_out(&mut rt);
    let (heading, group) = (rect(&rt, "section-heading"), rect(&rt, "openai-glass"));
    assert_eq!(
        (heading[3], group[1] - bottom(heading)),
        (30.0, 17.0),
        "the narrow heading"
    );
    let group_heading = rect(&rt, "openai-heading");
    assert_eq!(
        (group_heading[0] - group[0], group_heading[1] - group[1]),
        (14.0, 17.0),
        "the narrow group's padding"
    );
    let save = rect(&rt, "openai-key-save");
    assert_eq!(
        rect(&rt, "openai-key-save-label")[0] - save[0],
        11.0,
        "a narrow pill's padding"
    );
}
