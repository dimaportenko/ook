//! The theme end to end (#203): picked in the reading settings panel, saved, and painting every
//! screen. A change repaints the pages on the worker with no layout, and the view swaps the page,
//! the paper and the chrome to it in one frame. Colours are read from the pixels drawn.

use ook_core::Theme;
use ook_ui::Services;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::a11y::Action;
use rune::{GesturePhase, Key, StatusBarStyle, WheelEvent};

use crate::paper_and_glass::contrast;
use crate::settings::{Rt, at, centre_of, click, league, open_panel, panel_open, press, tap, toc_open};

/// The view as drawn at `scale`: its width and RGBA bytes.
pub(crate) fn capture(rt: &mut Rt, root: &str) -> (usize, Vec<u8>) {
    let pixels = rt.capture_subtree_pixels(root).expect("the view draws");
    let (w, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    (w as usize, rgba)
}

/// The colour at window point `(x, y)` of a capture at `scale`.
pub(crate) fn pixel((w, rgba): &(usize, Vec<u8>), scale: f32, (x, y): (f32, f32)) -> [u8; 3] {
    let i = (((y * scale) as usize) * w + (x * scale) as usize) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// The theme whose paper `rgb` is (within rounding), or `None`.
pub(crate) fn paper_of(rgb: [u8; 3]) -> Option<Theme> {
    Theme::ALL.into_iter().find(|t| {
        let paper = t.colors().0;
        (0..3).all(|c| rgb[c].abs_diff(paper[c]) <= 2)
    })
}

/// The colour of the chrome's paper (the band's, beside its glass group: 3 % of the width either
/// side) and of the page's (its top-left margin, from its raster), in the frame last drawn.
fn papers(rt: &mut Rt) -> (Option<Theme>, Option<Theme>) {
    // Each from its own subtree: the whole view would draw the Aa panel's blur every time, which
    // the CPU painter makes the slowest part of a frame by far.
    let ([.., h], _) = rt.presented("chrome").expect("the chrome");
    let bar = pixel(&capture(rt, "chrome"), 2.0, (4.0, h * 0.5));
    let page = format!("page-{}", rt.state.book().expect("a book").current());
    let page = pixel(&capture(rt, &page), 2.0, (4.0, 4.0));
    (paper_of(bar), paper_of(page))
}

/// The chrome's glass as drawn over the paper (#318 §2, decision 5's flat composite): the theme's
/// tint over its paper, blended as Rune's painter blends a fill, on the sRGB values.
pub(crate) fn flat_glass(theme: Theme) -> [u8; 3] {
    let (tint, alpha) = match theme {
        Theme::Day => ([0xff, 0xff, 0xff], 0x9c),
        Theme::Sepia => ([0xff, 0xfa, 0xf0], 0xba),
        Theme::Night => ([0x39, 0x39, 0x38], 0xbd),
    };
    let (paper, _) = theme.colors();
    let a = alpha as f32 / 255.0;
    std::array::from_fn(|c| (paper[c] as f32 * (1.0 - a) + tint[c] as f32 * a).round() as u8)
}

/// Whether the page on screen has its raster to draw.
fn page_drawn(rt: &Rt) -> bool {
    let book = rt.state.book().expect("a book");
    book.spot().and_then(|s| book.pixels(s)).is_some()
}

/// The darkest and lightest channel values over a rect (window points) of a capture: ink on
/// paper spans them.
fn span(shot: &(usize, Vec<u8>), scale: f32, [x, y, w, h]: [f32; 4]) -> (u8, u8) {
    let (width, rgba) = shot;
    let height = rgba.len() / 4 / width;
    let (mut lo, mut hi) = (u8::MAX, u8::MIN);
    for py in (y * scale) as usize..(((y + h) * scale) as usize).min(height) {
        for px in (x * scale) as usize..((x + w) * scale) as usize {
            let i = (py * width + px) * 4;
            let v = rgba[i].max(rgba[i + 1]).max(rgba[i + 2]);
            (lo, hi) = (lo.min(v), hi.max(v));
        }
    }
    (lo, hi)
}

/// Picks `theme` in the panel: opens it if it's closed, then the listbox, then taps the option.
fn pick(rt: &mut Rt, theme: Theme) {
    if !panel_open(rt) {
        open_panel(rt);
    }
    let trigger = centre_of(rt, "theme-trigger");
    tap(rt, trigger);
    let option = format!("theme-option-{}", ook_core::Choice::slug(theme));
    let at = centre_of(rt, &option);
    tap(rt, at);
}

/// Runs `seconds` of virtual time at 60 Hz, asserting nothing asks for a frame.
pub(crate) fn assert_still_for(rt: &mut Rt, seconds: f64, what: &str) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "{what}: asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// Runs out rune-kit's press, fade and listbox springs (the listbox's opening takes about 0.7 s).
pub(crate) fn run_out(rt: &mut Rt) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// League with the rasters held back once its pages are drawn: a theme change then waits.
fn held_league() -> Rt {
    let mut rt = league(testing::hold_rasters(testing::services()));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    assert_eq!(papers(&mut rt), (Some(Theme::Day), Some(Theme::Day)));
    rt
}

/// A theme change lays nothing out (#201's decision table, ADR-0001's addendum): the worker gets
/// no `Job::Layout`, so no chapter is parsed or sent again, and the pages held are the same.
#[test]
fn theme_change_does_not_relayout() {
    let mut rt = league(testing::services());
    let laid = testing::parses_per_layout(&rt);
    let pages = rt.state.book().unwrap().pages().as_ptr();
    pick(&mut rt, Theme::Night);
    assert_eq!(papers(&mut rt), (Some(Theme::Night), Some(Theme::Night)));
    assert_eq!(testing::parses_per_layout(&rt), laid, "a chapter was laid out again");
    assert_eq!(
        rt.state.book().unwrap().pages().as_ptr(),
        pages,
        "the pages were replaced"
    );
}

/// The swap is atomic (#203): in every frame before the page on screen's raster in the new
/// theme lands, the chrome and the page are both drawn in the old theme, the page with its
/// text; in the frame it lands, both are in the new one.
#[test]
fn theme_change_swaps_page_and_chrome_in_one_frame() {
    let mut rt = held_league();
    pick(&mut rt, Theme::Night);
    assert_eq!(rt.state.settings().theme, Theme::Night, "picked");
    for frame in 0..30 {
        rt.frame(1.0 / 60.0);
        assert_eq!(papers(&mut rt), (Some(Theme::Day), Some(Theme::Day)), "frame {frame}");
        assert!(page_drawn(&rt), "frame {frame}: the page shows its old raster");
    }
    testing::release_rasters(&mut rt);
    let mut swapped = false;
    for update in 0..10 {
        testing::take_one_update(&mut rt);
        rt.frame(0.0);
        let drawn = papers(&mut rt);
        assert!(page_drawn(&rt), "update {update}: the page isn't drawn");
        if drawn.0 == Some(Theme::Night) {
            assert_eq!(drawn, (Some(Theme::Night), Some(Theme::Night)), "update {update}");
            swapped = true;
            break;
        }
        assert_eq!(drawn, (Some(Theme::Day), Some(Theme::Day)), "update {update}");
    }
    assert!(swapped, "the page's new raster never landed");
    settle(&mut rt);
    assert_eq!(papers(&mut rt), (Some(Theme::Night), Some(Theme::Night)));
}

/// A raster drawn in a theme the reader has already left is dropped (#203): picking Night then
/// Sepia before either is drawn, the worker's Night raster of the page on screen changes
/// nothing, and the swap waits for Sepia's.
#[test]
fn stale_theme_raster_is_dropped() {
    let mut rt = held_league();
    let day = {
        let book = rt.state.book().unwrap();
        let (_, _, rgba) = book.pixels(book.spot().unwrap()).unwrap().to_rgba().unwrap();
        rgba
    };
    pick(&mut rt, Theme::Night);
    pick(&mut rt, Theme::Sepia);
    testing::release_rasters(&mut rt);
    // The worker draws what it was asked in order: the page on screen in Night comes first.
    testing::take_one_update(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!(book.shown_theme(), Theme::Day, "a Night raster swapped the view");
    let (_, _, shown) = book
        .pixels(book.spot().unwrap())
        .expect("still drawn")
        .to_rgba()
        .unwrap();
    assert!(shown == day, "the page on screen isn't its Day raster any more");
    settle(&mut rt);
    assert_eq!(papers(&mut rt), (Some(Theme::Sepia), Some(Theme::Sepia)));
}

/// The paper of the page `delta` pages from the one on screen, in the raster the view would draw
/// for it now (`None`: it counts as not drawn).
fn raster_paper(rt: &Rt, delta: isize) -> Option<Theme> {
    let book = rt.state.book().unwrap();
    let mut spot = book.spot().unwrap();
    spot.page = spot.page.checked_add_signed(delta).expect("a page");
    let (w, _, rgba) = book.pixels(spot)?.to_rgba().unwrap();
    let i = ((8 * w + 8) * 4) as usize;
    paper_of([rgba[i], rgba[i + 1], rgba[i + 2]])
}

/// A neighbour's raster in the new theme that lands before the page on screen's waits for the
/// swap (#211's review): until then the neighbour keeps its old raster, so a slide onto it shows
/// the theme the rest of the view is in.
#[test]
fn neighbour_raster_waits_for_the_swap() {
    let mut rt = held_league();
    testing::choose_theme(&mut rt, Theme::Night);
    // Onto page 2 before any raster: page 1's Night raster, asked first, now comes as a
    // neighbour's.
    press(&mut rt, Key::Right);
    testing::release_rasters(&mut rt);
    testing::take_one_update(&mut rt);
    assert_eq!(rt.state.book().unwrap().shown_theme(), Theme::Day);
    assert_eq!(
        raster_paper(&rt, -1),
        Some(Theme::Day),
        "the neighbour went Night early"
    );
    settle(&mut rt);
    assert_eq!(
        raster_paper(&rt, -1),
        Some(Theme::Night),
        "the neighbour after the swap"
    );
}

/// A second change while a neighbour's raster waits for the first one's swap drops it (#211's
/// review): Day → Night with page 1's Night raster waiting, then Sepia, draws page 1 in Sepia.
#[test]
fn second_change_drops_a_waiting_neighbour_raster() {
    let mut rt = held_league();
    testing::choose_theme(&mut rt, Theme::Night);
    press(&mut rt, Key::Right);
    testing::release_rasters(&mut rt);
    // Page 1's Night raster, waiting for the swap.
    testing::take_one_update(&mut rt);
    testing::choose_theme(&mut rt, Theme::Sepia);
    assert_eq!(rt.state.book().unwrap().shown_theme(), Theme::Sepia);
    assert_eq!(raster_paper(&rt, -1), Some(Theme::Sepia), "page 1 under Sepia");
    press(&mut rt, Key::Left);
    assert_eq!(
        papers(&mut rt),
        (Some(Theme::Sepia), Some(Theme::Sepia)),
        "page 1 drawn"
    );
}

/// A turn onto a page whose raster in the new theme is already waiting swaps at once (#211's
/// review): nothing else would, as that raster has come.
#[test]
fn turn_onto_a_waiting_page_swaps() {
    let mut rt = held_league();
    testing::choose_theme(&mut rt, Theme::Night);
    press(&mut rt, Key::Right);
    testing::release_rasters(&mut rt);
    // Page 1's Night raster, waiting for the swap; the rest held back again.
    testing::take_one_update(&mut rt);
    testing::hold_rasters_again(&mut rt);
    press(&mut rt, Key::Left);
    assert_eq!(rt.state.book().unwrap().shown_theme(), Theme::Night, "stuck in Day");
    assert_eq!(papers(&mut rt), (Some(Theme::Night), Some(Theme::Night)));
}

/// A book whose worker fails while the swap waits draws its failed screen in the new theme
/// (#211's review): no raster will come to swap it. Both ways a worker fails: a panic it reports
/// (`Update::Failed`, laying out a neighbour), and an end it doesn't (`lost_worker`).
#[test]
fn worker_failing_mid_swap_draws_the_new_theme() {
    let failed_in = |rt: &mut Rt, theme: Theme| {
        let status = rt.state.book().unwrap().status().clone();
        assert!(matches!(status, ook_ui::Status::Failed(_)), "{status:?}");
        assert_eq!(rt.state.theme(), theme);
        let shot = capture(rt, "book");
        let ([x, y, _, h], _) = rt.presented("chrome").expect("the chrome");
        assert_eq!(
            paper_of(pixel(&shot, 2.0, (x + 4.0, y + h * 0.5))),
            Some(theme),
            "the chrome"
        );
        assert_eq!(paper_of(pixel(&shot, 2.0, (10.0, 560.0))), Some(theme), "the paper");
    };
    let dir = tempfile::tempdir().unwrap();
    let loose = |name: &str, services: Services| {
        let copy = dir.path().join(name);
        std::fs::copy(ook_testkit::fixture("pg1661.epub"), &copy).expect("the fixture copies");
        Services {
            publication: Some(ook_ui::Source::Path(copy)),
            ..services
        }
    };

    // A reported failure: the neighbour's layout panics once the gate opens.
    let services = testing::hold_rasters(testing::gated_services());
    let mut rt = league(loose(testing::fault::LAYOUT_PANICS_ON_A_NEIGHBOUR, services));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    testing::choose_theme(&mut rt, Theme::Night);
    assert_eq!(rt.state.theme(), Theme::Day, "the swap waits");
    testing::open_gate(&mut rt);
    settle(&mut rt);
    failed_in(&mut rt, Theme::Night);
    // A theme picked once the book has failed draws at once: no raster will come to swap it
    // (#211's review, #204's carry-over).
    testing::choose_theme(&mut rt, Theme::Sepia);
    failed_in(&mut rt, Theme::Sepia);

    // An unreported end: the worker exits on a memory warning, owing the Sepia rasters.
    let services = testing::hold_rasters(testing::services());
    let mut rt = league(loose(testing::fault::LAYOUT_EXITS_ON_A_MEMORY_WARNING, services));
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    testing::hold_rasters_again(&mut rt);
    testing::choose_theme(&mut rt, Theme::Sepia);
    rt.update(|s, tx| {
        ook_ui::on_memory_warning(s, tx);
    });
    testing::release_rasters(&mut rt);
    settle(&mut rt);
    failed_in(&mut rt, Theme::Sepia);
}

/// A loose book with a data folder (`ook-macos <path>` always has one) opens in the saved
/// settings, and a change there is saved (#211's review).
#[test]
fn loose_book_reads_and_saves_the_settings_in_its_data_folder() {
    let library = TestLibrary::new();
    library
        .library()
        .save_settings(&ook_core::ReadingSettings {
            theme: Theme::Night,
            ..ook_core::ReadingSettings::default()
        })
        .unwrap();
    let mut rt = league(Services {
        data: Some(library.config()),
        ..testing::services()
    });
    assert_eq!(papers(&mut rt), (Some(Theme::Night), Some(Theme::Night)));
    pick(&mut rt, Theme::Sepia);
    assert_eq!(library.library().settings().unwrap().theme, Theme::Sepia, "saved");
}

/// The book view's chrome follows the theme (#18): the header's paper and its label's ink, the
/// page's paper and ink, and the "N of M" label, under each theme; and so does the iOS status
/// bar's content, light under Night (`Runtime::system_chrome`; what UIKit makes of it is the
/// host's, by hand).
#[test]
fn chrome_follows_theme() {
    let mut rt = league(testing::services());
    for theme in [Theme::Sepia, Theme::Night, Theme::Day] {
        pick(&mut rt, theme);
        press(&mut rt, Key::Escape);
        run_out(&mut rt);
        assert_eq!(papers(&mut rt), (Some(theme), Some(theme)), "{theme:?}");
        let (paper, ink) = theme.colors();
        let shot = capture(&mut rt, "book");
        let (label, _) = rt.presented("chapter-label").expect("the chapter label");
        let (lo, hi) = span(&shot, 2.0, label);
        let lightest = |c: [u8; 3]| c[0].max(c[1]).max(c[2]);
        // On Night the ink is the light end, on Day and Sepia the dark end.
        let (ink_end, paper_end) = if theme == Theme::Night { (hi, lo) } else { (lo, hi) };
        assert!(
            ink_end.abs_diff(lightest(ink)) <= 12,
            "{theme:?}: the label's ink is {ink_end}"
        );
        // The label sits on the chrome's glass: the flat composite of the tint over the paper.
        let glass = flat_glass(theme);
        assert!(
            paper_end.abs_diff(lightest(glass)) <= 2,
            "{theme:?}: the label's glass {paper_end}, not {glass:?}"
        );
        // The Close glyph is the kit's (rune-kit's icon colour), built from the theme's ink.
        let (close, _) = rt.presented("chrome-close").expect("the Close button");
        let (lo, hi) = span(&shot, 2.0, close);
        let glyph = if theme == Theme::Night { hi } else { lo };
        assert!(
            glyph.abs_diff(lightest(ink)) < glyph.abs_diff(lightest(paper)),
            "{theme:?}: the Close glyph ({glyph}) is nearer the paper than the ink"
        );
        // The folio is the quiet text (#318 §2): quieter than the ink, but text, at 4.5:1 on the
        // paper (Sepia's is stronger than a 68 % mix to hold it).
        let (folio, _) = rt.presented("page-label").expect("the folio");
        let drawn = crate::paper_and_glass::strongest(&shot, 2.0, folio, paper);
        let (quiet, full) = (contrast(drawn, paper), contrast(ink, paper));
        assert!(
            (4.5..full - 1.0).contains(&quiet),
            "{theme:?}: the folio is {quiet:.2}:1 on the paper, the ink {full:.2}:1"
        );
        let status = if theme == Theme::Night {
            StatusBarStyle::Light
        } else {
            StatusBarStyle::Dark
        };
        assert_eq!(rt.system_chrome().status_bar_style, status, "{theme:?}");
    }
}

/// Selected text is highlighted in #318 §7's selection blue over each theme's paper (#203,
/// `Theme::selection`: #007AFF at 30 % on Day and Sepia, 45 % on Night, so it shows on the dark
/// paper), and the selected words stay readable on it: their ink holds 4.5:1 on the highlight.
#[test]
fn selection_follows_theme() {
    let mut rt = league(testing::services());
    let book = rt.state.book().unwrap();
    let page = &book.pages()[book.current()];
    let from = page.text.find("Holmes pulled").unwrap();
    let to = from + "Holmes pulled".len() - 1;
    let [ox, oy] = testing::page_origin(&rt);
    let rect = |at: usize| {
        let [x, y, w, h] = page.rects[page.text[..at].chars().count()];
        [ox + x, oy + y, w, h]
    };
    let ([x0, top, _, height], [x1, _, w1, _]) = (rect(from), rect(to));
    let (y, x0, x1) = (top + height * 0.5, x0 - 1.0, x1 + w1 + 1.0);
    rt.pointer_move(x0, y);
    rt.pointer_down(x0, y);
    rt.pointer_move(x1, y);
    rt.pointer_up(x1, y);
    settle(&mut rt);
    // A theme change keeps the selection: the page's text is the same, only its colours change.
    for theme in [Theme::Sepia, Theme::Night, Theme::Day] {
        testing::choose_theme(&mut rt, theme);
        assert_eq!(rt.selected_text().as_deref(), Some("Holmes pulled"), "{theme:?}");
        let shot = capture(&mut rt, "book");
        // #318 §7: #007AFF at 30 % on Day and Sepia, 45 % on Night.
        let (blue, alpha) = ([0x00, 0x7a, 0xff], if theme == Theme::Night { 0.45 } else { 0.30 });
        let (paper, _) = theme.colors();
        let highlight: [u8; 3] =
            std::array::from_fn(|c| (paper[c] as f32 + (blue[c] as f32 - paper[c] as f32) * alpha).round() as u8);
        let region = [x0 + 3.0, top + 1.0, x1 - x0 - 6.0, height - 2.0];
        // The highlight shows between the letters.
        let (width, rgba) = &shot;
        let nearest = (((top + 1.0) * 2.0) as usize..((top + height - 1.0) * 2.0) as usize)
            .flat_map(|py| (((x0 + 3.0) * 2.0) as usize..((x1 - 3.0) * 2.0) as usize).map(move |px| (px, py)))
            .map(|(px, py)| {
                let i = (py * width + px) * 4;
                (0..3).map(|c| rgba[i + c].abs_diff(highlight[c])).max().unwrap()
            })
            .min()
            .unwrap();
        assert!(
            nearest <= 3,
            "{theme:?}: no pixel is the highlight {highlight:?} (nearest by {nearest})"
        );
        let ink = crate::paper_and_glass::strongest(&shot, 2.0, region, highlight);
        let ratio = contrast(ink, highlight);
        assert!(
            ratio >= 4.5,
            "{theme:?}: the selected words are {ratio:.2}:1 on the highlight"
        );
    }
}

/// The ToC and the panel are drawn in the theme: Night's glass over Night's page, with its ink
/// (#203, #318 §2).
#[test]
fn toc_and_panel_follow_theme() {
    let mut rt = league(testing::services());
    pick(&mut rt, Theme::Night);
    run_out(&mut rt);
    // The panel's glass, between the Theme and Font rows: Night's dark tint. Drawn alone (the page
    // under it, blurred, would cost most of the test): the tint is what's checked here.
    let shot = capture(&mut rt, "reading-settings-glass");
    let ([gx, gy, ..], _) = rt.presented("reading-settings-glass").expect("the panel's glass");
    let ([x, y, w, h], _) = rt.presented("panel-theme").expect("the Theme row");
    let glass = pixel(&shot, 2.0, (x - gx + w * 0.25, y - gy + h + 4.0));
    assert!(
        glass.iter().all(|&c| c <= 0x40),
        "the panel's glass isn't Night's: {glass:?}"
    );
    let (_, hi) = span(&shot, 2.0, [x - gx, y - gy, 80.0, h]);
    assert!(hi >= 0xc0, "the Theme label isn't in Night's ink: {hi}");

    press(&mut rt, Key::Escape);
    let toc = centre_of(&rt, "chrome-toc");
    tap(&mut rt, toc);
    run_out(&mut rt);
    assert!(toc_open(&rt));
    let shot = capture(&mut rt, "toc-glass");
    let ([gx, gy, ..], _) = rt.presented("toc-glass").expect("the ToC's glass");
    let ([x, y, w, h], _) = rt.presented("toc-list").expect("the ToC");
    // Below the current entry's fill (the first rows are above it here): a plain row's gap.
    let (lo, hi) = span(&shot, 2.0, [x - gx + 4.0, y - gy + 2.0, w - 8.0, h - 4.0]);
    assert!(lo <= 0x40, "the ToC's glass isn't Night's: {lo}");
    assert!(hi >= 0xc0, "the ToC's entries aren't in Night's ink: {hi}");
}

/// The library follows the theme too (#18), in each theme: its paper, its title's ink and a
/// placeholder cover's tint, with the settings read from its database as it opens; and so does
/// the window's own background, which Rune keeps at the root's paper (`clear_color`, what it
/// gives AppKit's `NSWindow.backgroundColor`, #318 §2): a Day launch shows the Day paper.
#[test]
fn library_follows_theme() {
    for theme in Theme::ALL {
        let library = TestLibrary::new();
        let id = library.seed("book", &crate::library::epub("A Book", "An Author"));
        library
            .library()
            .save_settings(&ook_core::ReadingSettings {
                theme,
                ..ook_core::ReadingSettings::default()
            })
            .unwrap();
        let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
        settle(&mut rt);
        assert_eq!(rt.state.theme(), theme);
        let shot = capture(&mut rt, "library");
        let (paper, ink) = theme.colors();
        assert_eq!(pixel(&shot, 2.0, (400.0, 590.0)), paper, "{theme:?}: the paper");
        let clear = rt.clear_color();
        assert!(
            (0..3).all(|c| (clear[c] * 255.0 - paper[c] as f32).abs() < 0.5),
            "{theme:?}: the window's background is {clear:?}"
        );
        let (title, _) = rt.presented("library-title").expect("the heading");
        let (lo, hi) = span(&shot, 2.0, title);
        let drawn = if theme.is_dark() { hi } else { lo };
        let ink = ink.into_iter().max().unwrap();
        assert!(drawn.abs_diff(ink) <= 12, "{theme:?}: the heading's ink is {drawn}");
        let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).expect("the cover");
        // The placeholder: 11 % accent over the paper (#318 §2).
        let tint = pixel(&shot, 2.0, (x + w * 0.5, y + h - 6.0));
        let accent = theme.accent();
        let current: [u8; 3] =
            std::array::from_fn(|c| (paper[c] as f32 + (accent[c] as f32 - paper[c] as f32) * 0.11).round() as u8);
        assert!(
            (0..3).all(|c| tint[c].abs_diff(current[c]) <= 3),
            "{theme:?}: the placeholder is {tint:?}, not {current:?}"
        );
        let status = if theme.is_dark() {
            StatusBarStyle::Light
        } else {
            StatusBarStyle::Dark
        };
        assert_eq!(rt.system_chrome().status_bar_style, status, "{theme:?}");
    }
}

/// The settings picked are saved and the app reopens in them (#203, #204): a new runtime on the
/// same data folder draws the library and the next book in Night, and lays the book out under
/// the four numbers stepped.
#[test]
fn settings_persist_across_restart() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("pg1661.epub");
    let open = |library: &TestLibrary| {
        let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
        settle(&mut rt);
        let cover = centre_of(&rt, &format!("cover-{id}"));
        click(&mut rt, cover);
        assert!(rt.state.book().is_some(), "the book opened");
        rt
    };
    let mut rt = open(&library);
    assert_eq!(papers(&mut rt).0, Some(Theme::Day));
    pick(&mut rt, Theme::Night);
    assert_eq!(
        library.library().settings().unwrap().theme,
        Theme::Night,
        "saved on the change"
    );
    for key in ["font-size-up", "line-height-down", "margins-up", "line-length-down"] {
        let at = centre_of(&rt, key);
        tap(&mut rt, at);
    }
    // And the font, from its listbox (#205).
    let trigger = centre_of(&rt, "font-trigger");
    tap(&mut rt, trigger);
    run_out(&mut rt);
    let sans = centre_of(&rt, "font-option-sans");
    tap(&mut rt, sans);
    let stepped = ook_core::Typography {
        font_family: ook_core::FontFamily::Sans,
        font_size: 125,
        line_height: 130,
        page_margins: 125,
        max_line_length: 65,
    };
    assert_eq!(
        library.library().settings().unwrap().typography,
        stepped,
        "saved on each step"
    );
    let pages = rt.state.book().unwrap().pages().len();
    drop(rt);

    let mut rt = open(&library);
    assert_eq!(rt.state.settings().theme, Theme::Night);
    assert_eq!(rt.state.settings().typography, stepped);
    assert_eq!(papers(&mut rt), (Some(Theme::Night), Some(Theme::Night)));
    let book = rt.state.book().unwrap();
    assert_eq!(book.typography(), stepped, "the book opened under the saved typography");
    assert_eq!(book.pages().len(), pages, "laid out as it was");
}

/// With no data folder (a loose book), the settings start at the defaults and a change is kept
/// in memory only: the next launch is Day again.
#[test]
fn settings_default_with_no_data_folder() {
    let services = || Services {
        data: None,
        ..testing::services()
    };
    let mut rt = league(services());
    assert_eq!(*rt.state.settings(), ook_core::ReadingSettings::default());
    pick(&mut rt, Theme::Sepia);
    assert_eq!(papers(&mut rt), (Some(Theme::Sepia), Some(Theme::Sepia)));
    drop(rt);
    let mut rt = league(services());
    assert_eq!(papers(&mut rt), (Some(Theme::Day), Some(Theme::Day)));
}

/// The panel and the ToC are never open together (#201's overlap table): opening either closes
/// the other, by a finger, the mouse, or the keyboard's press on the button.
#[test]
fn panel_and_toc_are_never_open_together() {
    let mut rt = league(testing::services());
    let check = |rt: &Rt, after: &str| assert!(!(panel_open(rt) && toc_open(rt)), "both open after {after}");
    open_panel(&mut rt);
    // The ToC button is under the panel's scrim: the press closes the panel and opens nothing.
    let toc = centre_of(&rt, "chrome-toc");
    tap(&mut rt, toc);
    check(&rt, "a tap on the ToC button");
    assert!(!panel_open(&rt), "the panel stays open");
    tap(&mut rt, toc);
    assert!(toc_open(&rt), "the ToC opens");
    let settings = centre_of(&rt, "chrome-settings");
    click(&mut rt, settings);
    check(&rt, "a click on the Aa button");
    click(&mut rt, settings);
    assert!(panel_open(&rt));
    check(&rt, "opening the panel");
    // A screen reader presses a button directly, past the other's scrim.
    let activate = |rt: &mut Rt, name: &str| {
        let pressed = rt.accessibility_action_by_role("button", name, Action::Click, None);
        assert_eq!(pressed, Ok(true), "{name}");
        settle(rt);
    };
    activate(&mut rt, "Table of contents");
    check(&rt, "VoiceOver pressing the ToC button with the panel open");
    assert!(toc_open(&rt));
    activate(&mut rt, "Reading settings");
    check(&rt, "VoiceOver pressing the Aa button with the ToC open");
    assert!(panel_open(&rt));
}

/// A tap or click outside the open panel, on the page's edge zone even, closes it and does
/// nothing else: no turn (ADR-0005 rule 1).
#[test]
fn tap_outside_panel_closes_it_without_turning() {
    type Press = fn(&mut Rt, (f32, f32));
    let presses: [(&str, Press); 2] = [("a tap", tap), ("a click", click)];
    for (what, press_at) in presses {
        let mut rt = league(testing::services());
        let before = at(&rt);
        for x in [20.0, 400.0, 790.0] {
            open_panel(&mut rt);
            press_at(&mut rt, (x, 560.0));
            assert!(!panel_open(&rt), "{what} at x {x} leaves the panel open");
            assert_eq!(at(&rt), before, "{what} at x {x} turned the page");
        }
    }
}

/// A wheel or a trackpad swipe while the panel is open turns nothing: the scrim takes it.
#[test]
fn wheel_over_panel_does_not_turn() {
    let mut rt = league(testing::services());
    let before = at(&rt);
    open_panel(&mut rt);
    for (x, y) in [centre_of(&rt, "panel-theme"), (100.0, 400.0)] {
        rt.pointer_move(x, y);
        // A mouse wheel's sideways rolls, a quiet apart, each well past a turn's 40 pt.
        for (k, dx) in [60.0, -60.0, 60.0].into_iter().enumerate() {
            rt.wheel_event(WheelEvent::new(dx, 0.0).at(x, y).time(Some(k as f64 * 0.5)));
            rt.frame(0.2);
        }
        // A trackpad swipe.
        for (phase, dx) in [
            (GesturePhase::Began, 30.0),
            (GesturePhase::Moved, 60.0),
            (GesturePhase::Ended, 0.0),
        ] {
            rt.wheel_event(WheelEvent::new(dx, 0.0).at(x, y).phase(phase));
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        assert_eq!(at(&rt), before, "a wheel at ({x}, {y}) turned under the panel");
    }
    // Closed, the same wheel turns: the rolls above would have.
    tap(&mut rt, (400.0, 560.0));
    assert!(!panel_open(&rt));
    rt.pointer_move(400.0, 300.0);
    rt.wheel_event(WheelEvent::new(60.0, 0.0).at(400.0, 300.0).time(Some(10.0)));
    settle(&mut rt);
    assert_ne!(at(&rt), before, "the wheel turns with the panel closed");
}

/// While the panel is open the turn keys turn nothing (ADR-0005 rule 1, as the ToC's), with or
/// without focus in it and with its Theme listbox open; closed, they turn again.
#[test]
fn turn_keys_do_nothing_while_the_panel_is_open() {
    let mut rt = league(testing::services());
    let before = at(&rt);
    open_panel(&mut rt);
    for key in [Key::Right, Key::PageDown, Key::Left, Key::PageUp, Key::Text(" ".into())] {
        press(&mut rt, key.clone());
        assert_eq!(at(&rt), before, "{key:?} turned under the panel");
    }
    assert!(panel_open(&rt));
    rt.focus_by_role_in("panel-list", "combobox", "Theme");
    for key in [Key::Right, Key::PageDown, Key::Left] {
        press(&mut rt, key.clone());
        assert_eq!(at(&rt), before, "{key:?} turned with focus on the picker");
    }
    // With the Theme listbox open: a modal of its own, outside the panel's key layer, which
    // passes the arrows and Page keys on to the window (#211's review). Space last: it picks.
    let trigger = centre_of(&rt, "theme-trigger");
    tap(&mut rt, trigger);
    run_out(&mut rt);
    assert!(rt.presented("theme-option-night").is_some(), "the listbox opened");
    for key in [Key::Right, Key::PageDown, Key::Left, Key::PageUp, Key::Text(" ".into())] {
        press(&mut rt, key.clone());
        assert_eq!(at(&rt), before, "{key:?} turned with the listbox open");
    }
    press(&mut rt, Key::Escape);
    run_out(&mut rt);
    if panel_open(&rt) {
        press(&mut rt, Key::Escape);
    }
    assert!(!panel_open(&rt));
    press(&mut rt, Key::Right);
    assert_ne!(at(&rt), before, "closed, → turns");
}

/// Nothing draws at rest with the panel open, or with its listbox open.
#[test]
fn not_animating_with_panel_open() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "the panel open");
    let trigger = centre_of(&rt, "theme-trigger");
    tap(&mut rt, trigger);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "the listbox open");
}

