//! The popup beside a selection that Speak read (#407): one round button, Stop while the passage is
//! being read, then Play, which reads the same passage again. The reading, and when the popup shows
//! and goes, are `speak.rs`'s; this is where the button sits and how it looks.
//!
//! **Where** ([`place`]): Rune gives the selection's line boxes in window points
//! (`Cx::selection_rects`) and runs the view again when they move, so the popup follows a rotation or
//! a resize. They're read only while there's a popup, so a drag selection costs no view run.
//!
//! **Its presses** never reach the page (ADR-0005 rule 1), and leave the selection as it is
//! (`keeps_text_selection`). It takes no focus, so Space still turns the page after one.

use rune::{Cx, Effect, El, Icon, Transition, icon, row};

use crate::theme::{Backdrop, Layer, glass, roles};
use crate::{State, on_wheel, pills, speak};

const KEY: &str = "speak-popup";
/// The button's side: what a finger needs.
const SIDE: f32 = 44.0;
/// The least room between the button and the selected text.
const GAP: f32 = 8.0;
/// The least room between the button and the page's sides.
const EDGE: f32 = 8.0;
/// On iOS, RuneView gives a touch within 22 pt of a selection handle to the handle, before any button
/// hears it (`hit_test_handle` in Rune's `platform/ios/field_touch.rs`, crate-private, at `6069225`):
/// that, and a point to spare. Re-read it at a Rune bump.
const HANDLE_REACH: f32 = 23.0;
/// How far a handle's dot carries that reach past its line: up from the selection's start, down from
/// its end.
const HANDLE_DOT: f32 = 5.0;
/// On iOS, the room the system's edit menu takes beside the selected text, with a little to spare. A
/// long press on the words that were read opens it again, over the button if that were in the way:
/// it's 44 pt tall and 14 pt off the text (measured in the simulator on iOS 27.2, #407). iOS puts it
/// under a selection in the upper half of the safe area, and over one in the lower half.
const MENU_REACH: f32 = 62.0;
/// How near the middle of the safe area a selection may go either way: half a line.
const MENU_TURNS: f32 = 12.0;

static PLAY: Icon = Icon {
    name: "ook-play",
    view: 16.0,
    body: r#"<path d="M5 3.2V12.8L12.8 8Z" fill="currentColor" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/>"#,
};
static STOP: Icon = Icon {
    name: "ook-stop",
    view: 16.0,
    body: r#"<path d="M4.2 4.2H11.8V11.8H4.2Z" fill="currentColor" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/>"#,
};

/// The popup, if there is one, over the page at `page` (window points).
pub(crate) fn popup(s: &State, cx: &Cx<State>, page: [f32; 4], reduced: bool) -> Option<El> {
    let reading = s.speaking.popup()?;
    let [top, _, bottom, _] = cx.safe_area();
    let middle = (top + cx.window_size().1 - bottom) / 2.0;
    let [x, y] = place(&cx.selection_rects(), page, s.services.ios.then_some(middle))?;
    let theme = s.theme();
    let (glyph, label) = if reading { (&STOP, "Stop") } else { (&PLAY, "Play") };
    // Whole in its first frame while there's no synthesizer yet: making it holds the UI thread for
    // ~0.15 s after that frame (#411), and a fade would leave the popup unseen until then. Rune plays
    // one when the window's own input is in the pick's frame, and the glyph's own if the button's
    // doesn't.
    let appears = if s.speaking.is_unmade() {
        Transition {
            insertion: Effect::IDENTITY,
            ..Transition::opacity()
        }
    } else {
        Transition::opacity()
    };
    let look = glass(
        row().absolute(x, y).size(SIDE, SIDE).radius(SIDE / 2.0).center(),
        theme,
        Layer::Popover,
        Backdrop::Changing,
        reduced,
    );
    Some(
        pills::washed(look, theme)
            .key(KEY)
            .transition(appears)
            .role("button")
            .label(label)
            .on_press(|s: &mut State| speak::toggle(s))
            .keeps_text_selection()
            .trace_name(crate::selection_menu::KEEPS_SELECTION)
            // It floats over the page: a wheel or a trackpad swipe there still turns.
            .on_wheel(on_wheel)
            .child(
                icon(glyph, pills::TOOL_GLYPH)
                    .color(roles(theme).ink)
                    .transition(appears)
                    .a11y_hidden(),
            ),
    )
}

