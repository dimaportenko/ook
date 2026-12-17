//! The book's chrome, the ToC, Aa and the shared reading controls (slice 13, #324; #318 §5–§7),
//! drawn with the role table and the glass helper. Geometry is read from the elements laid out,
//! looks from the pixels the headless runtime draws (Rune's CPU painter, which blurs the backdrop
//! as the GPU does): small regions, never a whole screen. The GPU's own glass is a by-hand check.

use ook_core::{Choice, Theme};
use ook_ui::Services;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

use crate::paper_and_glass::{contrast, strongest};
use crate::theme::{capture, pixel};

type Rt = Runtime<ook_ui::State>;
type Shot = (usize, Vec<u8>);

/// Frames for press feedback and the popovers' fades to land.
fn rest(rt: &mut Rt) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
    rest(rt);
}

fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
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

/// pg1661's "The Red-Headed League" in a Mac window of `size` at `scale`, settled.
fn league_at(size: (f32, f32), scale: f32) -> Rt {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::services()
        },
        size,
        scale,
    );
    settle(&mut rt);
    rt
}

/// [`league_at`] 2×.
fn league(size: (f32, f32)) -> Rt {
    league_at(size, 2.0)
}

/// The six controls' capsules (#318 §6), pickers first.
const CAPSULES: [&str; 6] = [
    "theme-trigger",
    "font-trigger",
    "stepper-font-size-capsule",
    "stepper-line-height-capsule",
    "stepper-margins-capsule",
    "stepper-line-length-capsule",
];
/// The glyph at each capsule's trailing end: the pickers' chevrons, the steppers' +.
const TRAILING: [&str; 6] = [
    "theme-chevron",
    "font-chevron",
    "font-size-up",
    "line-height-up",
    "margins-up",
    "line-length-up",
];

/// The six capsules are 44 pt high with the same leading and trailing edges, within 1 pt, and
/// each trailing glyph's box is centred 22 pt in from the end: the chevrons on the pluses' axis
/// (#318 §6). The steppers' ends are 44 pt targets. Returns the capsules' width.
fn assert_controls_line_up(rt: &Rt, place: &str) -> f32 {
    let [x0, _, w0, _] = rect(rt, CAPSULES[0]);
    let end = x0 + w0;
    for key in CAPSULES {
        let [x, _, w, h] = rect(rt, key);
        assert!(
            (x - x0).abs() <= 1.0 && (x + w - end).abs() <= 1.0 && h == 44.0,
            "{place}: {key} runs {x}..{} ({h} high) against {x0}..{end}",
            x + w
        );
    }
    for picker in ["theme", "font"] {
        let [tx, ..] = rect(rt, &format!("{picker}-trigger"));
        let [vx, ..] = rect(rt, &format!("{picker}-value"));
        assert_eq!(vx - tx, 18.0, "{place}: {picker}'s text inset");
    }
    for glyph in TRAILING {
        let (c, _) = centre(rt, glyph);
        assert!(
            (end - c - 22.0).abs() <= 1.0,
            "{place}: {glyph} is centred {} from the end",
            end - c
        );
    }
    for setting in ["font-size", "line-height", "margins", "line-length"] {
        for end in ["down", "up"] {
            let [.., w, h] = rect(rt, &format!("{setting}-{end}"));
            assert_eq!((w, h), (44.0, 44.0), "{place}: {setting}-{end}'s target");
        }
    }
    w0
}

/// How far `p` is from `from` toward `to` (0 to 1), channel-wise.
fn coverage(p: [u8; 3], from: [u8; 3], to: [u8; 3]) -> f32 {
    let (mut num, mut den) = (0.0, 0.0);
    for c in 0..3 {
        let d = to[c] as f32 - from[c] as f32;
        num += (p[c] as f32 - from[c] as f32) * d;
        den += d * d;
    }
    (num / den).clamp(0.0, 1.0)
}

/// The x of the accent's centroid in `[x, y, w, h]` of `shot` (points, at 2×): where a glyph in
/// the accent is drawn, from its pixels, against the background at its box's left edge.
fn accent_centre(shot: &Shot, [x, y, w, h]: [f32; 4], accent: [u8; 3]) -> f32 {
    let back = pixel(shot, 2.0, (x + 1.0, y + h * 0.5));
    let (mut sum, mut weight) = (0.0, 0.0);
    for py in (y * 2.0) as usize..((y + h) * 2.0) as usize {
        for px in (x * 2.0) as usize..((x + w) * 2.0) as usize {
            let p = pixel(shot, 1.0, (px as f32, py as f32));
            let t = coverage(p, back, accent);
            if t > 0.3 {
                sum += t * (px as f32 + 0.5) / 2.0;
                weight += t;
            }
        }
    }
    assert!(weight > 4.0, "no accent glyph drawn in {:?}", [x, y, w, h]);
    sum / weight
}

