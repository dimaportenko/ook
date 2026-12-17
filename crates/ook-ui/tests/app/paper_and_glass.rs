//! Paper and glass (slice 13, #318, #322): the delete confirmation drawn with the role table and
//! the glass helper. Looks are read from the pixels the headless runtime draws (Rune's CPU
//! painter, which blurs the backdrop as the GPU does): small regions, never a whole screen. The
//! GPU's own glass is a by-hand check (a real window, the simulator, the device).

use ook_core::Theme;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

use crate::theme::{capture, pixel};

type Rt = Runtime<ook_ui::State>;
type Shot = (usize, Vec<u8>);
type Press = fn(&mut Rt, (f32, f32));
/// A window's size and scale.
type Display = ((f32, f32), f32);

const MAC: (f32, f32) = (800.0, 600.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// Frames for rune-kit's press feedback and the dialog's own transitions to land.
fn rest(rt: &mut Rt) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    rest(rt);
}

fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
    rest(rt);
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
    rest(rt);
}

fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn centre(rt: &Rt, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w * 0.5, y + h * 0.5)
}

fn info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The dialog's panel (rune-kit's headless dialog keys it `<key>-dialog`).
const PANEL: &str = "delete-dialog-dialog";

/// A library of `n` books, each with a cover of one `colour` (none: the placeholder), the
/// newest first.
fn library(n: usize, colour: Option<&str>) -> (TestLibrary, Vec<i64>) {
    let library = TestLibrary::new();
    let svg = colour.map(crate::library::solid_svg);
    let ids = (0..n)
        .map(|i| {
            library.set_now(100 + i as i64);
            let cover = svg.as_deref().map(|bytes| ("cover.svg", "image/svg+xml", bytes));
            let title = format!("Book {i}");
            library.seed(
                &format!("book{i}"),
                &crate::library::epub_with_cover(&title, "A. Writer", cover),
            )
        })
        .collect::<Vec<i64>>();
    // Newest first, as the grid lists them: `ids[0]` is the first cover (#323: with four columns
    // in an 800 pt window the oldest of ten is off the screen).
    (library, ids.into_iter().rev().collect())
}

fn runtime(library: &TestLibrary, (size, scale): Display) -> Rt {
    let mut rt = testing::headless(library.services(), size, scale);
    if size == PHONE {
        rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
        rt.set_titlebar_inset(0.0);
    }
    settle(&mut rt);
    rt
}

/// Edit, then the delete button of book `id`, each by `press`: the dialog opens.
fn open_dialog(rt: &mut Rt, press: Press, id: i64) {
    let edit = centre(rt, "edit-toggle");
    press(rt, edit);
    let badge = centre(rt, &format!("delete-{id}"));
    press(rt, badge);
    assert!(rt.presented("delete-cancel").is_some(), "the dialog didn't open");
}

/// A channel-wise lerp's parameter: how far `p` is from `from` toward `to` (0 to 1).
fn coverage(p: [u8; 3], from: [u8; 3], to: [u8; 3]) -> f32 {
    let (mut num, mut den) = (0.0, 0.0);
    for c in 0..3 {
        let d = to[c] as f32 - from[c] as f32;
        num += (p[c] as f32 - from[c] as f32) * d;
        den += d * d;
    }
    (num / den).clamp(0.0, 1.0)
}

/// The ring along a ray from the pill's edge at `edge` (points) in direction `dir`: its width and
/// its gap from the edge, both in device pixels, from the accent's coverage of each sample
/// (`rgb` the ring's colour, the background read 8 pt out).
fn ring_along(shot: &Shot, scale: f32, edge: (f32, f32), dir: (f32, f32), rgb: [u8; 3]) -> (f32, f32) {
    let at = |d: f32| pixel(shot, scale, (edge.0 + dir.0 * d, edge.1 + dir.1 * d));
    let back = at(8.0);
    let step = 0.25 / scale;
    let (mut width, mut moment) = (0.0, 0.0);
    // From a device pixel out, past the pill's own antialiased edge, to 7 pt.
    let mut d = 1.0 / scale;
    while d < 7.0 {
        let t = coverage(at(d), back, rgb);
        width += t * step * scale;
        moment += t * d * scale * step * scale;
        d += step;
    }
    let middle = moment / width;
    (width, middle - width * 0.5)
}

