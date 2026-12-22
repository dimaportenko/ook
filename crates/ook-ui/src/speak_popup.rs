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

use rune::{Cx, El, Icon, icon, row};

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
/// hears it (`hit_test_handle` in Rune's `platform/ios/field_touch.rs`, crate-private, at `47afa67`):
/// that, and a point to spare. Re-read it at a Rune bump.
const HANDLE_REACH: f32 = 23.0;
/// How far a handle's dot carries that reach past its line: up from the selection's start, down from
/// its end.
const HANDLE_DOT: f32 = 5.0;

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
    let [x, y] = place(&cx.selection_rects(), page, s.services.ios)?;
    let theme = s.theme();
    let (glyph, label) = if reading { (&STOP, "Stop") } else { (&PLAY, "Play") };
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
            .role("button")
            .label(label)
            .on_press(|s: &mut State| speak::toggle(s))
            .keeps_text_selection()
            // It floats over the page: a wheel or a trackpad swipe there still turns.
            .on_wheel(on_wheel)
            .child(icon(glyph, pills::TOOL_GLYPH).color(roles(theme).ink).a11y_hidden()),
    )
}

/// The button's top-left for a selection with line `boxes` on the `page`, all in window points:
/// centred over the selection's first line; under its last with no room above; at the page's right
/// side, halfway down, for a selection about as tall as the page. Within the page's sides, off the
/// bottom gutter (the folio's), and, with `handles`, out of the reach of iOS's selection handles.
/// `None` with nothing selected on this page.
fn place(boxes: &[[f32; 4]], [px, py, pw, ph]: [f32; 4], handles: bool) -> Option<[f32; 2]> {
    let on_page = |b: &&[f32; 4]| b[0] + b[2] / 2.0 >= px && b[0] + b[2] / 2.0 <= px + pw;
    let (first, last) = (boxes.iter().find(on_page)?, boxes.iter().rev().find(on_page)?);
    let shown = || boxes.iter().filter(on_page);
    let top = shown().map(|b| b[1]).fold(f32::INFINITY, f32::min);
    let bottom = shown().map(|b| b[1] + b[3]).fold(f32::NEG_INFINITY, f32::max);
    // The handles' stems: at the start of the first line and the end of the last.
    let start = (first[0], first[1] - HANDLE_DOT, first[1] + first[3]);
    let end = (last[0] + last[2], last[1], last[1] + last[3] + HANDLE_DOT);

    // The middle of the line that box `at` is in, held within the page's sides.
    let centred = |at: &[f32; 4]| {
        let line = shown().filter(|b| b[1] < at[1] + at[3] / 2.0 && at[1] < b[1] + b[3] / 2.0);
        let (l, r) = line.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), b| {
            (l.min(b[0]), r.max(b[0] + b[2]))
        });
        ((l + r - SIDE) / 2.0).clamp(px + EDGE, (px + pw - SIDE - EDGE).max(px + EDGE))
    };
    // How far off a handle's end the button at `x` has to be, up or down.
    let clear = |x: f32, stem: f32| {
        let dx = (x - stem).max(stem - x - SIDE).max(0.0);
        if handles {
            (HANDLE_REACH.powi(2) - dx.powi(2)).max(0.0).sqrt()
        } else {
            0.0
        }
    };

    let x = centred(first);
    let y = (top - GAP)
        .min(start.1 - clear(x, start.0))
        .min(end.1 - clear(x, end.0))
        - SIDE;
    if y >= py {
        return Some([x, y]);
    }
    let x = centred(last);
    let y = (bottom + GAP)
        .max(start.2 + clear(x, start.0))
        .max(end.2 + clear(x, end.0));
    if y + SIDE <= py + ph - ook_layout::PAGE_GUTTER {
        return Some([x, y]);
    }
    let middle = (top.max(py) + bottom.min(py + ph) - SIDE) / 2.0;
    Some([px + pw - SIDE - EDGE, middle])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [f32; 4] = [0.0, 100.0, 400.0, 600.0];

    /// Above, below on the top line, at the sides, and beside a selection as tall as the page. With
    /// the handles, never within their reach.
    #[test]
    fn placed_clear_of_the_text_and_the_handles() {
        let word = |x, y| vec![[x, y, 50.0, 20.0]];
        assert_eq!(place(&word(175.0, 400.0), PAGE, false), Some([178.0, 348.0]));
        assert_eq!(
            place(&word(175.0, 124.0), PAGE, false),
            Some([178.0, 152.0]),
            "top line"
        );
        assert_eq!(place(&word(0.0, 400.0), PAGE, false).unwrap()[0], EDGE);
        assert_eq!(place(&word(350.0, 400.0), PAGE, false).unwrap()[0], 400.0 - SIDE - EDGE);
        let tall: Vec<_> = (0..27).map(|n| [24.0, 124.0 + 20.0 * n as f32, 350.0, 20.0]).collect();
        assert_eq!(place(&tall, PAGE, true), Some([348.0, 372.0]), "a whole page");
        assert_eq!(place(&[], PAGE, true), None);
        assert_eq!(place(&word(500.0, 400.0), PAGE, true), None, "on a neighbour page");

        for boxes in [
            word(175.0, 400.0),
            word(175.0, 124.0),
            word(2.0, 400.0),
            vec![[60.0, 400.0, 280.0, 20.0]],
            tall,
        ] {
            let [x, y] = place(&boxes, PAGE, true).unwrap();
            let (a, b) = (boxes[0], boxes[boxes.len() - 1]);
            for (hx, h0, h1) in [(a[0], a[1] - 5.0, a[1] + a[3]), (b[0] + b[2], b[1], b[1] + b[3] + 5.0)] {
                let dx = (x - hx).max(hx - x - SIDE).max(0.0);
                let dy = (y - h1).max(h0 - y - SIDE).max(0.0);
                assert!(
                    dx.hypot(dy) > 22.0,
                    "{boxes:?}: the button at {x}, {y} is in a handle's reach"
                );
            }
        }
    }
}