/// The shared controls (#318 §6) in the Aa panel and in Settings' Reader theme: the six capsules'
/// edges line up and their trailing glyphs sit on one axis 22 pt in, measured from the elements
/// and, in Aa, from the drawn chevron and plus. Aa's column is 148 pt in a 300 pt panel; Settings'
/// is 45 % of the row, within 150–218. The whole picker pill opens its listbox: a tap on its text
/// and a click on its chevron each open exactly one, and the chevron is no element of its own to a
/// screen reader (one combobox named Theme).
#[test]
fn shared_controls_line_up_and_the_whole_pill_opens_one_listbox() {
    let mut rt = league((800.0, 600.0));
    let aa = centre(&rt, "chrome-settings");
    click(&mut rt, aa);
    assert_eq!(rect(&rt, "reading-settings-glass")[2], 300.0, "Aa's width");
    assert_eq!(assert_controls_line_up(&rt, "Aa"), 148.0, "Aa's column");
    let shot = capture(&mut rt, "book");
    let accent = Theme::Day.accent();
    let [x, y, w, h] = rect(&rt, "theme-trigger");
    let chevron = accent_centre(&shot, [x + w - 44.0, y, 44.0, h], accent);
    let [x, y, w, h] = rect(&rt, "stepper-font-size-capsule");
    let plus = accent_centre(&shot, [x + w - 44.0, y, 44.0, h], accent);
    assert!(
        (chevron - plus).abs() <= 1.0 && (x + w - plus - 22.0).abs() <= 1.0,
        "the chevron is drawn at x {chevron}, the plus at {plus}, the end at {}",
        x + w
    );

    // Washed: each capsule is darker than the glass just before it.
    for capsule in ["theme-trigger", "stepper-font-size-capsule"] {
        let [x, y, _, h] = rect(&rt, capsule);
        let sum = |p: [u8; 3]| p.iter().map(|&c| c as u32).sum::<u32>();
        let (inside, outside) = (
            pixel(&shot, 2.0, (x + 6.0, y + h * 0.5)),
            pixel(&shot, 2.0, (x - 5.0, y + h * 0.5)),
        );
        assert!(
            sum(inside) + 9 < sum(outside),
            "{capsule}: {inside:?} isn't washed against {outside:?}"
        );
    }

    let tree = rt.accessibility_json().to_string();
    assert_eq!(tree.matches(r#""name":"Theme""#).count(), 1, "one Theme element");
    assert!(
        !tree.contains("chevron"),
        "the chevron is an element to a screen reader"
    );
    type Press = fn(&mut Rt, (f32, f32));
    let presses: [(&str, Press, &str); 2] = [
        ("a tap on its text", tap, "theme-value"),
        ("a click on its chevron", click, "theme-chevron"),
    ];
    for (how, press, at) in presses {
        let at = centre(&rt, at);
        press(&mut rt, at);
        let options = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("theme-option-")))
            .count();
        assert_eq!(options, 3, "{how}: one listbox of three");
        // The current option (Day) is tinted, the others aren't (#318 §6).
        let list = capture(&mut rt, "theme-content");
        let [lx, ly, ..] = rect(&rt, "theme-content");
        let fill = |rt: &Rt, option: &str| {
            let [x, y, _, h] = rect(rt, option);
            pixel(&list, 2.0, (x - lx + 4.0, y - ly + h * 0.5))
        };
        let (day, night) = (fill(&rt, "theme-option-day"), fill(&rt, "theme-option-night"));
        let tint = Theme::Day.accent();
        assert!(
            coverage(day, night, tint) > 0.05,
            "{how}: the current option {day:?} isn't tinted apart from {night:?}"
        );
        assert!(
            rt.presented("reading-settings-glass").is_some(),
            "{how} closed the panel"
        );
        assert_eq!(
            rect(&rt, "theme-content")[2],
            rect(&rt, "theme-trigger")[2],
            "{how}: the listbox isn't its pill's width"
        );
        key(&mut rt, Key::Escape);
        assert!(rt.presented("theme-option-day").is_none(), "{how}: Escape left it open");
    }

    // By the keyboard: Down opens the listbox on the current option (AppKit's pop-up), Down again
    // moves to Sepia. Its row shows the focus ring (the accent, inside its edge), and Day, the
    // current option, keeps its tint: focus and the current option look apart (#318 §6).
    rt.focus_by_role_in("panel-list", "combobox", "Theme");
    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("theme-option-day"), "Down opens on Day");
    key(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("theme-option-sepia"), "Down's focus");
    let list = capture(&mut rt, "theme-content");
    let [lx, ly, ..] = rect(&rt, "theme-content");
    let at = |rt: &Rt, option: &str, dx: f32| {
        let [x, y, _, h] = rect(rt, option);
        pixel(&list, 2.0, (x - lx + dx, y - ly + h * 0.5))
    };
    let (night, accent) = (at(&rt, "theme-option-night", 4.0), Theme::Day.accent());
    let ring = at(&rt, "theme-option-sepia", 1.0);
    assert!(
        coverage(ring, night, accent) > 0.5,
        "no ring on the focused option: {ring:?}"
    );
    let day = at(&rt, "theme-option-day", 4.0);
    assert!(
        coverage(day, night, accent) > 0.05,
        "the current option {day:?} lost its tint to the focus"
    );
    assert!(
        coverage(at(&rt, "theme-option-day", 1.0), night, accent) < 0.5,
        "the current option is ringed too"
    );
    key(&mut rt, Key::Escape);

    // Settings' Reader theme, from the library's gear: a wide window's row.
    let library = TestLibrary::new();
    let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let gear = centre(&rt, "library-settings");
    click(&mut rt, gear);
    let width = assert_controls_line_up(&rt, "Settings");
    let row = rect(&rt, "reader-theme")[2];
    assert!(
        (width - (row * 0.45).clamp(150.0, 218.0)).abs() <= 1.0,
        "Settings' column is {width} of a {row} pt row"
    );
    // Its listbox is its pill's width too (a share of the row would resolve against the window).
    let trigger = centre(&rt, "theme-trigger");
    click(&mut rt, trigger);
    assert_eq!(
        rect(&rt, "theme-content")[2],
        rect(&rt, "theme-trigger")[2],
        "Settings' listbox isn't its pill's width"
    );
}