/// Asserts the ring round Cancel in `shot` is 2 pt of `theme`'s accent with a 3 pt gap, within a
/// device pixel, along the pill's straight top edge and at its round end (#318 §3, §4).
fn assert_cancel_ring(rt: &Rt, shot: &Shot, scale: f32, theme: Theme, case: &str) {
    let [x, y, w, h] = rect(rt, "delete-cancel");
    let r = h * 0.5;
    let diagonal = std::f32::consts::FRAC_1_SQRT_2;
    let rays = [
        ("the top edge", (x + w * 0.5, y), (0.0, -1.0)),
        (
            "the round end",
            (x + r - r * diagonal, y + h - r + r * diagonal),
            (-diagonal, diagonal),
        ),
    ];
    for (side, edge, dir) in rays {
        let (width, gap) = ring_along(shot, scale, edge, dir, theme.accent());
        assert!(
            (width - 2.0 * scale).abs() <= 1.0 && (gap - 3.0 * scale).abs() <= 1.0,
            "{case}, {side}: the ring is {width:.2} px wide with a {gap:.2} px gap at {scale}×"
        );
    }
}

/// The ring round Cancel shows as the dialog opens from a tap on the phone, at 3×
/// (`focus_ring_always`: a touch focuses with no ring of its own). After a click on the Mac, in
/// every theme, it's checked in [`delete_dialog_holds_contrast_over_a_light_cover`].
#[test]
fn delete_ring_is_2pt_with_a_3pt_gap_after_a_tap() {
    let (library, ids) = library(2, None);
    let mut rt = runtime(&library, (PHONE, 3.0));
    open_dialog(&mut rt, tap, ids[0]);
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"));
    let shot = capture(&mut rt, "library");
    assert_cancel_ring(&rt, &shot, 3.0, Theme::Day, "a tap");
}

/// WCAG's relative luminance of an sRGB colour, from a table of the 256 channel values (a debug
/// build's `powf` per pixel is most of a region scan's time).
fn luminance([r, g, b]: [u8; 3]) -> f32 {
    static LINEAR: std::sync::LazyLock<[f32; 256]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|v| rune::color::srgb_decode(v as f32 / 255.0)));
    0.2126 * LINEAR[r as usize] + 0.7152 * LINEAR[g as usize] + 0.0722 * LINEAR[b as usize]
}

/// WCAG's contrast ratio of two sRGB colours.
pub(crate) fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The pixel in `[x, y, w, h]` (points) that contrasts most with `against`.
pub(crate) fn strongest(shot: &Shot, scale: f32, [x, y, w, h]: [f32; 4], against: [u8; 3]) -> [u8; 3] {
    let (width, rgba) = shot;
    let (mut best, mut most) = (against, 1.0);
    for py in (y * scale) as usize..((y + h) * scale) as usize {
        for px in (x * scale) as usize..((x + w) * scale) as usize {
            let i = (py * width + px) * 4;
            let p = [rgba[i], rgba[i + 1], rgba[i + 2]];
            let ratio = contrast(p, against);
            if ratio > most {
                (best, most) = (p, ratio);
            }
        }
    }
    best
}

/// The dialog's final composites hold their contrast over a light cover, a dark one and a
/// saturated mid-tone behind its glass, in each theme (#318 §2, "contrast wins"): its message and
/// each pill's label 4.5:1, each pill's edge 3:1 on the glass beside it, and Cancel's ring 3:1 on
/// the glass. Over the light cover, opened by a click, the ring is also measured: 2 pt with a 3 pt
/// gap ([`assert_cancel_ring`]). One test per cover, to keep each under a second.
#[test]
fn delete_dialog_holds_contrast_over_a_light_cover() {
    assert_contrast_over("#f4f1ea");
}

#[test]
fn delete_dialog_holds_contrast_over_a_dark_cover() {
    assert_contrast_over("#1d2024");
}

#[test]
fn delete_dialog_holds_contrast_over_a_saturated_cover() {
    assert_contrast_over("#2a7fc1");
}