/// Once a theme change has landed, nothing draws (the swap leaves no spring or wake behind).
#[test]
fn not_animating_after_theme_change() {
    let mut rt = league(testing::services());
    pick(&mut rt, Theme::Night);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "after a theme change, the panel open");
    press(&mut rt, Key::Escape);
    run_out(&mut rt);
    assert_still_for(&mut rt, 10.0, "after a theme change, the panel closed");
}

/// The reading settings panel to a screen reader (#203, #204, #249): the Theme picker labelled,
/// with the theme as its value; each stepper a group labelled with its setting, holding its buttons
/// and its value, the font size's − dimmed at its 75 % limit; then, for a library book, the This
/// book heading, the status, Use global (dimmed: the book follows the global template) and the
/// editor labelled "Book prompt template", its status as its description, and the placeholders.
#[test]
fn a11y_reading_settings_panel() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let cover = centre_of(&rt, &format!("cover-{id}"));
    click(&mut rt, cover);
    testing::choose_typography(
        &mut rt,
        ook_core::Typography {
            font_size: 75,
            ..ook_core::Typography::default()
        },
    );
    open_panel(&mut rt);
    run_out(&mut rt);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/reading_settings_panel.json",
        &crate::a11y_json(&rt),
    );
}

/// The panel over a loose book's page (#203, #204), which has no This book group (#249): the page
/// under the panel stays in the golden, The Red-Headed League's first page.
#[test]
fn a11y_reading_settings_panel_over_a_loose_book() {
    let mut rt = league(testing::services());
    open_panel(&mut rt);
    run_out(&mut rt);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/reading_settings_panel_loose_book.json",
        &crate::a11y_json(&rt),
    );
}