/// The ToC (#318 §5): up to 340 wide, glass with a real blur, rows at least 44 pt with the label
/// 12 pt in and 16 more a level (the cap is `a_deep_tocs_indent_is_capped`). The current entry is
/// set apart from the others, and from a hovered row's wash, by its tint, its weight and its
/// colour, the accent's ink, which holds
/// 4.5:1 on its tint (#318 §2: Day's accent alone is 3.99:1 there); a plain row's ink holds 4.5:1 on
/// the glass over the blurred page, and the chrome's label on its glass: each read from the final
/// composites, in each theme.
#[test]
fn toc_rows_are_44pt_and_indented_and_hold_their_contrast() {
    // At 1×: a thin stroke's strongest pixel is lighter than at 2×, so 1× is the stricter read,
    // and its captures (the page blurred under the ToC) a quarter of the cost.
    let mut rt = league_at((800.0, 600.0), 1.0);
    let toc = centre(&rt, "chrome-toc");
    click(&mut rt, toc);
    let glass = info(&rt, "toc-glass");
    assert_eq!((glass.rect[2], glass.backdrop_blur), (340.0, 20.0), "the ToC's glass");
    let book = rt.state.book().unwrap();
    let current = book.toc_entry().expect("a current entry");
    let depths: Vec<usize> = book.toc().iter().map(|e| e.depth).collect();
    assert!(depths.contains(&1), "the fixture has a second level");
    for (i, depth) in depths.iter().enumerate() {
        let [rx, _, _, rh] = rect(&rt, &format!("toc-{i}"));
        let [lx, ..] = rect(&rt, &format!("toc-{i}-label"));
        assert!(rh >= 44.0, "row {i} is {rh} high");
        assert_eq!(
            lx - rx,
            12.0 + 16.0 * *depth as f32,
            "row {i}'s indent at depth {depth}"
        );
    }
    let plain = if current > 0 { current - 1 } else { current + 1 };
    let weight = |rt: &Rt, i: usize| info(rt, &format!("toc-{i}-label")).text_style.expect("styled").weight;
    assert!(
        weight(&rt, current) > weight(&rt, plain),
        "the current entry's type isn't stronger"
    );
    let colour = |rt: &Rt, i: usize| info(rt, &format!("toc-{i}-label")).text_color;
    assert_ne!(colour(&rt, current), colour(&rt, plain), "the current entry's colour");
    // rune-kit's own surface is cleared: no fill, no border round our glass.
    let kit = info(&rt, "toc-content");
    assert!(
        kit.fill.a == 0.0 && kit.border_color.is_none(),
        "rune-kit's surface shows: {kit:?}"
    );
    // A row under the pointer is washed too, apart from the current one's tint: the current row's
    // fill is darkest, a hovered row's lighter, a plain row's lightest (Day, past the labels' ends).
    let fill_at = |rt: &Rt, shot: &Shot, i: usize| {
        let [x, y, w, h] = rect(rt, &format!("toc-{i}"));
        pixel(shot, 1.0, (x + w - 6.0, y + h * 0.5)).into_iter().min().unwrap()
    };
    let shot = capture(&mut rt, "book");
    let (marked, unhovered) = (fill_at(&rt, &shot, current), fill_at(&rt, &shot, plain));
    let (px, py) = centre(&rt, &format!("toc-{plain}"));
    rt.pointer_move(px, py);
    rest(&mut rt);
    let shot = capture(&mut rt, "book");
    let hovered = fill_at(&rt, &shot, plain);
    assert!(
        marked + 4 < hovered && hovered + 4 < unhovered,
        "the current row {marked}, a hovered row {hovered}, a plain row {unhovered}"
    );
    // Under the pointer the current row keeps its tint: the wash goes over it.
    let (cx, cy) = centre(&rt, &format!("toc-{current}"));
    rt.pointer_move(cx, cy);
    rest(&mut rt);
    let shot = capture(&mut rt, "book");
    let hovered_current = fill_at(&rt, &shot, current);
    assert!(
        hovered_current <= marked,
        "a hovered current row {hovered_current} lost its tint {marked}"
    );
    rt.pointer_move(1.0, 590.0);
    rest(&mut rt);
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let shot = capture(&mut rt, "book");
        let read = |row: usize| {
            let [x, y, _, h] = rect(&rt, &format!("toc-{row}"));
            let back = pixel(&shot, 1.0, (x + 4.0, y + h * 0.5));
            let ink = strongest(&shot, 1.0, rect(&rt, &format!("toc-{row}-label")), back);
            (back, contrast(ink, back))
        };
        let (tint, text) = read(current);
        let (paper, _) = theme.colors();
        let expected: [u8; 3] = std::array::from_fn(|c| {
            (paper[c] as f32 + (theme.accent()[c] as f32 - paper[c] as f32) * 0.11).round() as u8
        });
        assert!(
            (0..3).all(|c| tint[c].abs_diff(expected[c]) <= 3),
            "{theme:?}: the current row is {tint:?}, not the 11 % accent {expected:?}"
        );
        assert!(text >= 4.5, "{theme:?}: the current entry is {text:.2}:1 on its tint");
        let (_, text) = read(plain);
        assert!(text >= 4.5, "{theme:?}: a plain entry is {text:.2}:1 on the glass");
        let [cx, cy, cw, ch] = rect(&rt, "chrome-close");
        let back = pixel(&shot, 1.0, (cx + cw + 1.5, cy + ch * 0.5));
        let ink = strongest(&shot, 1.0, rect(&rt, "chapter-label"), back);
        let text = contrast(ink, back);
        assert!(text >= 4.5, "{theme:?}: the chrome's label is {text:.2}:1 on its glass");
    }
}