fn assert_contrast_over(colour: &str) {
    // Ten books: two rows of five, the dialog's actions over the second.
    let (library, ids) = library(10, Some(colour));
    let mut rt = runtime(&library, (MAC, 2.0));
    open_dialog(&mut rt, click, ids[0]);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let shot = capture(&mut rt, "library");
        let at = |p: (f32, f32)| pixel(&shot, 2.0, p);
        let case = format!("{theme:?} over {colour}");
        for pill in ["delete-cancel", "delete-confirm"] {
            let [x, y, _, h] = rect(&rt, pill);
            let mid = y + h * 0.5;
            // The pill's own fill, in its padding left of the label.
            let fill = at((x + 6.0, mid));
            let label = rect(&rt, &format!("{pill}-label"));
            let ink = strongest(&shot, 2.0, label, fill);
            let text = contrast(ink, fill);
            assert!(
                text >= 4.5,
                "{case}: {pill}'s label is {text:.2}:1 ({ink:?} on {fill:?})"
            );
            let (edge, glass) = (at((x + 0.5, mid)), at((x - 1.5, mid)));
            let ratio = contrast(edge, glass);
            assert!(
                ratio >= 3.0,
                "{case}: {pill}'s edge is {ratio:.2}:1 on the glass ({edge:?} on {glass:?}, x {x})"
            );
        }
        let [x, y, _, h] = rect(&rt, "delete-cancel");
        let (ring, glass) = (at((x - 4.0, y + h * 0.5)), at((x - 1.5, y + h * 0.5)));
        let focus = contrast(ring, glass);
        assert!(focus >= 3.0, "{case}: the focus ring is {focus:.2}:1 on the glass");
        // The message, on the glass just left of it (in the panel's padding).
        let message = rect(&rt, "delete-message");
        let glass = at((message[0] - 6.0, message[1] + message[3] * 0.5));
        let ink = strongest(&shot, 2.0, message, glass);
        let text = contrast(ink, glass);
        assert!(text >= 4.5, "{case}: the message is {text:.2}:1 ({ink:?} on {glass:?})");
        if colour == "#f4f1ea" {
            assert_cancel_ring(&rt, &shot, 2.0, theme, &format!("{case}, a click"));
        }
    }
}

/// Reduce Transparency turned on with the dialog open (#318 §2), in Day and in Night: the blur
/// goes, the glass turns to opaque paper (no cover shows through its padding), and nothing moves:
/// the panel and both pills keep their bounds, and Cancel keeps focus. Turned off again, the glass
/// comes back.
#[test]
fn reduce_transparency_with_the_dialog_open_goes_opaque_in_place() {
    let keys = [PANEL, "delete-cancel", "delete-confirm"];
    let padding = |rt: &mut Rt| {
        let [x, y, w, _] = rect(rt, PANEL);
        pixel(&capture(rt, "library"), 2.0, (x + w * 0.5, y + 8.0))
    };
    // Covers that differ from each theme's paper: dark under Day, light under Night.
    for (theme, cover) in [(Theme::Day, "#1d2024"), (Theme::Night, "#f4f1ea")] {
        let (library, ids) = library(10, Some(cover));
        let mut rt = runtime(&library, (MAC, 2.0));
        open_dialog(&mut rt, click, ids[0]);
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let bounds = keys.map(|k| rect(&rt, k));
        let paper = theme.colors().0;
        let near_paper = |p: [u8; 3]| (0..3).all(|c| p[c].abs_diff(paper[c]) <= 2);
        let glass = info(&rt, PANEL);
        assert_eq!(glass.backdrop_blur, 20.0, "{theme:?}: the dialog's glass doesn't blur");
        assert!(glass.fill.a < 1.0, "{theme:?}: the glass is opaque: {:?}", glass.fill);
        assert!(
            !near_paper(padding(&mut rt)),
            "{theme:?}: no cover shows through the glass"
        );

        rt.set_system_reduced_transparency(true);
        settle(&mut rt);
        rest(&mut rt);
        let solid = info(&rt, PANEL);
        assert_eq!(solid.backdrop_blur, 0.0, "{theme:?}: it still blurs");
        assert_eq!(solid.fill.a, 1.0, "{theme:?}: the fill isn't opaque: {:?}", solid.fill);
        let drawn = padding(&mut rt);
        assert!(near_paper(drawn), "{theme:?}: the padding is {drawn:?}, not the paper");
        assert_eq!(keys.map(|k| rect(&rt, k)), bounds, "{theme:?}: the hit bounds moved");
        assert_eq!(
            rt.presented_focus_key(),
            Some("delete-cancel"),
            "{theme:?}: focus moved"
        );

        rt.set_system_reduced_transparency(false);
        settle(&mut rt);
        rest(&mut rt);
        assert_eq!(
            info(&rt, PANEL).backdrop_blur,
            20.0,
            "{theme:?}: the glass didn't come back"
        );
    }
}