/// The button's top-left for a selection with line `boxes` on the `page`, all in window points:
/// centred over the selection's first line; under its last with no room above; at a side of the page,
/// about halfway down the selection, with no room below either. Within the page's sides, off the
/// bottom gutter (the folio's). On iOS, where `ios` is the middle of the safe area's height, always out
/// of the reach of the selection's handles, and past the edit menu on the side it opens on wherever
/// that fits over or under the text.
/// `None` with nothing selected on this page.
fn place(boxes: &[[f32; 4]], [px, py, pw, ph]: [f32; 4], ios: Option<f32>) -> Option<[f32; 2]> {
    let on_page = |b: &&[f32; 4]| b[0] + b[2] / 2.0 >= px && b[0] + b[2] / 2.0 <= px + pw;
    let (first, last) = (boxes.iter().find(on_page)?, boxes.iter().rev().find(on_page)?);
    let shown = || boxes.iter().filter(on_page);
    let top = shown().map(|b| b[1]).fold(f32::INFINITY, f32::min);
    let bottom = shown().map(|b| b[1] + b[3]).fold(f32::NEG_INFINITY, f32::max);
    // The page's sides, as far as the button goes.
    let (left, right) = (px + EDGE, (px + pw - SIDE - EDGE).max(px + EDGE));

    // The middle of the line that box `at` is in, held within the page's sides.
    let centred = |at: &[f32; 4]| {
        let line = shown().filter(|b| b[1] < at[1] + at[3] / 2.0 && at[1] < b[1] + b[3] / 2.0);
        let (l, r) = line.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), b| {
            (l.min(b[0]), r.max(b[0] + b[2]))
        });
        ((l + r - SIDE) / 2.0).clamp(left, right)
    };
    // How far off a handle's end the button at `x` has to be, up or down. The handles' stems are at the
    // start of the first line and the end of the last.
    let clear = |x: f32, stem: f32| {
        let dx = (x - stem).max(stem - x - SIDE).max(0.0);
        if ios.is_some() {
            (HANDLE_REACH.powi(2) - dx.powi(2)).max(0.0).sqrt()
        } else {
            0.0
        }
    };
    let (start, end) = (first[0], last[0] + last[2]);

    // `gap` off the text at least, and off the nearer handle's dot: the other handle is a line away, or
    // level with this one and without its dot on this side.
    let over = |gap: f32| {
        let x = centred(first);
        let y = (top - gap).min(first[1] - HANDLE_DOT - clear(x, start)) - SIDE;
        (y >= py).then_some([x, y])
    };
    let under = |gap: f32| {
        let x = centred(last);
        let y = (bottom + gap).max(last[1] + last[3] + HANDLE_DOT + clear(x, end));
        (y + SIDE <= py + ph - ook_layout::PAGE_GUTTER).then_some([x, y])
    };
    // At a side: halfway down the selection, or as near as a handle at that side lets it, between them.
    let beside = |x: f32| {
        let halfway = (top.max(py) + bottom.min(py + ph) - SIDE) / 2.0;
        let (by_start, by_end) = (clear(x, start), clear(x, end));
        let highest = if by_start > 0.0 {
            first[1] + first[3] + by_start
        } else {
            py
        };
        let lowest = if by_end > 0.0 { last[1] - by_end - SIDE } else { py + ph };
        (highest <= lowest).then(|| [x, halfway.clamp(highest, lowest)])
    };

    // Near the middle of the safe area the menu may open on either side, so there it's both.
    let off = (top + bottom) / 2.0 - ios.unwrap_or(0.0);
    let past_menu = |opens: bool| if ios.is_some() && opens { MENU_REACH } else { GAP };
    // With no room past it, the side it isn't on; then its own side, in its way but off the text.
    let near = || {
        if off > 0.0 {
            under(GAP).or_else(|| over(GAP))
        } else {
            over(GAP).or_else(|| under(GAP))
        }
    };
    over(past_menu(off > -MENU_TURNS))
        .or_else(|| under(past_menu(off < MENU_TURNS)))
        .or_else(near)
        .or_else(|| beside(right))
        .or_else(|| beside(left))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [f32; 4] = [0.0, 100.0, 400.0, 600.0];
    /// The safe area's middle, a little over the page's, as under the chrome.
    const IOS: Option<f32> = Some(380.0);
    /// An iPhone's page on its side (844×390, insets 59 and 21), and its safe area's middle.
    const LANDSCAPE: ([f32; 4], f32) = ([59.0, 56.0, 726.0, 313.0], 184.5);

    /// The least distance from the button at `at` to either handle's stem, its 5 pt dot included.
    fn off_the_handles(boxes: &[[f32; 4]], [x, y]: [f32; 2]) -> f32 {
        let (a, b) = (boxes[0], boxes[boxes.len() - 1]);
        let to = |hx: f32, h0: f32, h1: f32| {
            let dx = (x - hx).max(hx - x - SIDE).max(0.0);
            let dy = (y - h1).max(h0 - y - SIDE).max(0.0);
            dx.hypot(dy)
        };
        to(a[0], a[1] - 5.0, a[1] + a[3]).min(to(b[0] + b[2], b[1], b[1] + b[3] + 5.0))
    }

    /// Above, below on the top line, at the sides, and beside a selection as tall as the page; over the
    /// whole of a line in several boxes.
    #[test]
    fn placed_beside_the_selection() {
        let word = |x, y| vec![[x, y, 50.0, 20.0]];
        assert_eq!(place(&word(175.0, 400.0), PAGE, None), Some([178.0, 348.0]));
        assert_eq!(place(&word(175.0, 124.0), PAGE, None), Some([178.0, 152.0]), "top line");
        assert_eq!(place(&word(0.0, 400.0), PAGE, None).unwrap()[0], EDGE);
        assert_eq!(place(&word(350.0, 400.0), PAGE, None).unwrap()[0], 400.0 - SIDE - EDGE);
        let runs = [
            [100.0, 400.0, 50.0, 20.0],
            [150.0, 398.0, 100.0, 24.0],
            [30.0, 424.0, 40.0, 20.0],
        ];
        assert_eq!(place(&runs, PAGE, None).unwrap()[0], 153.0, "a line in two boxes");
        let tall: Vec<_> = (0..27).map(|n| [24.0, 124.0 + 20.0 * n as f32, 350.0, 20.0]).collect();
        assert_eq!(place(&tall, PAGE, IOS), Some([348.0, 372.0]), "a whole page");
        let two = [[24.0, 24.0, 150.0, 22.0], [24.0, 49.0, 150.0, 22.0]];
        assert_eq!(
            place(&two, [0.0, 0.0, 200.0, 140.0], None),
            Some([148.0, 25.5]),
            "a tiny page"
        );
        assert_eq!(place(&[], PAGE, IOS), None);
        assert_eq!(place(&word(500.0, 400.0), PAGE, IOS), None, "on a neighbour page");
        // The word's own button, off the handles' dots.
        let at = place(&word(175.0, 300.0), PAGE, IOS).unwrap();
        assert!(
            (22.0..24.0).contains(&off_the_handles(&word(175.0, 300.0), at)),
            "{at:?}"
        );
    }

    /// Selections of every height, from every line, starting and ending at the page's sides or near its
    /// middle, on iPhones' and an iPad's pages, upright and on their sides, in small type and large: the
    /// button is on the page and out of both handles' reach. It covers none of the text unless there's
    /// no room over or under it. It's clear of the edit menu wherever there's room for both, and near
    /// the text on the side the menu isn't on.
    #[test]
    fn placed_clear_of_everything_on_every_page() {
        let pages = [
            LANDSCAPE,
            ([50.0, 56.0, 712.0, 298.0], 177.0),
            ([0.0, 118.0, 402.0, 722.0], 451.0),
            ([0.0, 88.0, 834.0, 1102.0], 607.0),
            ([0.0, 88.0, 1210.0, 726.0], 419.0),
        ];
        for ((page, middle), pitch) in pages.iter().flat_map(|p| [24.8, 37.0, 41.0].map(|t| (*p, t))) {
            let [px, py, pw, ph] = page;
            let (l, r, limit) = (px + 24.0, px + pw - 24.0, py + ph - 24.0);
            let line = |n: usize| py + 24.0 + pitch * n as f32;
            let (tall, lines) = (pitch - 2.8, ((ph - 48.0) / pitch) as usize);
            let columns = [l, l + 40.0, (l + r) / 2.0, r - 40.0, r];
            for (i, j) in (0..lines).flat_map(|i| (i..lines).map(move |j| (i, j))) {
                for (from, to) in columns.iter().flat_map(|a| columns.map(|b| (*a, b))) {
                    if from == r || to == l || (i == j && to <= from) {
                        continue;
                    }
                    let boxes: Vec<_> = (i..=j)
                        .map(|n| {
                            let (a, b) = (if n == i { from } else { l }, if n == j { to } else { r });
                            [a, line(n), b - a, tall]
                        })
                        .collect();
                    let at = place(&boxes, page, Some(middle)).expect("a place");
                    let [x, y] = at;
                    let why = format!("{page:?}, {pitch} apart, lines {i}–{j}, {from}–{to}: the button at {x}, {y}");
                    assert!(x >= px && x + SIDE <= px + pw && y >= py && y + SIDE <= limit, "{why}");
                    assert!(off_the_handles(&boxes, at) > 22.0, "{why}, by a handle");

                    // 28 pt off the text clears a handle and its dot; 62 the menu.
                    let (top, bottom) = (line(i), line(j) + tall);
                    let fits = |over: f32, under: f32| top - over - SIDE >= py || bottom + under + SIDE <= limit;
                    let covers =
                        |b: &[f32; 4]| x < b[0] + b[2] && b[0] < x + SIDE && y < b[1] + b[3] && b[1] < y + SIDE;
                    assert!(!fits(28.0, 28.0) || !boxes.iter().any(covers), "{why}, on the text");
                    let off = (top + bottom) / 2.0 - middle;
                    let clear = |menu: f32| y + SIDE <= menu || y >= menu + 44.0;
                    if off < 0.0 && fits(28.0, 62.0) {
                        assert!(clear(bottom + 14.0), "{why}, the menu under");
                    }
                    if off > 0.0 && fits(62.0, 28.0) {
                        assert!(clear(top - 58.0), "{why}, the menu over");
                    }
                    if (off < -12.0 && y < top) || (off > 12.0 && y >= bottom) {
                        let gap = (top - y - SIDE).max(y - bottom);
                        assert!(gap <= 28.5, "{why}, far from the text");
                    }
                }
            }
        }
    }

    /// Two selections of the review of #408, on an iPhone's side: no room past the menu over them, so
    /// the button is under, off the text and the handle. One line up, where the menu is under, past it.
    /// And with no room past the menu under it, close over it.
    #[test]
    fn placed_under_a_few_lines_in_landscape() {
        let (page, middle) = LANDSCAPE;
        let lines = |tops: &[f32]| -> Vec<_> { tops.iter().map(|y| [83.0, *y, 678.0, 22.0]).collect() };
        for (boxes, y) in [
            (lines(&[155.0, 180.0, 205.0, 231.0]), 261.0..285.0),
            (lines(&[129.0, 155.0, 180.0, 205.0, 231.0]), 261.0..285.0),
            (lines(&[129.0, 155.0, 180.0, 205.0]), 227.0 + 58.0..301.0),
            (lines(&[110.0, 138.0, 166.0, 194.0, 223.0]), 56.0..58.5),
        ] {
            let at = place(&boxes, page, Some(middle)).unwrap();
            assert!(y.contains(&at[1]), "{at:?}");
            assert!(off_the_handles(&boxes, at) > 22.0, "{at:?}");
        }
    }

    /// On iOS a menu opened again over or under the words that were read, on the side toward the middle
    /// of the safe area (44 pt tall, 14 pt off the text), leaves the button clear at any height. Away
    /// from the menu the button stays near the words.
    #[test]
    fn placed_clear_of_the_edit_menu() {
        let middle = IOS.unwrap();
        for line in 0..27 {
            let top = 124.0 + 20.0 * line as f32;
            let [_, y] = place(&[[175.0, top, 50.0, 20.0]], PAGE, IOS).unwrap();
            let (over, under) = (top - 58.0, top + 20.0 + 14.0);
            let clear = |menu: f32| y + SIDE <= menu || y >= menu + 44.0;
            let centre = top + 10.0;
            if centre < middle + 12.0 {
                assert!(clear(under), "line {line}: the button at {y}, the menu under");
            }
            if centre > middle - 12.0 {
                assert!(clear(over), "line {line}: the button at {y}, the menu over");
            }
            if (180.0..middle - 12.0).contains(&centre) {
                assert!(top - y - SIDE < 32.0, "line {line}: {y} is far from the words");
            }
        }
    }
}