/// Reduce Transparency turned on with the ToC, Aa, or a listbox over Aa open (#318 §2): the blur
/// goes, the glass turns opaque, and nothing moves: the surface and its controls keep their
/// bounds, and the focus stays. Turned off, the glass comes back.
#[test]
fn reduce_transparency_with_the_toc_aa_or_a_listbox_open_goes_opaque_in_place() {
    let mut rt = league((800.0, 600.0));
    let current = rt.state.book().unwrap().toc_entry().expect("a current entry");
    let row = format!("toc-{current}");
    // (what, the button that opens it, its glass, the keys whose bounds stay)
    let surfaces: [(&str, &str, &str, Vec<&str>); 3] = [
        ("the ToC", "chrome-toc", "toc-glass", vec!["toc-glass", &row]),
        (
            "Aa",
            "chrome-settings",
            "reading-settings-glass",
            vec!["reading-settings-glass", "theme-trigger", "font-size-up"],
        ),
        (
            "a listbox",
            "theme-trigger",
            "theme-content",
            vec!["theme-content", "theme-option-sepia"],
        ),
    ];
    for (what, opener, glass, keys) in surfaces {
        let at = centre(&rt, opener);
        click(&mut rt, at);
        let before = info(&rt, glass);
        assert_eq!(before.backdrop_blur, 20.0, "{what}: its glass doesn't blur");
        assert!(before.fill.a < 1.0, "{what}: its glass is opaque: {:?}", before.fill);
        let bounds: Vec<[f32; 4]> = keys.iter().map(|k| rect(&rt, k)).collect();
        let focus = rt.presented_focus_key().map(str::to_owned);
        rt.set_system_reduced_transparency(true);
        settle(&mut rt);
        rest(&mut rt);
        let solid = info(&rt, glass);
        assert_eq!(solid.backdrop_blur, 0.0, "{what}: it still blurs");
        assert_eq!(solid.fill.a, 1.0, "{what}: the fill isn't opaque: {:?}", solid.fill);
        let moved: Vec<[f32; 4]> = keys.iter().map(|k| rect(&rt, k)).collect();
        assert_eq!(moved, bounds, "{what}: the bounds moved");
        assert_eq!(
            rt.presented_focus_key().map(str::to_owned),
            focus,
            "{what}: the focus moved"
        );
        rt.set_system_reduced_transparency(false);
        settle(&mut rt);
        rest(&mut rt);
        assert_eq!(
            info(&rt, glass).backdrop_blur,
            20.0,
            "{what}: the glass didn't come back"
        );
        if what == "the ToC" {
            key(&mut rt, Key::Escape);
        }
    }
}