/// For each frame from an input to 60 frames later on which the dialog's glass is drawn: the
/// lowest opacity of anything holding it (its ancestors, by element path: rune-kit's dialog
/// layer and whatever might sit between), the glass's own and its backdrop blur. The glass is the
/// dialog's element that blurs (the panel today, whatever wraps it).
fn dialog_frames(rt: &mut Rt, input: impl FnOnce(&mut Rt)) -> Vec<(f32, f32, f32)> {
    input(rt);
    (0..60)
        .filter_map(|_| {
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let panel = elements
                .iter()
                .find(|e| e.path.starts_with("library/delete-dialog-layer/") && e.backdrop_blur > 0.0)?;
            let within = format!("{}/", panel.path);
            let holders = elements
                .iter()
                .filter(|e| e.path != panel.path && within.starts_with(&format!("{}/", e.path)))
                .map(|e| e.opacity)
                .fold(1.0_f32, f32::min);
            Some((holders, panel.opacity, panel.backdrop_blur))
        })
        .collect()
}

fn press_at(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The dialog's glass blurs the covers on every frame it's drawn, its fade in included (#333).
/// Only the panel fades, never what holds it: a fading ancestor draws the panel into a layer of
/// its own, and a backdrop blur inside one samples only that layer (Rune's Backdrop Root), so
/// for the container's default fade (0.3 s and its tail, ~0.7 s) the GPU drew the glass's thin
/// fill over sharp covers. The panel's own fade fades the blur with it. Closing (Escape,
/// Cancel) takes it away whole. Opened by a click and by a tap.
#[test]
fn only_the_dialog_panel_fades_so_its_glass_always_blurs_the_covers() {
    let presses: [(&str, Press); 2] = [("a click", click), ("a tap", tap)];
    for (how, press) in presses {
        let (library, ids) = library(4, Some("#2a7fc1"));
        let mut rt = runtime(&library, (MAC, 2.0));
        let edit = centre(&rt, "edit-toggle");
        press(&mut rt, edit);
        let badge = centre(&rt, &format!("delete-{}", ids[0]));
        // Pressed without `settle`, so the frames after it play as a window's would.
        let opening = dialog_frames(&mut rt, |rt| press_at(rt, badge));
        assert!(!opening.is_empty(), "{how}: the dialog didn't open");
        assert!(
            opening.iter().all(|&(holders, _, blur)| holders == 1.0 && blur == 20.0),
            "{how}: (lowest ancestor opacity, panel opacity, blur) {opening:?}"
        );
        assert!(
            opening.first().is_some_and(|&(_, panel, _)| panel < 1.0),
            "{how}: the panel doesn't fade in: {opening:?}"
        );
        assert_eq!(opening.last().map(|f| f.1), Some(1.0), "{how}: the fade didn't end");

        let closing = dialog_frames(&mut rt, |rt| {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            })
        });
        assert!(closing.is_empty(), "{how}: Escape faded the dialog out: {closing:?}");
        assert!(rt.presented(PANEL).is_none(), "{how}: Escape left the dialog open");

        let badge = centre(&rt, &format!("delete-{}", ids[0]));
        press(&mut rt, badge);
        let cancel = centre(&rt, "delete-cancel");
        let closing = dialog_frames(&mut rt, |rt| press_at(rt, cancel));
        assert!(closing.is_empty(), "{how}: Cancel faded the dialog out: {closing:?}");
        assert!(rt.presented(PANEL).is_none(), "{how}: Cancel left the dialog open");
    }
}