/// Whether Rune still needs `Cargo.toml`'s `rune-runtime-a11y` workaround (#417): with a screen
/// reader on, opening the Theme list inside the panel fails Rune's assertion that its sticky nodes
/// are sorted. That profile override turns the assertion off, and the test then passes whatever Rune
/// does, so put it back on:
///
/// ```sh
/// cargo test --config 'profile.dev.package.rune-runtime-a11y.debug-assertions=true' \
///     -p ook-ui --test app -- --ignored rune_gap_theme_list
/// ```
///
/// It panics at `6069225`. Once it passes, drop the override and this test's `ignore`.
#[test]
#[ignore = "Rune's bug: run by hand at a Rune bump, with the assertion on"]
fn rune_gap_theme_list_opens_with_a_screen_reader() {
    let mut rt = league(testing::services());
    let mut reader = rune::AccessibilityLink::new();
    reader.activate();
    let mut frames = |rt: &mut Rt| {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            reader.service(rt, "Ook");
        }
    };
    frames(&mut rt);
    open_panel(&mut rt);
    frames(&mut rt);
    let trigger = centre_of(&rt, "theme-trigger");
    tap(&mut rt, trigger);
    frames(&mut rt);
    assert!(
        rt.presented("theme-option-night").is_some(),
        "the Theme list isn't open"
    );
}