/// The ToC's, Aa's and a listbox's glass blurs the page on every frame it's drawn, from the press
/// that opens it (#333): nothing that holds it is ever below full opacity, fading or not. Such an
/// ancestor draws the glass into a layer of its own, and a backdrop blur inside one samples only
/// that layer (Rune's Backdrop Root), so the glass would show its thin fill over a sharp page, as
/// the delete dialog did for its whole fade (`paper_and_glass::only_the_dialog_panel_fades_…`).
/// The glass's own opacity may fade: that fades its blur with it. (rune-kit's popover lands
/// entrances inside it at once today, so nothing in it fades in.)
#[test]
fn nothing_holding_the_toc_aa_or_a_listbox_glass_fades() {
    let mut rt = league((800.0, 600.0));
    let surfaces = [
        ("the ToC", "chrome-toc", "toc-glass"),
        ("Aa", "chrome-settings", "reading-settings-glass"),
        ("a listbox", "theme-trigger", "theme-content"),
    ];
    for (what, opener, glass) in surfaces {
        let (x, y) = centre(&rt, opener);
        // Pressed without `settle`, so the frames after it play as a window's would.
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        let mut drawn = 0;
        for frame in 0..60 {
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let Some(surface) = elements.iter().find(|e| e.key.as_deref() == Some(glass)) else {
                continue;
            };
            drawn += 1;
            assert_eq!(surface.backdrop_blur, 20.0, "{what}, frame {frame}: no blur");
            let within = format!("{}/", surface.path);
            let parent = |e: &&rune::ElementInfo| e.path != surface.path && within.starts_with(&format!("{}/", e.path));
            let faded: Vec<_> = elements
                .iter()
                .filter(parent)
                .filter(|e| e.opacity < 1.0)
                .map(|e| (e.path.clone(), e.opacity))
                .collect();
            assert!(faded.is_empty(), "{what}, frame {frame}: an ancestor fades: {faded:?}");
        }
        assert!(drawn > 0, "{what} didn't open");
        if what == "the ToC" {
            key(&mut rt, Key::Escape);
        }
    }
}

/// The chrome's band takes every press on it (ADR-0005 rule 1, #318 §5), the new geometry's too:
/// on the narrowest iPhone the 3 pt gaps between its buttons, the glass between Close and the
/// label, and the paper beside the group, each above an edge zone or beside one. A tap or a click
/// there turns nothing, opens nothing and closes nothing. Then the folio below (one runtime for
/// both): 13 pt in tabular figures.
#[test]
fn presses_in_the_chrome_s_gaps_turn_and_open_nothing() {
    let mut rt = league((320.0, 568.0));
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    let page = |rt: &Rt| rt.state.book().unwrap().spot();
    let before = page(&rt);
    let [cx, cy, cw, ch] = rect(&rt, "chrome-close");
    let mid = cy + ch * 0.5;
    let [ax, _, aw, _] = rect(&rt, "chrome-settings");
    let [tx, _, tw, _] = rect(&rt, "chrome-toc");
    let edge = 320.0 * 0.2;
    let points = [
        ("the band beside the group", (2.0, mid)),
        ("the glass right of Close", (cx + cw + 1.0, mid)),
        ("the gap after Aa", (ax + aw + 1.5, mid)),
        ("the gap after the ToC button", (tx + tw + 1.5, mid)),
    ];
    assert!(
        points[0].1.0 < edge && points[3].1.0 > 320.0 - edge,
        "over the edge zones"
    );
    type Press = fn(&mut Rt, (f32, f32));
    for (how, press) in [("a tap", tap as Press), ("a click", click)] {
        for (what, at) in points {
            press(&mut rt, at);
            let s = &rt.state;
            assert_eq!(page(&rt), before, "{how} on {what} turned the page");
            assert!(
                rt.presented("toc-glass").is_none() && rt.presented("reading-settings-glass").is_none(),
                "{how} on {what} opened a surface"
            );
            assert!(s.book().is_some(), "{how} on {what} closed the book");
        }
    }

    // The folio (#318 §5) is 13 pt, in tabular figures: "2 of N" is as wide as "1 of N".
    let first = info(&rt, "page-label");
    assert_eq!(first.text_style.expect("styled").size, 13.0, "the folio's size");
    key(&mut rt, Key::Right);
    let second = info(&rt, "page-label");
    assert_ne!(first.text, second.text, "no turn");
    assert_eq!(
        first.text_size.map(|s| s[0]),
        second.text_size.map(|s| s[0]),
        "{:?} and {:?} differ in width",
        first.text,
        second.text
    );
}