/// Both pills are 44 pt high with fully round, matching ends, in a panel 410 pt wide or 92 % of a
/// narrower window, with 26 pt corners (#318 §4), on the Mac and on the phone's compact width.
#[test]
fn delete_pills_are_44pt_with_matching_round_ends() {
    for display in [(MAC, 2.0), (PHONE, 3.0)] {
        let (library, ids) = library(1, None);
        let mut rt = runtime(&library, display);
        open_dialog(&mut rt, click, ids[0]);
        for pill in ["delete-cancel", "delete-confirm"] {
            let e = info(&rt, pill);
            assert_eq!((e.rect[3], e.radius), (44.0, 22.0), "{pill} at {:?}", display.0);
        }
        let panel = info(&rt, PANEL);
        let width = (display.0.0 * 0.92).min(410.0);
        assert!(
            (panel.rect[2] - width).abs() < 0.5 && panel.radius == 26.0,
            "the panel is {:?} with {} pt corners at {:?}",
            panel.rect,
            panel.radius,
            display.0
        );
    }
}

/// A title long enough to overflow a short window (a phone on its side) scrolls inside the dialog,
/// so all of it can be read, and the actions stay whole on screen (#318 §4).
#[test]
fn a_long_title_keeps_the_actions_in_view() {
    let library = TestLibrary::new();
    let title = "A Very Long Title, Being an Account of Everything ".repeat(12);
    let id = library.seed("long", &crate::library::epub(&title, "A. Writer"));
    let mut rt = testing::headless(library.services(), (844.0, 390.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    open_dialog(&mut rt, tap, id);
    for pill in ["delete-cancel", "delete-confirm"] {
        let [_, y, _, h] = rect(&rt, pill);
        assert!(y >= 0.0 && y + h <= 390.0, "{pill} is at y {y}..{} of 390", y + h);
    }
    let [wx, wy, ww, wh] = rect(&rt, "delete-words");
    let [_, my, _, mh] = rect(&rt, "delete-message");
    assert!(my + mh > wy + wh, "the message fits: nothing to scroll");
    // The rest of the title is reachable: the words scroll under a wheel (or a finger).
    let (x, y) = (wx + ww * 0.5, wy + wh * 0.5);
    rt.pointer_move(x, y);
    rt.wheel_event(rune::WheelEvent::new(0.0, -200.0).at(x, y));
    settle(&mut rt);
    rest(&mut rt);
    let [_, moved, _, _] = rect(&rt, "delete-message");
    assert!(moved < my, "the words didn't scroll: the message stayed at y {my}");
}

/// Return, Escape and a press outside each cancel (#318 §4): the book stays, edit mode stays, and
/// focus goes back to the delete button that opened the dialog, by a click or a tap. (Return
/// presses the focused Cancel: the modal's trap keeps focus on one of the two pills, and a click on
/// its words moves none.)
#[test]
fn return_escape_and_an_outside_press_cancel_back_to_the_trash() {
    let (library, ids) = library(2, None);
    let mut rt = runtime(&library, (MAC, 2.0));
    type Cancel = (&'static str, fn(&mut Rt));
    let cancels: [Cancel; 4] = [
        ("Return", |rt| key(rt, Key::Enter)),
        ("Return after a click on the message", |rt| {
            let message = centre(rt, "delete-message");
            click(rt, message);
            key(rt, Key::Enter);
        }),
        ("Escape", |rt| key(rt, Key::Escape)),
        ("a press outside", |rt| click(rt, (12.0, MAC.1 - 12.0))),
    ];
    let edit = centre(&rt, "edit-toggle");
    click(&mut rt, edit);
    let trash = format!("delete-{}", ids[0]);
    for (how, cancel) in cancels {
        let badge = centre(&rt, &trash);
        click(&mut rt, badge);
        assert!(rt.presented("delete-cancel").is_some(), "{how}: no dialog");
        cancel(&mut rt);
        assert!(rt.presented("delete-cancel").is_none(), "{how} left the dialog open");
        assert_eq!(library.library().list().unwrap().len(), 2, "{how} deleted the book");
        assert!(rt.presented(&trash).is_some(), "{how} left edit mode");
        assert_eq!(rt.presented_focus_key(), Some(trash.as_str()), "{how}: focus");
    }
    // A tap focuses nothing as it opens the dialog, so only the dialog sends focus back.
    let mut rt = runtime(&library, (PHONE, 3.0));
    open_dialog(&mut rt, tap, ids[0]);
    key(&mut rt, Key::Escape);
    assert!(rt.presented("delete-cancel").is_none(), "Escape left the dialog open");
    assert_eq!(rt.presented_focus_key(), Some(trash.as_str()), "after a tap: focus");
}

/// rune-kit's own controls take the same ring (#318 §3, `Kit::from_palette_focus` with the
/// accent): Tab onto Add draws 2 pt of the theme's accent with a 3 pt gap, in each theme.
#[test]
fn kit_controls_take_the_accent_ring_with_a_3pt_gap() {
    let (library, _) = library(1, None);
    let mut rt = runtime(&library, (MAC, 2.0));
    key(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("library-add"));
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let shot = capture(&mut rt, "library");
        let [x, y, w, _] = rect(&rt, "library-add");
        let (width, gap) = ring_along(&shot, 2.0, (x + w * 0.5, y), (0.0, -1.0), theme.accent());
        assert!(
            (width - 4.0).abs() <= 1.0 && (gap - 6.0).abs() <= 1.0,
            "{theme:?}: Add's ring is {width:.2} px wide with a {gap:.2} px gap"
        );
    }
}

/// A cover's soft contact shadow (#323, #318 §4) darkens the paper just under its bottom edge,
/// and not 20 pt further down (Day: the warm brown at 13 % and 29 % over the paper).
#[test]
fn a_cover_casts_a_soft_contact_shadow() {
    let (library, ids) = library(1, None);
    let mut rt = runtime(&library, (MAC, 2.0));
    let shot = capture(&mut rt, "library");
    let [x, y, w, h] = rect(&rt, &format!("cover-{}", ids[0]));
    let at = |dy: f32| pixel(&shot, 2.0, (x + w * 0.5, y + h + dy));
    let (under, away) = (at(2.0), at(20.0));
    let darker = away[0].saturating_sub(under[0]);
    assert!(
        darker >= 6,
        "the paper 2 pt under a cover is {under:?}, the paper {away:?}"
    );
}

/// The ring round a delete button's disc (#323): Tab onto it in edit mode draws 2 pt of the
/// accent with a 3 pt gap from the 30 pt disc (not from the 44 pt target), to its left
/// (the one ray that stays on the cover's tint and clear of the disc's shadow: above and right of
/// the disc the background read 8 pt out is outside the cover, and below it the shadow tints it,
/// which reads the gap 1.3 px short), in each theme. The ring sits inside the
/// cover's clip.
#[test]
fn the_trash_button_s_ring_is_2pt_with_a_3pt_gap_from_its_disc() {
    let (library, ids) = library(1, None);
    let mut rt = runtime(&library, (MAC, 2.0));
    let edit = centre(&rt, "edit-toggle");
    click(&mut rt, edit);
    let trash = format!("delete-{}", ids[0]);
    for _ in 0..8 {
        if rt.presented_focus_key() == Some(trash.as_str()) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(
        rt.presented_focus_key(),
        Some(trash.as_str()),
        "Tab never reached the trash"
    );
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let shot = capture(&mut rt, "library");
        let (cx, cy) = centre(&rt, &trash);
        for (side, dir) in [("the left", (-1.0, 0.0))] {
            let edge = (cx + dir.0 * 15.0, cy + dir.1 * 15.0);
            let (width, gap) = ring_along(&shot, 2.0, edge, dir, theme.accent());
            assert!(
                (width - 4.0).abs() <= 1.0 && (gap - 6.0).abs() <= 1.0,
                "{theme:?}, {side}: the ring is {width:.2} px wide with a {gap:.2} px gap"
            );
        }
    }
}