/// A theme change's span on the Mac (#203, for #207's device reading): from the Theme option's
/// release to the first frame that draws the page on screen in the new theme, with each step
/// from the `testing` hook (`Book::theme_change_timings`). Three runs of Day → Night and Night →
/// Sepia on The Red-Headed League's first page, a library book (so the save is a real one), as
/// `just perf` prints them. Gates nothing.
#[test]
#[ignore = "timing: `just perf`"]
fn theme_change_timing() {
    for run in 1..=3 {
        let library = TestLibrary::new();
        let id = library.seed_fixture("pg1661.epub");
        let mut rt = testing::headless(library.services(), (800.0, 600.0), 2.0);
        settle(&mut rt);
        let cover = centre_of(&rt, &format!("cover-{id}"));
        click(&mut rt, cover);
        testing::jump_to(&mut rt, 3);
        settle(&mut rt);
        for theme in [Theme::Night, Theme::Sepia] {
            pick(&mut rt, theme);
            let t = rt.state.book().unwrap().theme_change_timings();
            assert_eq!(t.theme, theme);
            let release = t.release.expect("the release");
            let ms = |at: Option<std::time::Instant>, what: &str| {
                let at = at.unwrap_or_else(|| panic!("no {what} instant"));
                format!("{what} {:.1}", (at - release).as_secs_f64() * 1e3)
            };
            println!(
                "theme_change run {run} → {theme:?}: whole {:.1} ms; steps (ms from release): {}, {}, {}, {}, {}, {}",
                (t.frame.expect("the frame") - release).as_secs_f64() * 1e3,
                ms(t.saved, "saved"),
                ms(t.kit, "kit"),
                ms(t.raster_received, "raster asked"),
                ms(t.rastered, "rastered"),
                ms(t.drawn_taken, "drawn taken"),
                ms(t.frame, "frame"),
            );
        }
    }
}