/// The four chrome buttons, leading to trailing.
const CHROME_BUTTONS: [&str; 4] = ["chrome-close", "chrome-settings", "chrome-toc", "chrome-ask-ai"];

/// Every chrome control sits inside the group's rounded rect, in from its rim by the study's
/// inset on all four sides (#339): the `header`'s 5 pt of padding inside the glass's 1 pt border,
/// so 6 pt, and the group is 56 pt tall, in a short window too (the study's 1 pt padding there would
/// leave the focus ring's 3 pt gap and 2 pt stroke past the glass). Close and the last button are
/// that far in from the round ends, which are concentric with them: the group's corner point,
/// 6 pt in each way, is outside its round end, so it reads paper. The page starts right below the band, and the band is 12 pt taller
/// than the 44 pt it was (6 pt each side).
#[test]
fn chrome_controls_sit_in_from_the_group_s_rim_by_the_study_s_inset() {
    let inset = 6.0;
    for size in [(1280.0, 800.0), (390.0, 844.0), (844.0, 390.0)] {
        let mut rt = league_at(size, 1.0);
        let [gx, gy, gw, gh] = rect(&rt, "chrome-group");
        assert_eq!(gh, 44.0 + 2.0 * inset, "{size:?}: the group's height");
        let shot = capture(&mut rt, "book");
        let paper = Theme::Day.colors().0;
        for (x, y) in [(gx + 6.0, gy + 6.0), (gx + gw - 7.0, gy + gh - 7.0)] {
            let p = pixel(&shot, 1.0, (x, y));
            assert!(
                (0..3).all(|c| p[c] <= paper[c] + 1),
                "{size:?}: the group's corner point ({x}, {y}) is {p:?}, not paper: its ends aren't round"
            );
        }
        for key in CHROME_BUTTONS {
            let [x, y, w, h] = rect(&rt, key);
            let (lead, above, trail, below) = (x - gx, y - gy, gx + gw - (x + w), gy + gh - (y + h));
            assert!(
                [lead, above, trail, below].iter().all(|d| *d >= inset - 0.05),
                "{size:?}: {key} is in {lead} / {above} / {trail} / {below} from the rim, not {inset}"
            );
            assert_eq!((w, h), (44.0, 44.0), "{size:?}: {key}'s target");
        }
        // Concentric with the round ends: Close and Ask AI are exactly the inset in from them.
        let [cx, cy, ..] = rect(&rt, "chrome-close");
        let [ax, _, aw, _] = rect(&rt, "chrome-ask-ai");
        let ends = (cx - gx, cy - gy, gx + gw - (ax + aw));
        assert!(
            [ends.0, ends.1, ends.2].iter().all(|d| (d - inset).abs() <= 0.05),
            "{size:?}: {ends:?}"
        );
        // The page starts below the band, and the page's first text line keeps its own 24 pt top
        // gutter below that (`typeset::PAGE_GUTTER`): the band's height is the group's.
        let [_, by, _, bh] = rect(&rt, "chrome");
        assert_eq!(bh, gh, "{size:?}: the band is the group's height");
        let page = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix("page-")
                        .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
                })
            })
            .expect("the page");
        let py = page.rect[1];
        assert_eq!(py, by + bh, "{size:?}: the page starts at the band's bottom");
    }
}

/// Ask AI is an icon button like Aa and the ToC's (#339): 44 pt, no words, and no accent anywhere
/// in its area at rest, in each theme: the group's glass, the ink's glyph and a wash, never the
/// 10 % accent tint or the accent's ink it had. Named "Ask AI" still.
#[test]
fn ask_ai_is_an_icon_with_no_accent() {
    let mut rt = league_at((800.0, 600.0), 1.0);
    assert!(
        rt.presented("chrome-ask-ai-words").is_none(),
        "Ask AI still draws its words"
    );
    assert!(
        !rt.elements().iter().any(|e| e.text.as_deref() == Some("Ask AI")),
        "Ask AI is still a text"
    );
    assert_eq!(info(&rt, "chrome-ask-ai").accessible_name.as_deref(), Some("Ask AI"));
    for theme in Theme::ALL {
        testing::choose_theme(&mut rt, theme);
        rest(&mut rt);
        let shot = capture(&mut rt, "book");
        let [x, y, w, h] = rect(&rt, "chrome-ask-ai");
        // How far a colour leans to the accent's: its red over its blue. The inks, the glass and
        // the paper are near neutral (Sepia's brown ink is the most, 37); the accents lean 102–129.
        let lean = |p: [u8; 3]| p[0] as i32 - p[2] as i32;
        let accent = theme.accent();
        let limit = lean(accent) / 2;
        let mut most = i32::MIN;
        for py in y as usize..(y + h) as usize {
            for px in x as usize..(x + w) as usize {
                most = most.max(lean(pixel(&shot, 1.0, (px as f32, py as f32))));
            }
        }
        assert!(
            most < limit,
            "{theme:?}: Ask AI draws a colour leaning {most} to the accent, over {limit}"
        );
    }
}

/// Where the first pixel of `tint` (within 3 per channel) is along the row at `y`, from `from` to
/// `to` (points, at 1×), and the last: the left and right ends of a row's tint.
fn tint_span(shot: &Shot, y: f32, (from, to): (f32, f32), tint: [u8; 3]) -> (f32, f32) {
    let near = |x: f32| {
        let p = pixel(shot, 1.0, (x, y));
        (0..3).all(|c| p[c].abs_diff(tint[c]) <= 3)
    };
    let xs: Vec<f32> = (from as usize..to as usize)
        .map(|x| x as f32)
        .filter(|&x| near(x))
        .collect();
    (*xs.first().expect("a tint"), xs.last().copied().unwrap() + 1.0)
}

/// The 11 % accent over paper in `theme`: the ToC's current row, opaque.
fn current_tint(theme: Theme) -> [u8; 3] {
    let (paper, _) = theme.colors();
    std::array::from_fn(|c| (paper[c] as f32 + (theme.accent()[c] as f32 - paper[c] as f32) * 0.11).round() as u8)
}

/// The ToC's rows sit in from the glass's rim (#339): the current row's tint, drawn, starts and
/// ends 12 pt in from the rim's leading and trailing sides, every row's text is 24 pt in (12 and
/// its own 12 pt lead and trail), the first row is 12 below the top and the last 12 above the
/// bottom (the list scrolled to its end), at 1280 and 390 pt. Every row has 12 pt above and
/// below its text, so a wrapped entry's lines have as much round them as a single line's: the
/// rows are 44 pt for one line.
#[test]
fn toc_rows_sit_in_from_the_glass_rim_with_even_room_round_their_text() {
    for size in [(1280.0, 800.0), (390.0, 844.0)] {
        let mut rt = league_at(size, 1.0);
        let toc = centre(&rt, "chrome-toc");
        click(&mut rt, toc);
        let [gx, gy, gw, gh] = rect(&rt, "toc-glass");
        let current = rt.state.book().unwrap().toc_entry().expect("a current entry");
        let rows = rt.state.book().unwrap().toc().len();
        let shot = capture(&mut rt, "book");
        let [_, y, _, h] = rect(&rt, &format!("toc-{current}"));
        let (left, right) = tint_span(&shot, y + h * 0.5, (gx + 1.0, gx + gw - 1.0), current_tint(Theme::Day));
        assert_eq!(
            (left - gx, gx + gw - right),
            (12.0, 12.0),
            "{size:?}: the current row's tint"
        );
        let mut wrapped = false;
        for i in 0..rows {
            let [rx, ry, rw, rh] = rect(&rt, &format!("toc-{i}"));
            let [lx, ly, lw, lh] = rect(&rt, &format!("toc-{i}-label"));
            assert!(
                lx - gx >= 24.0 && gx + gw - (lx + lw) >= 24.0 - 12.0 && rx - gx >= 12.0 && gx + gw - (rx + rw) >= 12.0,
                "{size:?}: row {i} is too close to the rim"
            );
            assert!(
                ly - ry >= 12.0 && ry + rh - (ly + lh) >= 12.0,
                "{size:?}: row {i} has {} above and {} below its text",
                ly - ry,
                ry + rh - (ly + lh)
            );
            wrapped |= lh > 30.0;
            if i + 1 < rows {
                let next = rect(&rt, &format!("toc-{}", i + 1));
                assert_eq!(next[1] - (ry + rh), 2.0, "{size:?}: the gap after row {i}");
            }
        }
        assert!(
            size.0 > 400.0 || wrapped,
            "a narrow ToC wraps an entry, so the rhythm is read on one"
        );
        let first = rect(&rt, "toc-0");
        assert!(
            first[1] - gy >= 12.0,
            "{size:?}: the first row is {} from the top",
            first[1] - gy
        );
        // Down moves the focus along the rows and scrolls each into view, to the last.
        for _ in 0..rows {
            key(&mut rt, Key::Down);
        }
        let last = rect(&rt, &format!("toc-{}", rows - 1));
        assert!(
            gy + gh - (last[1] + last[3]) >= 12.0,
            "{size:?}: the last row is {} from the bottom",
            gy + gh - (last[1] + last[3])
        );
    }
}

/// Aa's controls sit in from the glass's rim by the study's `dialog` padding, 24 pt (18 in a
/// window under 700 pt), on every side (the list scrolled to its end), at 1280 and 390 pt; a
/// listbox's current option's tint sits 8 pt in, and its text on the picker's own 18 (#339).
#[test]
fn aa_and_the_listboxes_sit_in_from_the_glass_rim() {
    for (size, pad) in [((1280.0, 800.0), 24.0), ((390.0, 844.0), 18.0)] {
        let mut rt = league_at(size, 1.0);
        let aa = centre(&rt, "chrome-settings");
        click(&mut rt, aa);
        let [gx, gy, gw, gh] = rect(&rt, "reading-settings-glass");
        for key in CAPSULES.into_iter().chain(["theme-value"]) {
            let [x, _, w, _] = rect(&rt, key);
            assert!(
                gx + gw - (x + w) >= pad,
                "{size:?}: {key} is {} from the trailing rim",
                gx + gw - (x + w)
            );
        }
        let [lx, ly, ..] = rect(&rt, "panel-theme");
        assert_eq!((lx - gx, ly - gy), (pad, pad), "{size:?}: the first row's corner");
        let last = rect(&rt, CAPSULES[5]);
        assert!(
            gy + gh - (last[1] + last[3]) >= pad,
            "{size:?}: the last row is too close to the bottom"
        );
        // The Theme listbox.
        let trigger = centre(&rt, "theme-trigger");
        click(&mut rt, trigger);
        let shot = capture(&mut rt, "book");
        let box_rect = rect(&rt, "theme-content");
        let current = rt.state.settings().theme;
        // The current option's text is on the picker's own, 18 pt in.
        let [vx, ..] = rect(&rt, "theme-value");
        let [ox, ..] = rect(&rt, &format!("option-label-{}", current.label()));
        assert_eq!(ox, vx, "{size:?}: the option's text is off the picker's own");
        let [_, ry, _, rh] = rect(&rt, &format!("theme-option-{}", current.slug()));
        let (left, right) = tint_span(
            &shot,
            ry + rh * 0.5,
            (box_rect[0] + 1.0, box_rect[0] + box_rect[2] - 1.0),
            current_tint(current),
        );
        assert_eq!(
            (left - box_rect[0], box_rect[0] + box_rect[2] - right),
            (8.0, 8.0),
            "{size:?}: the current option's tint"
        );
    }
}

/// In a short window the ToC and Aa scroll, and the scrolling list's viewport is the glass less its
/// padding on every side (#339): 12 for the ToC, 24 for Aa (18 at 700 pt or less), so the last row,
/// scrolled to the end, is that far from the glass's bottom. (Rune keeps a headless wheel from
/// scrolling a popover's list, so the viewport's rect is what's read.)
#[test]
fn a_scrolling_toc_or_aa_list_is_the_glass_less_its_padding_in_a_short_window() {
    for (size, pad) in [((800.0, 420.0), 24.0), ((700.0, 420.0), 18.0), ((390.0, 420.0), 18.0)] {
        let mut rt = league_at(size, 1.0);
        let toc = centre(&rt, "chrome-toc");
        click(&mut rt, toc);
        let inside = |rt: &Rt, glass: &str, pad: f32, what: &str| {
            let [gx, gy, gw, gh] = rect(rt, glass);
            let [sx, sy, sw, sh] = rect(rt, "scroll");
            assert!(
                sh < gh,
                "{size:?}: {what}'s list should be scrolling in a window this short"
            );
            assert_eq!(
                (sx - gx, sy - gy, gx + gw - (sx + sw), gy + gh - (sy + sh)),
                (pad, pad, pad, pad),
                "{size:?}: {what}'s list in its glass"
            );
        };
        inside(&rt, "toc-glass", 12.0, "the ToC");
        key(&mut rt, Key::Escape);
        let aa = centre(&rt, "chrome-settings");
        click(&mut rt, aa);
        inside(&rt, "reading-settings-glass", pad, "Aa");
    }
}
