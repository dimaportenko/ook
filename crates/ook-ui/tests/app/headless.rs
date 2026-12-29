//! `ook_ui::app` under Rune's headless runtime (#21 Q4): the highest seam in the system.
//! If headless frames can't run on a CI runner, these become local-only (see ci.yml).

use ook_ui::Services;
use ook_ui::testing::{self, settle};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

fn runtime(services: Services) -> Runtime<ook_ui::State> {
    let mut rt = testing::headless(services, (800.0, 600.0), 2.0);
    settle(&mut rt);
    rt
}

/// The macOS titlebar band the headless runtime reports (Rune's default window has traffic
/// lights): the chrome starts below it.
const BAND: f32 = 28.0;
/// The chrome's height: the page starts below it (#198). A 44 pt button in 6 pt of rim and padding
/// either side (#339), in every window.
fn chrome(_height: f32) -> f32 {
    56.0
}

/// The page's size in a macOS window of `size`: the window less the band and the chrome.
fn page_size((w, h): (f32, f32)) -> (f32, f32) {
    (w, h - BAND - chrome(h))
}

fn first_page_text(rt: &Runtime<ook_ui::State>) -> &str {
    &rt.state.book().expect("a book").pages()[0].text
}

/// A book with no stored position opens on its cover, the first spine document, now that a
/// cover page draws (#182, the user's decision 6 on #180): pg1661's is an SVG wrapping one JPEG.
#[test]
fn opens_on_its_cover() {
    let rt = runtime(testing::services());
    let book = rt.state.book().expect("a book");
    assert_eq!(book.spine_index(), Some(0));
    let page = &book.pages()[0];
    assert!(page.text.is_empty(), "the cover has no text: {:?}", page.text);
    let [image] = &page.images[..] else {
        panic!("one image: {:?}", page.images);
    };
    assert!(image.block);

    // The page fills the view below the chrome and its raster is at the window's scale.
    let ([_, _, w, h], _) = rt.presented("page-0").expect("the first page is on screen");
    assert_eq!((w, h), page_size((800.0, 600.0)));
    let first = book.spot().expect("a page landed");
    assert_eq!(book.pixels(first).expect("page 1 is drawn").size(), (1600, 1032));
}

#[test]
fn spine_opens_that_document() {
    let rt = runtime(Services {
        spine: Some(3),
        ..testing::services()
    });
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3));
    assert!(first_page_text(&rt).contains("THE RED-HEADED LEAGUE"));
}

fn press(rt: &mut Runtime<ook_ui::State>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt);
}

/// The page on screen as "N of M" in its chapter, from the page's own label ("Page N of M in this
/// chapter": these books are never counted, #360). The folio's words are `counting.rs`' business.
fn label(rt: &Runtime<ook_ui::State>) -> String {
    let page = rt.state.book().and_then(|b| b.spot()).expect("a page").page;
    let tree = rt.accessibility_tree();
    let key = format!("page-{page}");
    let label = (tree.nodes.iter())
        .find(|(_, n)| n.author_id() == Some(key.as_str()))
        .and_then(|(_, n)| n.label())
        .expect("the page on screen is labelled");
    let words = label.strip_prefix("Page ").expect("\"Page …\"");
    words
        .strip_suffix(" in this chapter")
        .expect("the chapter's numbers")
        .to_string()
}

/// The page drawn over the view, by its index in the chapter, with no safe-area insets.
fn shown(rt: &Runtime<ook_ui::State>) -> usize {
    shown_at(rt, 0.0)
}

/// The page drawn over the view, by its index in the chapter: the one mounted page whose left
/// edge is at `left`, the safe area's left inset (its neighbours sit a page width either side).
fn shown_at(rt: &Runtime<ook_ui::State>, left: f32) -> usize {
    let count = rt.state.book().expect("a book").pages().len();
    let on_screen: Vec<usize> = (0..count)
        .filter(|i| rt.presented(&format!("page-{i}")).is_some_and(|([x, ..], _)| x == left))
        .collect();
    assert_eq!(on_screen.len(), 1, "one page covers the view: {on_screen:?}");
    on_screen[0]
}

/// The Red-Headed League: a chapter long enough to turn through.
fn league() -> (Runtime<ook_ui::State>, usize) {
    let rt = runtime(Services {
        spine: Some(3),
        ..testing::services()
    });
    let count = rt.state.book().expect("a book").pages().len();
    assert!(count > 5, "the chapter has {count} pages");
    (rt, count)
}

#[test]
fn key_turns_forward_and_back() {
    let (mut rt, count) = league();
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));

    for key in [Key::Right, Key::PageDown] {
        press(&mut rt, key, false);
    }
    press(&mut rt, Key::Text(" ".into()), false);
    assert_eq!((shown(&rt), label(&rt)), (3, format!("4 of {count}")));

    press(&mut rt, Key::Left, false);
    press(&mut rt, Key::PageUp, false);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    press(&mut rt, Key::Text(" ".into()), true);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));
}

fn click(rt: &mut Runtime<ook_ui::State>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn edge_click_turns() {
    let (mut rt, count) = league();
    // The view is 800 pt wide: the outer 160 pt either side turn, in the margin or on the text.
    click(&mut rt, 790.0, 300.0);
    // The last char of page 2's first full line.
    let text = rt.state.book().unwrap().pages()[1].text.clone();
    let (x, y) = text
        .match_indices('\n')
        .filter_map(|(end, _)| text[..end].trim_end().char_indices().last())
        .map(|(at, _)| char_centre(&rt, at))
        .find(|&(x, _)| x > 700.0)
        .expect("a full line");
    click(&mut rt, x, y);
    assert_eq!((shown(&rt), label(&rt)), (2, format!("3 of {count}")));
    click(&mut rt, 10.0, 590.0);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

/// A finger tap, as a phone sends it: touch, not mouse (#32: mouse-only tests missed device
/// behaviour).
fn tap(rt: &mut Runtime<ook_ui::State>, x: f32, y: f32) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

#[test]
fn edge_tap_turns() {
    let (mut rt, count) = league();
    // The view is 800 pt wide: the outer 160 pt either side turn, on the text too.
    tap(&mut rt, 790.0, 300.0);
    tap(&mut rt, 700.0, 100.0);
    assert_eq!((shown(&rt), label(&rt)), (2, format!("3 of {count}")));
    tap(&mut rt, 10.0, 590.0);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    // The centre does nothing (#198): no turn.
    for x in [170.0, 400.0, 630.0] {
        tap(&mut rt, x, 300.0);
    }
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    tap(&mut rt, 10.0, 300.0);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));
    assert!(!rt.animating, "a tap turn's slide comes to rest");
}

/// A mouse press and release at the same point in the window, with the window at `down` (its
/// top-left in screen points) on the press and at `up` on the release: a drag of the macOS
/// title bar, where the pointer moves with the window (#78). The window moves the way a host
/// moves it, so the app hears of it through the stage's `on_screen_layout`, a frame later.
fn click_while_window_moves(rt: &mut Runtime<ook_ui::State>, (x, y): (f32, f32), down: [f32; 2], up: [f32; 2]) {
    rt.set_window_origin((down[0], down[1]));
    rt.frame(0.05);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.05);
    rt.set_window_origin((up[0], up[1]));
    rt.frame(0.05);
    rt.pointer_move(x, y);
    rt.frame(0.05);
    rt.pointer_up(x, y);
    settle(rt);
}

/// #78: a press and a release at the same window point on the page, with the window moved
/// between them, is a move, not a click: no turn. The same click with the window still turns.
/// Since #198 the band the system drags the window by sits above the chrome, off the page, so a
/// still click there turns nothing either.
#[test]
fn click_that_moved_the_window_does_nothing() {
    let (mut rt, count) = league();
    rt.set_native_titlebar_band(BAND);
    click_while_window_moves(&mut rt, (790.0, 12.0), [400.0, 200.0], [400.0, 200.0]);
    assert_eq!(shown(&rt), 0, "a still click in the band turned");
    click_while_window_moves(&mut rt, (790.0, 300.0), [400.0, 200.0], [400.0, 200.0]);
    assert_eq!(
        (shown(&rt), label(&rt)),
        (1, format!("2 of {count}")),
        "a still click turns"
    );

    // Along x only, along y only, and along both: a move on either axis is a move.
    for up in [[700.0, 200.0], [400.0, 360.0], [700.0, 360.0]] {
        for (x, y) in [(10.0, 100.0), (790.0, 100.0), (10.0, 300.0), (790.0, 590.0)] {
            click_while_window_moves(&mut rt, (x, y), [400.0, 200.0], up);
            assert_eq!(
                (shown(&rt), label(&rt)),
                (1, format!("2 of {count}")),
                "a window move to {up:?} from ({x}, {y}) turned"
            );
        }
    }

    // The next still click turns again: nothing of the move is left over.
    click_while_window_moves(&mut rt, (10.0, 100.0), [700.0, 360.0], [700.0, 360.0]);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));
}

/// ADR-0005 rule 2: a sequence that's cancelled means nothing. A touch the system takes and a
/// mouse press Escape cancels, released where they went down in an edge zone, neither turn.
#[test]
fn cancelled_sequence_is_nothing() {
    let (mut rt, count) = league();
    rt.touch(1, TouchPhase::Started, 790.0, 300.0, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Cancelled, 790.0, 300.0, 0.05);
    settle(&mut rt);
    assert_eq!(shown(&rt), 0, "a cancelled touch turned");

    rt.pointer_move(790.0, 300.0);
    rt.pointer_down(790.0, 300.0);
    rt.frame(0.05);
    press(&mut rt, Key::Escape, false);
    rt.pointer_up(790.0, 300.0);
    settle(&mut rt);
    assert_eq!(shown(&rt), 0, "a click Escape cancelled turned");

    // The next tap, somewhere else, turns: nothing of the cancelled ones is left over.
    tap(&mut rt, 700.0, 500.0);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

/// Opens spine item `spine` and settles: the chapter, its neighbours and the mounted rasters.
fn at_spine(spine: usize) -> Runtime<ook_ui::State> {
    runtime(Services {
        spine: Some(spine),
        ..testing::services()
    })
}

/// Turns forward to the current chapter's last page, one key press at a time, each press's
/// layouts and rasters settled but not its slide: the slides add up and settle once at the end.
fn to_last_page(rt: &mut Runtime<ook_ui::State>) {
    let count = rt.state.book().expect("a book").pages().len();
    for _ in 1..count {
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        testing::settle_workers(rt);
    }
    settle(rt);
    assert_eq!(rt.state.book().unwrap().current(), count - 1);
}

/// The text anchor of the current page's first char: what a turn onto it commits. It restates
/// `Chapter::anchor_of` on purpose, from the page's own segments, as the spec's definition.
fn first_char(book: &ook_ui::Book) -> ook_core::TextAnchor {
    let s = &book.pages()[book.current()].segments[0];
    ook_core::TextAnchor {
        path: s.path.to_vec(),
        offset: s.source.start,
    }
}

#[test]
fn turn_forward_across_chapter_lands_on_first_page() {
    // A Scandal in Bohemia's last page, then on: The Red-Headed League's first.
    let mut rt = at_spine(2);
    to_last_page(&mut rt);
    press(&mut rt, Key::Right, false);

    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(3), 0));
    assert!(first_page_text(&rt).contains("THE RED-HEADED LEAGUE"));
    assert_eq!(label(&rt), format!("1 of {count}"));
    let position = book.position().expect("a turn commits the reading position");
    assert_eq!((position.spine_index, &position.anchor), (3, &first_char(book)));
}

#[test]
fn turn_back_across_chapter_lands_on_last_page() {
    let mut rt = at_spine(3);
    click(&mut rt, 10.0, 300.0);

    // The end of A Scandal in Bohemia.
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(2), count - 1));
    assert!(book.pages()[count - 1].text.contains("honourable title of the woman"));
    assert_eq!(label(&rt), format!("{count} of {count}"));
    let position = book.position().unwrap();
    assert_eq!((position.spine_index, &position.anchor), (2, &first_char(book)));
}

#[test]
fn turn_into_unlaid_neighbour_completes() {
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::gated_services()
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    to_last_page(&mut rt);
    let last = shown(&rt);
    let before = rt.state.book().unwrap().position().cloned();

    // The turns are taken, but the next chapter isn't laid out: the old page stays.
    press(&mut rt, Key::Right, false);
    press(&mut rt, Key::Right, false);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(3), last));
    assert_eq!(book.position().cloned(), before);

    // Once it is, they add up: the second page of the next chapter, its first char committed.
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(4), 1));
    let position = book.position().unwrap();
    assert_eq!((position.spine_index, &position.anchor), (4, &first_char(book)));
    assert!(!rt.animating);

    // One turn alone lands on the chapter's first page and commits the chapter start.
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::gated_services()
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    to_last_page(&mut rt);
    press(&mut rt, Key::Right, false);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(4), 0));
    assert!(first_page_text(&rt).contains("A CASE OF IDENTITY"));
    let position = book.position().unwrap();
    assert_eq!(
        (position.spine_index, &position.anchor),
        (4, &ook_core::TextAnchor::default())
    );
}

#[test]
fn mounted_pages_span_the_boundary() {
    let mut rt = at_spine(2);
    to_last_page(&mut rt);
    let book = rt.state.book().unwrap();
    let last = book.current();
    let spot = |spine_index, page| ook_core::Spot { spine_index, page };
    assert_eq!(
        book.mounted(),
        [
            spot(2, last - 2),
            spot(2, last - 1),
            spot(2, last),
            spot(3, 0),
            spot(3, 1)
        ]
    );
    // The next chapter's first pages are drawn before any turn reaches them, one page to the
    // right of the current one.
    for page in [0, 1] {
        assert_eq!(book.pixels(spot(3, page)).map(|p| p.size()), Some((1600, 1032)));
    }
    assert_eq!(rt.presented("page-3-0").map(|(r, _)| r[0]), Some(800.0));
}

// #12 changed slice 1's `no_turn_past_chapter_ends`: a chapter's ends are turned across now, and
// only the book's stop a turn.
#[test]
fn no_turn_past_book_ends() {
    // The cover: one blank page, with nothing before it.
    let mut rt = at_spine(0);
    assert_eq!(rt.state.book().unwrap().pages().len(), 1);
    press(&mut rt, Key::Left, false);
    click(&mut rt, 10.0, 300.0);
    assert_eq!(
        (rt.state.book().unwrap().spine_index(), label(&rt)),
        (Some(0), "1 of 1".into())
    );

    // The licence: past its last page, in one burst of keys.
    let mut rt = at_spine(14);
    let count = rt.state.book().unwrap().pages().len();
    for _ in 0..count + 3 {
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }
    settle(&mut rt);
    let at_end = (Some(14), count - 1, format!("{count} of {count}"));
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt), label(&rt)), at_end);
    click(&mut rt, 790.0, 300.0);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt), label(&rt)), at_end);
}

/// Runs `seconds` of virtual time at 60 Hz, asserting the app asks for no frame on any of them:
/// nothing is moving and no wake is scheduled.
fn assert_still_for(rt: &mut Runtime<ook_ui::State>, seconds: f64) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "a still page asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

#[test]
fn not_animating_on_still_page() {
    let (mut rt, _) = league();
    assert_still_for(&mut rt, 10.0);
}

/// A turn slides (#135), and once `settle` has waited the slide out nothing is left asking for
/// frames.
#[test]
fn not_animating_after_turn() {
    let (mut rt, _) = league();
    press(&mut rt, Key::Right, false);
    assert!(!rt.animating, "a key turn's slide comes to rest");
    click(&mut rt, 790.0, 300.0);
    assert!(!rt.animating, "an edge click turn's slide comes to rest");
    assert_still_for(&mut rt, 1.0);
}

/// The centre of the char at byte `at` of the current page's text, in window points.
fn char_centre(rt: &Runtime<ook_ui::State>, at: usize) -> (f32, f32) {
    let book = rt.state.book().expect("a book");
    let page = &book.pages()[book.current()];
    let [x, y, w, h] = page.rects[page.text[..at].chars().count()];
    let [ox, oy] = testing::page_origin(rt);
    (ox + x + w * 0.5, oy + y + h * 0.5)
}

/// A mouse drag from `from` to `to`, in ten steps.
fn drag(rt: &mut Runtime<ook_ui::State>, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(0.05);
    travel(rt, (x0, y0), (x1, y1));
    rt.pointer_up(x1, y1);
    rt.frame(1.0 / 60.0);
}

/// A held mouse button moving from `from` to `to`, in ten steps.
fn travel(rt: &mut Runtime<ook_ui::State>, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        rt.frame(1.0 / 60.0);
    }
}

/// The Red-Headed League's text blocks as the source has them (whitespace collapsed, `<br/>`
/// as `'\n'`), straight from the block tree rather than from any page.
fn league_blocks() -> Vec<String> {
    let book = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub")).expect("the fixture opens");
    let bytes = book.content_document(3).expect("spine item 3");
    let document = ook_layout::ContentDocument {
        href: &book.spine()[3],
        bytes: &bytes,
    };
    let tree = ook_layout::ReaderEngine::new()
        .blocks(document, &book, &ook_core::Typography::default())
        .expect("the chapter parses");
    tree.text_blocks().iter().map(|b| b.text.clone()).collect()
}

#[test]
fn drag_selection_across_blocks_reads_source_text() {
    let (mut rt, _) = league();
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let from = text.find("Holmes pulled").unwrap();
    let to = text.find("Very much").unwrap() + "Very much".len() - 1;
    // From a hair left of the first char's centre to a hair right of the last one's.
    let (x0, y0) = char_centre(&rt, from);
    let (x1, y1) = char_centre(&rt, to);
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));

    let blocks = league_blocks();
    let start = &blocks[1][blocks[1].find("Holmes pulled").unwrap()..];
    let end = &blocks[4][..blocks[4].find("Very much").unwrap() + "Very much".len()];
    let expected = format!("{start}\n{}\n{}\n{end}", blocks[2], blocks[3]);
    // Rune's selection string: blocks joined by one newline, the soft wraps dropped.
    assert_eq!(copy(&mut rt).as_deref(), Some(expected.as_str()));
}

/// Cmd-C through the app's key handlers, as the window sends it: the clipboard write it asks
/// for, if any.
fn copy(rt: &mut Runtime<ook_ui::State>) -> Option<String> {
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    rt.copy_request.as_ref().map(|w| w.content().text().to_owned())
}

/// A word hyphenated at a line end (#160) copies whole: the drawn hyphen isn't page text, the
/// soft hyphen parley broke at never reaches it, and the line break there is a soft wrap, which
/// copy drops. The Time Machine's chapter 1 at the headless window, under Standard Ebooks' own
/// `hyphens: auto`; a mouse drag from the word's first char on one line to its last on the next.
#[test]
fn copy_of_hyphenated_word_is_whole() {
    let mut rt = runtime(Services {
        spine: Some(2),
        ..ook_ui::Services::new(ook_testkit::fixture("se-the-time-machine.epub"))
    });
    let text = first_page_text(&rt).to_owned();
    let page = &rt.state.book().expect("a book").pages()[0];
    // A soft wrap between two letters: a word broken across the lines.
    let wrap = *page
        .soft_breaks
        .iter()
        .find(|&&b| text[..b].ends_with(char::is_alphabetic) && text[b + 1..].starts_with(char::is_alphabetic))
        .expect("a hyphenated line end on the first page");
    let from = text[..wrap].rfind(|c: char| !c.is_alphabetic()).map_or(0, |i| i + 1);
    let to = wrap
        + 1
        + text[wrap + 1..]
            .find(|c: char| !c.is_alphabetic())
            .expect("the word ends");
    let word = format!("{}{}", &text[from..wrap], &text[wrap + 1..to]);
    let last = text[..to].char_indices().next_back().expect("a char").0;
    let (x0, y0) = char_centre(&rt, from);
    let (x1, y1) = char_centre(&rt, last);
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));
    assert_eq!(copy(&mut rt).as_deref(), Some(word.as_str()));
    assert!(word.len() > 6 && word.chars().all(char::is_alphabetic), "{word:?}");
}

/// As in a browser, a drag that starts in the page margin selects from the nearest text (#47:
/// a press even 1.3 pt off the first glyph landed on the page and selected nothing).
#[test]
fn drag_from_margin_selects_from_nearest_text() {
    let (mut rt, _) = league();
    let blocks = league_blocks();
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    // Paragraph 1's first line, from halfway into the left margin.
    let (x0, y0) = char_centre(&rt, text.find("I had called").unwrap());
    let to = text.find("Very much").unwrap() + "Very much".len() - 1;
    let (x1, y1) = char_centre(&rt, to);
    drag(&mut rt, (x0 * 0.5, y0), (x1 + 3.0, y1));

    let end = &blocks[4][..blocks[4].find("Very much").unwrap() + "Very much".len()];
    let expected = format!("{}\n{}\n{}\n{end}", blocks[1], blocks[2], blocks[3]);
    assert_eq!(copy(&mut rt).as_deref(), Some(expected.as_str()));
}

/// A drag that starts in the gap between two blocks selects from the nearer one.
#[test]
fn drag_from_block_gap_selects_from_nearer_block() {
    let (mut rt, _) = league();
    let book = rt.state.book().unwrap();
    let page = &book.pages()[0];
    let text = page.text.clone();
    // In window points.
    let [ox, oy] = testing::page_origin(&rt);
    let rect = |at: usize| {
        let [x, y, w, h] = page.rects[text[..at].chars().count()];
        [ox + x, oy + y, w, h]
    };
    // The gap between the heading's last line and paragraph 1's first.
    let heading_end = text.find("LEAGUE").unwrap();
    let [_, top, _, height] = rect(heading_end);
    let below_heading = top + height;
    let paragraph = text.find("I had called").unwrap();
    let [left, above_paragraph, ..] = rect(paragraph);
    assert!(
        above_paragraph - below_heading > 8.0,
        "a gap of {}",
        above_paragraph - below_heading
    );

    // Just below the heading, right of it, back to the start of "LEAGUE".
    let (x, y) = char_centre(&rt, heading_end);
    drag(&mut rt, (600.0, below_heading + 2.0), (x - 3.0, y));
    assert_eq!(rt.selected_text().as_deref(), Some("LEAGUE"));

    // Just above paragraph 1, a little left of its indented first glyph, to the end of "I had
    // called". (Far out in the margin, Rune takes the nearest line by distance, which is the
    // unindented second line.)
    let to = paragraph + "I had called".len() - 1;
    let (x, y) = char_centre(&rt, to);
    drag(&mut rt, (left - 4.0, above_paragraph - 2.0), (x + 3.0, y));
    assert_eq!(rt.selected_text().as_deref(), Some("I had called"));
}

/// The mean colour of a rect (window points) of the current page as drawn: its raster with any
/// selection highlight over it.
fn mean_rgb(rt: &mut Runtime<ook_ui::State>, [x, y, rw, rh]: [f32; 4]) -> [f32; 3] {
    // The capture is the page's own, from its top-left.
    let [ox, oy] = testing::page_origin(rt);
    let (x, y) = (x - ox, y - oy);
    let page = format!("page-{}", rt.state.book().unwrap().current());
    let pixels = rt.capture_subtree_pixels(&page).expect("the page draws");
    let (w, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    // The window's scale is 2.
    let (mut sum, mut n) = ([0.0f32; 3], 0.0);
    for py in (y * 2.0) as usize..((y + rh) * 2.0) as usize {
        for px in (x * 2.0) as usize..((x + rw) * 2.0) as usize {
            let i = (py * w as usize + px) * 4;
            for c in 0..3 {
                sum[c] += rgba[i + c] as f32;
            }
            n += 1.0;
        }
    }
    sum.map(|s| s / n)
}

/// A selection shows on the page: the theme's highlight, over the raster (#32: Rune's default,
/// white at 20%, only faded the ink on white paper).
#[test]
fn selection_highlight_shows_on_the_page() {
    let (mut rt, _) = league();
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let from = text.find("Holmes pulled").unwrap();
    let to = from + "Holmes pulled".len() - 1;
    let ((x0, y0), (x1, y1)) = (char_centre(&rt, from), char_centre(&rt, to));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));
    assert_eq!(rt.selected_text().as_deref(), Some("Holmes pulled"));

    // The selected words' line box, inset from the ends of the drag.
    let [_, top, _, height] = rt.state.book().unwrap().pages()[0].rects[text[..from].chars().count()];
    let top = top + testing::page_origin(&rt)[1];
    let [r, g, b] = mean_rgb(&mut rt, [x0 + 2.0, top + 1.0, x1 - x0 - 4.0, height - 2.0]);
    // Paper and ink are greys: the highlight tints the words plainly blue.
    assert!(
        b - r > 40.0 && b - g > 10.0,
        "selected words are rgb({r:.0}, {g:.0}, {b:.0})"
    );
}

#[test]
fn edge_drag_selects_and_keys_still_turn() {
    let (mut rt, count) = league();
    // "last" ends the chapter's first full line, in the right edge zone (x > 640).
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let at = text.find("of last").unwrap() + "of ".len();
    let ((x0, y0), (x1, y1)) = (char_centre(&rt, at), char_centre(&rt, at + "las".len()));
    assert!(x0 > 640.0, "the word starts at x = {x0}");
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));
    assert_eq!(rt.selected_text().as_deref(), Some("last"));
    assert_eq!(shown(&rt), 0, "a drag in an edge zone selects; it doesn't turn");

    // With a selection on the page, the arrows still turn.
    press(&mut rt, Key::Right, false);
    press(&mut rt, Key::Text(" ".into()), false);
    assert_eq!((shown(&rt), label(&rt)), (2, format!("3 of {count}")));
    press(&mut rt, Key::Left, false);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

/// ADR-0005 rule 6: Shift with an arrow extends the selection and never turns; a plain arrow
/// turns. That holds after a mouse drag, with nothing focused (a press never focuses the page,
/// #84), and with the page focused by Shift+Tab (#86). Shift+Tab passes the folio on its way
/// there (#363), and focusing it takes the drag's selection, so the page's caret starts at its
/// start: Shift+→ extends from there.
#[test]
fn shift_arrows_extend_the_selection_and_plain_arrows_turn() {
    let (mut rt, count) = league();
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let from = text.find("Holmes pulled").unwrap();
    let to = from + "Holmes pulled".len() - 1;
    let ((x0, y0), (x1, y1)) = (char_centre(&rt, from), char_centre(&rt, to));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));
    press(&mut rt, Key::Right, true);
    assert_eq!(copy(&mut rt).as_deref(), Some("Holmes pulled "));
    assert_eq!(focus(&rt), None, "the drag focused the page");
    assert_eq!(shown(&rt), 0, "Shift+→ turned");

    // Shift+Tab: the page is the last Tab stop but the folio (#363), after the chrome's buttons
    // (#198). Focusing a button takes the selection, so Shift+Tab, which from nothing passes the
    // folio on its way to the page, no longer keeps a mouse drag's selection (#363's deviation:
    // the folio is the last stop, by the ticket): the caret browsing starts at the page's start.
    press(&mut rt, Key::Tab, true);
    assert_eq!(focus(&rt), Some("folio"), "Shift+Tab first lands on the folio");
    press(&mut rt, Key::Tab, true);
    assert_eq!(focus(&rt), Some("page-0"), "Shift+Tab focuses the page");
    press(&mut rt, Key::Right, true);
    press(&mut rt, Key::Right, true);
    let from_start: String = text.chars().take(2).collect();
    assert_eq!(copy(&mut rt), Some(from_start), "extends from the page's start");
    assert_eq!(shown(&rt), 0, "Shift+→ turned");
    press(&mut rt, Key::Right, false);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

/// The element holding keyboard focus.
fn focus(rt: &Runtime<ook_ui::State>) -> Option<&str> {
    rt.presented_focus_key()
}

/// Presses Tab until the page on screen has focus: the chrome's buttons come before it (#198).
fn tab_to_page(rt: &mut Runtime<ook_ui::State>) {
    for _ in 0..5 {
        press(rt, Key::Tab, false);
        if focus(rt).is_some_and(|k| k.starts_with("page-")) {
            return;
        }
    }
    panic!("Tab never reached the page: focus is on {:?}", focus(rt));
}

/// The way into the page is Tab (a press never focuses it, #84), so Tab and Shift+Tab reach the
/// page on screen and never the hidden neighbours the strip keeps either side of it (#86). The
/// chrome's buttons come before it, as they read before it (#198), and the folio after it (#363).
#[test]
fn tab_reaches_only_the_page_on_screen() {
    // The Red-Headed League's first page: the previous chapter's last pages are mounted before
    // it in the strip, and its next pages after it.
    let cycle = [
        "chrome-close",
        "chrome-settings",
        "chrome-toc",
        "chrome-ask-ai",
        "page-0",
        // The scrubber's button, after the page (#363).
        "folio",
    ];
    for shift in [false, true] {
        let (mut rt, _) = league();
        let mut seen = Vec::new();
        for _ in 0..12 {
            press(&mut rt, Key::Tab, shift);
            seen.push(focus(&rt).unwrap_or("nothing").to_owned());
        }
        let mut expected: Vec<&str> = cycle.iter().chain(&cycle).copied().collect();
        if shift {
            expected.reverse();
        }
        assert_eq!(seen, expected, "Tab with shift {shift}");
    }
}

/// A turn moves the focused page's focus to the page now on screen, inside a chapter and across
/// a boundary, and so does a resize's re-layout, so Tab and the caret keys stay on the page the
/// reader sees (#86).
#[test]
fn focus_follows_the_page_on_screen_across_turns() {
    // A Scandal in Bohemia, turned to its last page and on into The Red-Headed League.
    let mut rt = at_spine(2);
    tab_to_page(&mut rt);
    assert_eq!(focus(&rt), Some("page-0"));
    press(&mut rt, Key::Right, false);
    assert_eq!(focus(&rt), Some("page-1"), "after a turn forward");
    press(&mut rt, Key::Left, false);
    assert_eq!(focus(&rt), Some("page-0"), "after a turn back");
    to_last_page(&mut rt);
    let last = rt.state.book().unwrap().current();
    assert_eq!(focus(&rt), Some(format!("page-{last}").as_str()));
    press(&mut rt, Key::Right, false);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3));
    assert_eq!(focus(&rt), Some("page-0"), "after a turn across the boundary");
    // Tab goes on to the folio, never to a hidden neighbour, and back.
    press(&mut rt, Key::Tab, false);
    assert_eq!(focus(&rt), Some("folio"), "Tab after the turns");
    press(&mut rt, Key::Tab, true);
    assert_eq!(focus(&rt), Some("page-0"), "Shift+Tab after the turns");

    // A resize lays the chapter out again, onto the page holding the reading position.
    for _ in 0..5 {
        press(&mut rt, Key::Right, false);
    }
    rt.set_viewport((420.0, 520.0), 2.0);
    for _ in 0..12 {
        rt.frame(0.05);
        settle(&mut rt);
    }
    let here = rt.state.book().unwrap().current();
    assert_ne!(here, 5, "the resize kept the page index");
    assert_eq!(focus(&rt), Some(format!("page-{here}").as_str()), "after a resize");

    // A turn into a chapter not laid out yet: the focus moves once it lands.
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::gated_services()
        },
        (800.0, 600.0),
        2.0,
    );
    settle(&mut rt);
    tab_to_page(&mut rt);
    to_last_page(&mut rt);
    press(&mut rt, Key::Right, false);
    testing::open_gate(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(4));
    assert_eq!(focus(&rt), Some("page-0"), "after an awaited landing");
}

/// Page `page` shows the char `anchor` names.
fn assert_holds(book: &ook_ui::Book, page: usize, anchor: &ook_core::TextAnchor) {
    assert!(
        book.pages()[page]
            .segments
            .iter()
            .any(|s| *s.path == *anchor.path && s.source.contains(&anchor.offset)),
        "page {} doesn't hold {anchor}",
        page + 1
    );
}

#[test]
fn resize_keeps_anchor() {
    // The Red-Headed League with its neighbours laid out, and the gate closed again so that the
    // resize lays out only this chapter until the test says.
    let mut rt = testing::headless(
        Services {
            spine: Some(3),
            ..testing::gated_services()
        },
        (800.0, 600.0),
        2.0,
    );
    testing::open_gate(&mut rt);
    settle(&mut rt);
    testing::close_gate(&mut rt);
    for _ in 0..5 {
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }
    settle(&mut rt);
    let book = rt.state.book().expect("a book");
    let position = book
        .position()
        .expect("opening and turns set the reading position")
        .clone();
    let laid_out = book.pages().len();
    assert_eq!(shown(&rt), 5);

    // A drag-resize: a new size every 50 ms, never pausing for 150 ms. The old page stays,
    // at its old size, and nothing is laid out again.
    for size in [
        (760.0, 590.0),
        (680.0, 570.0),
        (600.0, 550.0),
        (500.0, 530.0),
        (420.0, 520.0),
    ] {
        rt.set_viewport(size, 2.0);
        rt.frame(0.05);
        settle(&mut rt);
        assert_eq!(shown(&rt), 5, "at {size:?}");
        assert_eq!(
            rt.presented("page-5").map(|(r, _)| (r[2], r[3])),
            Some(page_size((800.0, 600.0)))
        );
        assert_eq!(rt.state.book().unwrap().pages().len(), laid_out, "laid out mid-resize");
    }
    rt.frame(0.1);
    settle(&mut rt);
    assert_eq!(shown(&rt), 5, "laid out before the resize paused for 150 ms");

    // Then it pauses: one layout, at the last size, on the page holding the same first char.
    rt.frame(0.06);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    let page = shown(&rt);
    // Smaller pages: the same text is further into the chapter.
    assert!(page > 5 && count > laid_out, "page {} of {count}", page + 1);
    assert_eq!(
        rt.presented(&format!("page-{page}")).map(|(r, _)| (r[2], r[3])),
        Some(page_size((420.0, 520.0)))
    );
    assert_holds(book, page, &position.anchor);
    assert_eq!(label(&rt), format!("{} of {count}", page + 1));
    // Re-pagination never rewrites the reading position.
    assert_eq!(book.position(), Some(&position));

    // A turn back across the boundary before the previous chapter is laid out at the new size
    // waits for it, rather than landing on the page count it had before; then it lands on its
    // last page, at the new size.
    for _ in 0..page {
        press(&mut rt, Key::Left, false);
    }
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(3), 0));
    press(&mut rt, Key::Left, false);
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(3), 0));
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(2), count - 1));
    assert!(book.pages()[count - 1].text.contains("honourable title of the woman"));
    assert_eq!(
        rt.presented(&format!("page-{}", count - 1)).map(|(r, _)| (r[2], r[3])),
        Some(page_size((420.0, 520.0)))
    );
}

/// A re-layout that reaches the next chapter before the one it left: a turn back across the
/// boundary waits for the previous chapter at the new size, rather than landing on the page count
/// it had at the old size.
#[test]
fn turn_after_relayout_awaits_stale_neighbour() {
    let mut rt = testing::headless(
        Services {
            spine: Some(4),
            ..testing::gated_services()
        },
        (800.0, 600.0),
        2.0,
    );
    testing::open_gate(&mut rt);
    settle(&mut rt);
    press(&mut rt, Key::Left, false);
    assert_eq!(rt.state.book().unwrap().spine_index(), Some(3));

    // The resize lays out only chapter 4 again (the gate holds the rest back).
    testing::close_gate(&mut rt);
    rt.set_viewport((420.0, 520.0), 2.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt.frame(0.2);
    settle(&mut rt);

    press(&mut rt, Key::Right, false);
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(4), 0));
    press(&mut rt, Key::Left, false);
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(4), 0));

    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(3), count - 1));
    assert!(
        book.pages()[count - 1].text.contains("Gustave Flaubert"),
        "{}",
        book.pages()[count - 1].text
    );
    assert_eq!(
        rt.presented(&format!("page-{}", count - 1)).map(|(r, _)| (r[2], r[3])),
        Some(page_size((420.0, 520.0)))
    );
}

/// An iPhone's view in portrait and landscape, in points, at its scale of 3.
const PORTRAIT: (f32, f32) = (390.0, 844.0);
const LANDSCAPE: (f32, f32) = (844.0, 390.0);
/// A Dynamic Island iPhone's safe-area insets (top, right, bottom, left), in points: the status
/// bar and island over the top and the home indicator under the bottom in portrait. In
/// landscape iOS reports the sensor housing's inset on both sides, whichever side it's on, and
/// the home indicator's at the bottom.
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
const LANDSCAPE_INSETS: [f32; 4] = [0.0, 59.0, 21.0, 59.0];
const NO_INSETS: [f32; 4] = [0.0; 4];

/// Rotates the phone to `size` with the safe-area `insets` (top, right, bottom, left) it
/// reports there: the old page stays until the resize debounce (150 ms) passes, then the chapter
/// is laid out once at the new size. Returns the page shown after.
fn rotate(rt: &mut Runtime<ook_ui::State>, size: (f32, f32), insets: [f32; 4]) -> usize {
    let left = insets[3];
    // The page on screen sits at the old safe area's left edge.
    let old_left = testing::page_origin(rt)[0];
    let (before, laid_out) = (shown_at(rt, old_left), rt.state.book().unwrap().pages().len());
    rt.set_viewport(size, 3.0);
    rt.set_safe_area(insets);
    // Two 60 Hz ticks: one lays the view out at its new size, the next runs its layout
    // handler, which starts the debounce.
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt.frame(0.1);
    settle(rt);
    assert_eq!(shown_at(rt, left), before, "the old page stays during the debounce");
    assert_eq!(
        rt.state.book().unwrap().pages().len(),
        laid_out,
        "laid out mid-debounce"
    );
    rt.frame(0.1);
    settle(rt);
    let page = shown_at(rt, left);
    assert_eq!(
        rt.presented(&format!("page-{page}")).map(|(r, _)| r),
        Some(page_rect(size, insets))
    );
    page
}

/// The rect (x, y, width, height) of a view of `size` inside the safe-area `insets`.
fn safe_rect((w, h): (f32, f32), [top, right, bottom, left]: [f32; 4]) -> [f32; 4] {
    [left, top, w - left - right, h - top - bottom]
}

/// The page's rect on an iPhone (no titlebar band) of `size` with the safe-area `insets`: the
/// safe area below the chrome (#198).
fn page_rect(size: (f32, f32), insets: [f32; 4]) -> [f32; 4] {
    let [x, y, w, h] = safe_rect(size, insets);
    [x, y + chrome(size.1), w, h - chrome(size.1)]
}

/// The app on an iPhone in portrait at its scale of 3, with no safe-area insets yet, not
/// settled: the headless runtime reports the macOS host's traffic lights, which an iPhone hasn't.
fn phone(services: Services) -> Runtime<ook_ui::State> {
    let mut rt = testing::headless(services, PORTRAIT, 3.0);
    rt.set_titlebar_inset(0.0);
    rt
}

#[test]
fn rotation_keeps_anchor() {
    let mut rt = phone(Services {
        spine: Some(3),
        ..testing::services()
    });
    settle(&mut rt);
    for _ in 0..10 {
        tap(&mut rt, 380.0, 400.0);
    }
    let book = rt.state.book().unwrap();
    let (portrait_pages, position) = (book.pages().len(), book.position().unwrap().clone());
    assert_eq!(shown(&rt), 10);

    // Landscape: shorter pages, so the same text is further into the chapter, on the page
    // holding the anchor.
    let page = rotate(&mut rt, LANDSCAPE, NO_INSETS);
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert!(page > 10 && count > portrait_pages, "page {} of {count}", page + 1);
    assert_holds(book, page, &position.anchor);
    assert_eq!(label(&rt), format!("{} of {count}", page + 1));
    assert_eq!(book.position(), Some(&position));

    // And back: the same layout as before, so the same page.
    assert_eq!(rotate(&mut rt, PORTRAIT, NO_INSETS), 10);
    assert_eq!(label(&rt), format!("11 of {portrait_pages}"));
    assert_eq!(rt.state.book().unwrap().position(), Some(&position));
}

/// Whether `inner` (x, y, width, height) lies inside `outer`.
fn inside([x, y, w, h]: [f32; 4], [ox, oy, ow, oh]: [f32; 4]) -> bool {
    x >= ox && y >= oy && x + w <= ox + ow && y + h <= oy + oh
}

/// The Day paper's darkest channel: what [`darkest`] reads over plain paper.
fn day_paper() -> u8 {
    let [r, g, b] = ook_core::Theme::Day.colors().0;
    r.min(g).min(b)
}

/// The smallest of any channel over a rect (window points) of the whole view as drawn, at scale
/// 3: [`day_paper`] where it's all Day paper, lower wherever ink or another colour shows.
fn darkest(rt: &mut Runtime<ook_ui::State>, rect: [f32; 4]) -> u8 {
    darkest_run(rt, rect, 1)
}

/// [`darkest`] over the averages of each `run` pixels along a row, rounded: grain evens out, and
/// anything drawn there still shows.
fn darkest_run(rt: &mut Runtime<ook_ui::State>, [x, y, rw, rh]: [f32; 4], run: usize) -> u8 {
    let pixels = rt.capture_subtree_pixels("book").expect("the view draws");
    let (w, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    let mut min = u8::MAX;
    for py in (y * 3.0) as usize..((y + rh) * 3.0) as usize {
        let row = &rgba[(py * w as usize + (x * 3.0) as usize) * 4..][..(rw * 3.0) as usize * 4];
        for pixels in row.chunks(run * 4) {
            for channel in 0..3 {
                let sum: usize = pixels.iter().skip(channel).step_by(4).map(|&v| v as usize).sum();
                let n = pixels.len() / 4;
                min = min.min(((sum + n / 2) / n) as u8);
            }
        }
    }
    min
}

/// Shadows are drawn plain, without the grain Rune adds by default (#440). Read off the setting: a
/// headless capture dithers whatever it says.
#[test]
fn shadows_are_not_dithered() {
    assert!(!phone(testing::services()).dither());
}

/// On the iPhone the chrome and the page sit inside the safe areas (#63): the page is laid out at
/// the view minus the insets and the chrome (#198), its text and folio sit inside them, the paper
/// fills the strips under the system UI, and a change of insets is a resize that keeps the
/// reading position.
#[test]
fn safe_area_insets_the_page() {
    let mut rt = phone(Services {
        spine: Some(3),
        ..testing::services()
    });
    rt.set_safe_area(PORTRAIT_INSETS);
    settle(&mut rt);
    let safe = safe_rect(PORTRAIT, PORTRAIT_INSETS);
    let book = rt.state.book().unwrap();
    let page = &book.pages()[0];
    assert_eq!(
        [page.width, page.height],
        [390.0, 751.0 - chrome(PORTRAIT.1)],
        "laid out at the view minus the insets and the chrome"
    );
    assert_eq!(
        rt.presented("page-0").map(|(r, _)| r),
        Some(page_rect(PORTRAIT, PORTRAIT_INSETS))
    );
    let (bar, _) = rt.presented("chrome").expect("the chrome");
    assert_eq!(bar[1], safe[1], "the chrome starts at the safe area's top");
    // Char rects are in page points: offset them by the page's origin on screen.
    let ([px, py, ..], _) = rt.presented("page-0").expect("the first page");
    let first = page.rects[0];
    assert!(
        inside([px + first[0], py + first[1], first[2], first[3]], safe),
        "the first char {first:?} sits under the system UI"
    );
    let (folio, _) = rt.presented("page-label").expect("the folio");
    assert!(inside(folio, safe), "the folio {folio:?} sits outside {safe:?}");
    // The status bar's and home indicator's strips are plain paper, but for the faint top of the
    // chrome group's soft shadow just above it (#318 §2: 4 %, 12 pt): no text, no control.
    assert_eq!(darkest(&mut rt, [0.0, 0.0, 390.0, 59.0 - 12.0]), day_paper());
    // Rune's headless capture dithers the shadow whatever `App::dither` says (the window doesn't), so
    // each 96 px along a row are averaged first (#440).
    let shadow = day_paper().abs_diff(darkest_run(&mut rt, [0.0, 47.0, 390.0, 12.0], 96));
    assert!(shadow <= 6, "only a shadow: {shadow}");
    assert_eq!(darkest(&mut rt, [0.0, 844.0 - 34.0, 390.0, 34.0]), day_paper());

    for _ in 0..4 {
        tap(&mut rt, 380.0, 400.0);
    }
    assert_eq!(shown_at(&rt, PORTRAIT_INSETS[3]), 4);
    let position = rt.state.book().unwrap().position().unwrap().clone();

    // Landscape (the housing's inset on both sides): the page is inset on both sides and from the home
    // indicator, and still holds the same text.
    let page = rotate(&mut rt, LANDSCAPE, LANDSCAPE_INSETS);
    let book = rt.state.book().unwrap();
    assert_holds(book, page, &position.anchor);
    assert_eq!(book.position(), Some(&position));
    let (folio, _) = rt.presented("page-label").expect("the folio");
    assert!(
        inside(folio, safe_rect(LANDSCAPE, LANDSCAPE_INSETS)),
        "the folio {folio:?}"
    );
    assert_eq!(darkest(&mut rt, [0.0, 0.0, 59.0, 390.0]), day_paper());
    assert_eq!(darkest(&mut rt, [844.0 - 59.0, 0.0, 59.0, 390.0]), day_paper());
    // The edge zones are the page's, inside the insets: 620 pt is in the centre of a page that
    // spans 59 to 785 pt, so a tap there doesn't turn.
    tap(&mut rt, 620.0, 200.0);
    assert_eq!(rt.state.book().unwrap().position(), Some(&position), "it turned");

    // Back to portrait: the same layout as before, so the same page.
    assert_eq!(rotate(&mut rt, PORTRAIT, PORTRAIT_INSETS), 4);
    assert_eq!(rt.state.book().unwrap().position(), Some(&position));
}

/// What iOS's memory warning runs (#43): the hook `app()` registers, through the runtime the
/// way `RuneView` calls it.
fn memory_warning(rt: &mut Runtime<ook_ui::State>) {
    rt.update_if(ook_ui::on_memory_warning);
}

/// Each mounted page's raster bytes, by spot.
fn mounted_rasters(rt: &Runtime<ook_ui::State>) -> Vec<(ook_core::Spot, Vec<u8>)> {
    let book = rt.state.book().expect("a book");
    book.mounted()
        .into_iter()
        .map(|spot| {
            let pixels = book.pixels(spot).unwrap_or_else(|| panic!("{spot:?} is drawn"));
            (spot, pixels.to_rgba().expect("rgba").2)
        })
        .collect()
}

#[test]
fn memory_warning_keeps_mounted_pages() {
    let (mut rt, count) = league();
    for _ in 0..4 {
        press(&mut rt, Key::Right, false);
    }
    let before = mounted_rasters(&rt);
    assert_eq!(before.len(), 5, "pages 3 to 7 are mounted");
    let laid_out = rt.state.book().unwrap().pages().as_ptr();

    memory_warning(&mut rt);
    rt.frame(0.0);

    let book = rt.state.book().unwrap();
    // Nothing to lay out or draw again: the pages on screen are the ones already drawn.
    assert!(!book.busy(), "a memory warning asked the worker for pages");
    assert_eq!(book.pages().as_ptr(), laid_out, "the chapter was laid out again");
    assert_eq!(mounted_rasters(&rt), before);
    assert_eq!((shown(&rt), label(&rt)), (4, format!("5 of {count}")));
    assert_still_for(&mut rt, 1.0);
}

#[test]
fn turn_after_memory_warning_draws_its_pages() {
    let (mut rt, _) = league();
    // The chapter's first three pages (the previous chapter's last two are mounted too).
    let first: Vec<_> = (mounted_rasters(&rt).into_iter())
        .filter(|(spot, _)| spot.spine_index == 3)
        .take(3)
        .collect();
    // Pages 1 to 3 leave the mounted five, then the warning drops the worker's glyph cache.
    for _ in 0..5 {
        press(&mut rt, Key::Right, false);
    }
    memory_warning(&mut rt);

    // Back to page 3: pages 1 and 2 are drawn again, on a rebuilt cache, as they were before.
    for _ in 0..3 {
        press(&mut rt, Key::Left, false);
    }
    assert_eq!(shown(&rt), 2);
    let again = mounted_rasters(&rt);
    assert_eq!(again[..3], first[..], "pages 1 to 3 drawn after the warning");
}

/// The chrome's chapter label as drawn, or `None` while the chrome is hidden.
fn chapter_label(rt: &Runtime<ook_ui::State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("chapter-label"))
        .and_then(|e| e.text)
}

/// #198: the book opens with the chrome shown, and a tap or click in the centre (between the edge
/// zones) does nothing: no turn, no chrome hidden, no page moved or laid out again, nothing
/// drawing after. Edge taps and keys still turn, and the chrome stays.
#[test]
fn centre_tap_does_nothing_and_the_chrome_stays() {
    let (mut rt, count) = league();
    assert_eq!(
        chapter_label(&rt).as_deref(),
        Some("II. THE RED-HEADED LEAGUE"),
        "the book opens with the chrome shown"
    );
    let laid_out = rt.state.book().unwrap().pages().as_ptr();
    let page = rt.presented("page-0").map(|(r, _)| r);

    type Press = fn(&mut Runtime<ook_ui::State>, f32, f32);
    for (how, press, x) in [
        ("tap", tap as Press, 400.0),
        ("tap", tap, 170.0),
        ("click", click, 630.0),
    ] {
        press(&mut rt, x, 300.0);
        assert_eq!(
            (shown(&rt), label(&rt)),
            (0, format!("1 of {count}")),
            "a centre {how} at {x}"
        );
        assert!(chapter_label(&rt).is_some(), "a centre {how} at {x} hid the chrome");
        assert_eq!(
            rt.presented("page-0").map(|(r, _)| r),
            page,
            "a centre {how} moved the page"
        );
        assert!(!rt.animating, "a centre {how} at {x} left something drawing");
    }

    // Keys and edge taps still turn, and the chrome stays.
    press(&mut rt, Key::Right, false);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    tap(&mut rt, 10.0, 300.0);
    assert_eq!((shown(&rt), label(&rt)), (0, format!("1 of {count}")));
    tap(&mut rt, 790.0, 300.0);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
    assert!(chapter_label(&rt).is_some());
    assert_eq!(rt.state.book().unwrap().pages().as_ptr(), laid_out, "laid out again");
}

/// The chrome is a band across the top of the safe area, on the paper, and its controls are a
/// group of glass in it (#318 §5): the flat composite of the theme's tint over the paper, with no
/// blur (decision 5 on #318: the band is over paper alone, so a page turn runs none). The label is
/// drawn in the ink, and so are its glyphs: the colours are decided, not Rune's
/// (CODING_STANDARDS.md).
#[test]
fn chrome_is_a_flat_glass_group_on_the_paper() {
    let mut rt = phone(Services {
        spine: Some(3),
        // The dev stamp's muted text sits in the group's glass, along its bottom.
        build_stamp: None,
        ..testing::services()
    });
    rt.set_safe_area(PORTRAIT_INSETS);
    settle(&mut rt);
    let safe = safe_rect(PORTRAIT, PORTRAIT_INSETS);
    let (bar, _) = rt.presented("chrome").expect("the chrome is on screen");
    assert_eq!(
        [bar[0], bar[1], bar[2]],
        [safe[0], safe[1], safe[2]],
        "across the top of the safe area"
    );
    let (close, _) = rt.presented("chrome-close").expect("the close button");
    let mid = bar[1] + bar[3] * 0.5;
    // Beside the group, the band's own paper.
    // Beside the group, the band's own paper (at its edge, past the group's soft shadow).
    let beside = [bar[0], mid - 4.0, 1.0, 8.0];
    assert!(day_paper().abs_diff(darkest(&mut rt, beside)) <= 1, "the band's paper");
    // In the group, right of Close: the Day tint (#FFFFFF at 0x9C) over the paper, no blur.
    let flat = crate::theme::flat_glass(ook_core::Theme::Day);
    let shot = rt.capture_subtree_pixels("book").expect("the view draws");
    let (w, _, rgba) = shot.to_rgba().expect("CPU pixels");
    let at = |x: f32, y: f32| {
        let i = (((y * 3.0) as usize) * w as usize + (x * 3.0) as usize) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let glass = at(close[0] + close[2] + 1.5, mid);
    assert!(
        (0..3).all(|c| glass[c].abs_diff(flat[c]) <= 2),
        "the group's glass is {glass:?}, not the flat composite {flat:?}"
    );
    let blurred: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.backdrop_blur > 0.0 && e.rect[1] < bar[1] + bar[3])
        .map(|e| e.path)
        .collect();
    assert!(blurred.is_empty(), "the chrome blurs: {blurred:?}");
    // The label is drawn in the ink, and so are the Close and ToC glyphs.
    let ([lx, ly, lw, lh], _) = rt.presented("chapter-label").expect("the label");
    assert!(darkest(&mut rt, [lx, ly, lw, lh]) < 80, "the label's ink");
    assert!(darkest(&mut rt, close) < 120, "the close glyph");
    let (toc, _) = rt.presented("chrome-toc").expect("the ToC button");
    assert!(darkest(&mut rt, toc) < 120, "the ToC glyph");
    // A keyboard's ring round Close, 2 pt with a 3 pt gap, isn't cut off by the page below the
    // band (#318 §3: "no clipped ring"): the chrome paints over the page's top margin.
    press(&mut rt, Key::Tab, false);
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.presented_focus_key(), Some("chrome-close"));
    let shot = rt.capture_subtree_pixels("book").expect("the view draws");
    let (w, _, rgba) = shot.to_rgba().expect("CPU pixels");
    let below = close[1] + close[3] + 4.0;
    let i = (((below * 3.0) as usize) * w as usize + ((close[0] + close[2] * 0.5) * 3.0) as usize) * 4;
    let accent = ook_core::Theme::Day.accent();
    assert!(
        (0..3).all(|c| rgba[i + c].abs_diff(accent[c]) <= 24),
        "the ring under Close is {:?}, not the accent",
        &rgba[i..i + 3]
    );
}

/// A dev build shows the commit it was built from, small and muted, in the chrome (#89): the
/// user reads it in the running app, not in a terminal. Drawn in grey, not the label's ink; the
/// ToC button keeps its place right of it; the stamp sits under the label (#283); a release build (no stamp) draws none.
#[test]
fn chrome_shows_the_build_stamp_in_dev_builds_only() {
    let open = |services: Services| {
        let mut rt = testing::headless(
            Services {
                spine: Some(3),
                ..services
            },
            PORTRAIT,
            3.0,
        );
        rt.set_safe_area(PORTRAIT_INSETS);
        rt.set_titlebar_inset(0.0);
        settle(&mut rt);
        rt
    };
    let stamp_text = |rt: &Runtime<ook_ui::State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("build-stamp"))
            .and_then(|e| e.text)
    };

    let mut rt = open(testing::services());
    assert_eq!(stamp_text(&rt).as_deref(), Some(testing::STAMP));
    let (rect, _) = rt.presented("build-stamp").expect("the stamp is on screen");
    let (bar, _) = rt.presented("chrome").expect("the chrome");
    let (toc, _) = rt.presented("chrome-toc").expect("the ToC button");
    assert!(
        rect[1] >= bar[1] && rect[1] + rect[3] <= bar[1] + bar[3],
        "inside the bar"
    );
    assert!(rect[0] + rect[2] <= toc[0], "left of the ToC button");
    let ink = darkest(&mut rt, rect);
    assert!((100..220).contains(&ink), "drawn muted, not in the label's ink: {ink}");

    let rt = open(Services {
        build_stamp: None,
        ..testing::services()
    });
    assert!(chapter_label(&rt).is_some());
    assert_eq!(stamp_text(&rt), None, "a release build shows no stamp");
}

/// The left edge of the leftmost trailing chrome button: any `chrome-*` element but the bar and
/// Close, so a button added later is held to the label's clearance too.
fn first_trailing_button(rt: &Runtime<ook_ui::State>) -> f32 {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("chrome-") && k != "chrome-close" && k != "chrome-group")
        .filter_map(|k| rt.presented(&k).map(|(r, _)| r[0]))
        .fold(f32::MAX, f32::min)
}

/// The chrome's label (#283, #287, #318 §5) between Close and the trailing buttons, in a group
/// 94 % of the band wide (capped at 1050) and centred on it. A label that fits is centred on the
/// bar exactly (the page's centre line, not between the buttons: Close alone leads, Aa, ToC and
/// Ask AI trail, all four 44 pt round buttons, #339). One that doesn't fills the room between the
/// buttons, and only then is cut short. So on the narrowest iPhone (320 pt) and a narrow Mac
/// window the long "II. THE RED-HEADED LEAGUE" shows more than the ~72 pt #287 found, and never
/// runs under a button. A dev build's stamp doesn't move it.
#[test]
fn chapter_label_is_centred_when_it_fits_and_gets_the_room_when_it_doesnt() {
    // (name, size, titlebar, whether the label fits centred)
    let sizes = [
        ("wide Mac window", (1280.0, 800.0), 28.0, true),
        ("iPad", (834.0, 1194.0), 0.0, true),
        ("Mac window", (800.0, 600.0), 28.0, true),
        ("iPhone", PORTRAIT, 0.0, false),
        ("narrowest iPhone", (320.0, 568.0), 0.0, false),
        ("narrow Mac window", (360.0, 500.0), 28.0, false),
    ];
    let open = |size, titlebar, stamp| {
        let mut rt = testing::headless(
            Services {
                spine: Some(3),
                build_stamp: stamp,
                ..testing::services()
            },
            size,
            // Geometry in points: 1× draws the pages a quarter as big.
            1.0,
        );
        rt.set_titlebar_inset(titlebar);
        settle(&mut rt);
        rt
    };
    for (name, size, titlebar, centred) in sizes {
        let rt = open(size, titlebar, Some(testing::STAMP));
        let ([bx, _, bw, _], _) = rt.presented("chrome").expect("the chrome");
        let ([lx, _, lw, _], _) = rt.presented("chapter-label").expect("the label");
        let (close, _) = rt.presented("chrome-close").expect("Close");
        let (ask, _) = rt.presented("chrome-ask-ai").expect("Ask AI");
        let bar_centre = bx + bw / 2.0;
        // The group runs from Close's leading end to Ask AI's trailing end, less the rim and the
        // padding at each (#339).
        let ([gx, _, group, _], _) = rt.presented("chrome-group").expect("the group");
        assert!(
            gx < close[0] && ask[0] + ask[2] < gx + group,
            "{name}: the group is inside its buttons"
        );
        assert!(
            (group - (bw * 0.94).min(1050.0)).abs() <= 0.5 && (gx + group / 2.0 - bar_centre).abs() <= 0.5,
            "{name}: the group is {group} pt from {gx} in a {bw} pt band"
        );
        if centred {
            assert!(
                (lx + lw / 2.0 - bar_centre).abs() <= 0.5,
                "{name}: the label's centre {} is off the bar's {bar_centre}",
                lx + lw / 2.0
            );
        }
        assert!(lx >= close[0] + close[2], "{name}: the label runs under Close");
        assert!(
            lx + lw <= first_trailing_button(&rt),
            "{name}: the label runs under a trailing button"
        );
        assert!(lw > 72.0, "{name}: the label has {lw} pt");
        // Compact (under 640 pt): 3 pt gaps and a 14 pt label; else 8 and 15 (#318 §5).
        let compact = bw < 640.0;
        let ([ax, _, aw, _], _) = rt.presented("chrome-settings").expect("Aa");
        let ([tx, ..], _) = rt.presented("chrome-toc").expect("the ToC button");
        let label_size = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("chapter-label"))
            .and_then(|e| e.text_style)
            .map(|t| t.size);
        assert_eq!(
            (tx - (ax + aw), label_size),
            if compact { (3.0, Some(14.0)) } else { (8.0, Some(15.0)) },
            "{name}: the gap and the label's size"
        );
        // Ask AI is an icon button like Aa and the ToC's, at every width (#339).
        assert_eq!(
            (ask[2], ask[3], rt.presented("chrome-ask-ai-words").is_some()),
            (44.0, 44.0, false),
            "{name}: Ask AI"
        );
        let a11y = crate::a11y_json(&rt);
        let node = a11y_node(&a11y, "chrome-ask-ai").expect("Ask AI is accessible");
        assert_eq!(node["name"], "Ask AI", "{name}: {node}");
        if name == "Mac window" {
            let plain = open(size, titlebar, None);
            assert_eq!(
                plain.presented("chapter-label").map(|(r, _)| r),
                rt.presented("chapter-label").map(|(r, _)| r),
                "the stamp moved the label"
            );
        }
    }
}

/// The chrome's label is the ToC's for the chapter on screen, else "Chapter N of M" (#59), and
/// it follows every landing: a turn across a boundary and a ToC jump.
#[test]
fn chapter_label_follows_toc() {
    let rt = runtime(Services {
        spine: Some(0),
        ..testing::services()
    });
    assert_eq!(chapter_label(&rt).as_deref(), Some("Chapter 1 of 15"), "on the cover");

    let mut rt = tall(Services {
        spine: Some(2),
        ..testing::services()
    });
    assert_eq!(chapter_label(&rt).as_deref(), Some("I. A SCANDAL IN BOHEMIA"));
    to_last_page(&mut rt);
    press(&mut rt, Key::Right, false);
    assert_eq!(chapter_label(&rt).as_deref(), Some("II. THE RED-HEADED LEAGUE"));
    let far = entry(&rt, "VII. THE ADVENTURE OF THE BLUE CARBUNCLE", None);
    pick(&mut rt, far);
    assert_eq!(
        chapter_label(&rt).as_deref(),
        Some("VII. THE ADVENTURE OF THE BLUE CARBUNCLE")
    );
}

/// An EPUB 2 of two short chapters whose package names no ToC: a book with no ToC entries.
fn book_without_toc() -> &'static [u8] {
    use std::io::Write;
    let chapter = |title: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body><h1>{title}</h1><p>Some text.</p></body></html>"#
        )
    };
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">no-toc</dc:identifier><dc:title>No ToC</dc:title><dc:language>en</dc:language></metadata><manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#.to_owned(),
        ),
        ("one.xhtml", chapter("One")),
        ("two.xhtml", chapter("Two")),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, body) in files {
        zip.start_file(name, stored).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    Box::leak(zip.finish().unwrap().into_inner().into_boxed_slice())
}

/// A book with no ToC entries gets no ToC button: it's never offered an empty list (#58).
#[test]
fn no_toc_button_without_entries() {
    let rt = runtime(Services::compiled_in(book_without_toc()));
    let book = rt.state.book().unwrap();
    assert!(book.toc().is_empty());
    assert!(matches!(book.status(), ook_ui::Status::Ready), "{:?}", book.status());
    assert_eq!(chapter_label(&rt).as_deref(), Some("Chapter 1 of 2"));
    assert!(rt.presented("chrome-close").is_some());
    assert!(rt.presented("chrome-toc").is_none(), "a ToC button with no ToC");
    // Two trailing buttons: the label is still on the bar's centre line, clear of Aa (#283).
    let ([bx, _, bw, _], _) = rt.presented("chrome").expect("the chrome");
    let ([lx, _, lw, _], _) = rt.presented("chapter-label").expect("the label");
    assert!(
        (lx + lw / 2.0 - (bx + bw / 2.0)).abs() <= 0.5,
        "the label is off the bar's centre"
    );
    let aa = rt.presented("chrome-settings").expect("Aa").0[0];
    assert!(lx + lw <= aa, "the label runs under Aa");
}

/// An EPUB 3 whose stylesheet hides blocks: all the text of its first spine document (a title
/// page), and the block before the first heading of its second.
fn book_hiding_blocks() -> &'static [u8] {
    use std::io::Write;
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">hidden-block</dc:identifier><dc:title>Hidden block</dc:title><dc:language>en</dc:language></metadata><manifest><item id="css" href="css/book.css" media-type="text/css"/><item id="title" href="text/title.xhtml" media-type="application/xhtml+xml"/><item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="title"/><itemref idref="one"/></spine></package>"#,
        ),
        ("OEBPS/css/book.css", ".hidden { display: none }"),
        (
            "OEBPS/text/title.xhtml",
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Title</title><link rel="stylesheet" href="../css/book.css"/></head><body><h1 class="hidden">Hidden Block</h1></body></html>"#,
        ),
        (
            "OEBPS/text/one.xhtml",
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title><link rel="stylesheet" href="../css/book.css"/></head><body><p class="hidden">A hidden note.</p><h2>A Heading</h2><p>Some text.</p><h3>Another Heading</h3><p>More text.</p></body></html>"#,
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, body) in files {
        zip.start_file(name, stored).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    Box::leak(zip.finish().unwrap().into_inner().into_boxed_slice())
}

/// The node in an accessibility tree whose name is `name`.
fn a11y_named<'a>(tree: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
    if tree["name"] == name {
        return Some(tree);
    }
    let children = tree.as_array().or(tree["children"].as_array()).into_iter().flatten();
    children.into_iter().find_map(|c| a11y_named(c, name))
}

/// #156: the worker gives heading levels by text-block index, from the parse that lays the pages
/// out (#174), under the book's stylesheets: a block the book hides shifts neither, and
/// VoiceOver's headings stay on the headings.
#[test]
fn headings_follow_author_display_none() {
    let rt = runtime(Services {
        spine: Some(1),
        ..Services::compiled_in(book_hiding_blocks())
    });
    let tree = crate::a11y_json(&rt);
    assert!(
        a11y_named(&tree, "A hidden note.").is_none(),
        "the hidden block is on the page"
    );
    for (name, role, level) in [
        ("A Heading", "heading", Some(2)),
        ("Some text.", "paragraph", None),
        ("Another Heading", "heading", Some(3)),
        ("More text.", "paragraph", None),
    ] {
        let node = a11y_named(&tree, name).unwrap_or_else(|| panic!("no node named {name:?}: {tree}"));
        assert_eq!(node["role"], role, "{node}");
        assert_eq!(node["level"].as_u64(), level, "{node}");
    }
}

/// #174: laying a chapter out parses and cascades it once, heading levels included: no second
/// pass for them, which cost Eliot's longest chapter 43–46 ms on the iPhone (#161).
#[test]
fn a_lay_out_parses_its_chapter_once() {
    let (rt, _) = league();
    let parses = testing::parses_per_layout(&rt);
    let mut laid: Vec<usize> = parses.iter().map(|&(spine, _)| spine).collect();
    laid.sort_unstable();
    assert_eq!(laid, [2, 3, 4], "the focus window's layouts: {parses:?}");
    assert!(parses.iter().all(|&(_, n)| n == 1), "parses per layout: {parses:?}");
}

/// The bar takes presses between its controls: a near miss of close, above the left edge zone,
/// neither turns nor hides the chrome nor closes the book. Keys still turn.
#[test]
fn press_on_chrome_bar_does_nothing() {
    let (mut rt, count) = league();
    let ([x, y, w, h], _) = rt.presented("chrome-close").expect("the close button");
    let (px, py) = (x + w + 10.0, y + h * 0.5);
    assert!(px < 800.0 * 0.2, "the press at x = {px} is above the left edge zone");
    press(&mut rt, Key::Right, false);
    tap(&mut rt, px, py);
    click(&mut rt, px, py);
    assert_eq!(
        (shown(&rt), label(&rt)),
        (1, format!("2 of {count}")),
        "a press on the bar turned"
    );
    assert!(chapter_label(&rt).is_some(), "a press on the bar hid the chrome");
    assert_eq!(rt.shell_request, None);
    assert!(rt.state.book().is_some(), "a press on the bar closed the book");
    press(&mut rt, Key::Right, false);
    assert_eq!((shown(&rt), label(&rt)), (2, format!("3 of {count}")));
}

/// Frames (at 60 Hz) for rune-kit's colour springs to land: an IconButton's press feedback or a
/// row's hover fill. They take about 0.35 s (21 frames); 0.5 s leaves a margin.
const PRESS_FEEDBACK_FRAMES: usize = 30;

/// Nothing draws at rest with the chrome shown, or with the ToC open below it.
#[test]
fn not_animating_with_chrome_and_toc() {
    let (mut rt, _) = league();
    assert!(chapter_label(&rt).is_some());
    assert_still_for(&mut rt, 10.0);
    open_toc(&mut rt);
    // The ToC button's press feedback runs out first.
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("toc-list").is_some());
    assert_still_for(&mut rt, 10.0);
}

/// The current page as drawn is exactly its raster: no caret and no selection over it.
fn assert_page_is_its_raster(rt: &mut Runtime<ook_ui::State>, after: &str) {
    let book = rt.state.book().unwrap();
    let raster = book.pixels(book.spot().unwrap()).expect("the page is drawn");
    let (_, _, raster) = raster.to_rgba().expect("CPU pixels");
    let page = format!("page-{}", book.current());
    let drawn = rt.capture_subtree_pixels(&page).expect("the page draws");
    let (_, _, drawn) = drawn.to_rgba().expect("CPU pixels");
    if drawn != raster {
        let differ = raster.chunks(4).zip(drawn.chunks(4)).filter(|(a, b)| a != b).count();
        panic!("after {after}, {differ} pixels of the page aren't its raster (a caret?)");
    }
}

/// A tap or click on the page, in the centre or an edge zone, leaves no caret on it, and the app
/// draws nothing more once it lands (#84: a centre tap focused the page, whose caret blinked at
/// 2 Hz, 20 frames per 10 s on the iPhone).
#[test]
fn page_press_leaves_no_caret() {
    let (mut rt, _) = league();
    // The page's top margin, just below the chrome.
    let margin = testing::page_origin(&rt)[1] + 10.0;
    type Press = fn(&mut Runtime<ook_ui::State>, f32, f32);
    let presses: [(&str, Press, f32, f32); 6] = [
        ("a centre tap on the text", tap, 400.0, 300.0),
        ("a centre tap in the top margin", tap, 400.0, margin),
        ("a centre click on the text", click, 400.0, 300.0),
        ("a centre click in the top margin", click, 400.0, margin),
        ("an edge tap", tap, 790.0, 300.0),
        ("an edge click", click, 10.0, 300.0),
    ];
    for (after, press, x, y) in presses {
        press(&mut rt, x, y);
        assert_page_is_its_raster(&mut rt, after);
        assert_still_for(&mut rt, 1.0);
    }
}

/// Closing the ToC, whichever way, leaves no caret on the page and nothing drawing.
#[test]
fn closing_toc_leaves_no_caret() {
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::services()
    });
    type Close = fn(&mut Runtime<ook_ui::State>);
    let closes: [(&str, Close); 3] = [
        ("Escape", |rt| press(rt, Key::Escape, false)),
        ("a tap outside", |rt| tap(rt, 790.0, 1000.0)),
        ("picking an entry", |rt| {
            let current = entry(rt, "II. THE RED-HEADED LEAGUE", None);
            let (x, y) = centre_of(rt, &format!("toc-{current}"));
            tap(rt, x, y);
        }),
    ];
    for (after, close) in closes {
        open_toc(&mut rt);
        close(&mut rt);
        assert!(rt.presented("toc-list").is_none(), "{after} closes the ToC");
        // The ToC button's press feedback runs out first.
        for _ in 0..PRESS_FEEDBACK_FRAMES {
            rt.frame(1.0 / 60.0);
        }
        assert_page_is_its_raster(&mut rt, after);
        assert_still_for(&mut rt, 1.0);
    }
}

/// A selection, made by a mouse drag or a long press, shows no blinking caret: once it's made
/// the app draws nothing. Clearing it with a click leaves no caret either.
#[test]
fn selection_draws_no_blinking_caret() {
    let (mut rt, _) = league();
    let text = rt.state.book().unwrap().pages()[0].text.clone();
    let from = text.find("Holmes pulled").unwrap();
    let to = from + "Holmes pulled".len() - 1;
    let ((x0, y0), (x1, y1)) = (char_centre(&rt, from), char_centre(&rt, to));
    drag(&mut rt, (x0 - 3.0, y0), (x1 + 3.0, y1));
    assert_eq!(copy(&mut rt).as_deref(), Some("Holmes pulled"));
    assert_still_for(&mut rt, 1.0);

    // In the bottom margin, beside the folio's button (#362), in the page's centre.
    click(&mut rt, 200.0, 590.0);
    assert_page_is_its_raster(&mut rt, "a click clearing the selection");
    assert_still_for(&mut rt, 1.0);

    // A long press on a word selects it (Rune's 0.5 s), as on the phone.
    let (x, y) = char_centre(&rt, text.find("pulled").unwrap() + 2);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    rt.touch(1, TouchPhase::Ended, x, y, 0.75);
    settle(&mut rt);
    assert_eq!(copy(&mut rt).as_deref(), Some("pulled"));
    assert_still_for(&mut rt, 1.0);
}

/// The centre of the element keyed `key` as presented, in window points.
fn centre_of(rt: &Runtime<ook_ui::State>, key: &str) -> (f32, f32) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen"));
    (x + w * 0.5, y + h * 0.5)
}

/// Opens the ToC with a tap on its button.
fn open_toc(rt: &mut Runtime<ook_ui::State>) {
    let (x, y) = centre_of(rt, "chrome-toc");
    tap(rt, x, y);
    assert!(rt.presented("toc-list").is_some(), "the ToC opened");
}

/// The index of the ToC entry labelled `label`, after the entry labelled `after` if given (pg1661
/// has two "I." entries: a story's and its first section's).
fn entry(rt: &Runtime<ook_ui::State>, label: &str, after: Option<&str>) -> usize {
    let toc = rt.state.book().expect("a book").toc();
    let from = after.map_or(0, |a| {
        toc.iter().position(|e| e.label == a).expect("the entry before") + 1
    });
    from + (toc[from..].iter().position(|e| e.label == label)).unwrap_or_else(|| panic!("no entry {label}"))
}

/// Opens the ToC and taps entry `index`.
fn pick(rt: &mut Runtime<ook_ui::State>, index: usize) {
    open_toc(rt);
    let (x, y) = centre_of(rt, &format!("toc-{index}"));
    tap(rt, x, y);
    assert!(rt.presented("toc-list").is_none(), "picking an entry closes the ToC");
}

/// A runtime as tall as the macOS window, so the ToC's entries all fit without scrolling.
fn tall(services: Services) -> Runtime<ook_ui::State> {
    let mut rt = testing::headless(services, (800.0, 1100.0), 2.0);
    settle(&mut rt);
    rt
}

/// Picking a ToC entry jumps to it (#66): a section's `#fragment` lands on the page holding its
/// heading and commits the heading's `path:0`; a far chapter's entry lands on its first page;
/// and a jump the worker can't lay out yet waits, with turns adding up, and lands once it can.
#[test]
fn toc_jump_with_fragment() {
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::services()
    });
    let section = entry(&rt, "III.", Some("I. A SCANDAL IN BOHEMIA"));
    let fragment = rt.state.book().unwrap().toc()[section].target.clone();
    assert_eq!(fragment.spine_index, 2);
    let id = fragment.fragment.expect("the section's entry names a fragment");
    pick(&mut rt, section);
    let book = rt.state.book().unwrap();
    let page = shown(&rt);
    assert_eq!(book.spine_index(), Some(2));
    assert!(page > 0, "landed on the story's first page, not its section");
    let position = book.position().expect("a jump commits the reading position");
    assert_eq!(position.spine_index, 2);
    // The heading's own `path:0`, from the layout of the same chapter (#61).
    let chapter = chapter_at(2, page_size((800.0, 1100.0)));
    assert_eq!(Some(&position.anchor), chapter.fragment_anchor(&id).as_ref());
    assert_holds(book, page, &position.anchor);
    assert!(book.pages()[page].text.contains("III."));

    // A far chapter's entry, laid out only once it's picked: its first page, which holds its
    // heading, the entry's target.
    let far = entry(&rt, "VII. THE ADVENTURE OF THE BLUE CARBUNCLE", None);
    let target = rt.state.book().unwrap().toc()[far].target.clone();
    pick(&mut rt, far);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(8), 0));
    assert!(first_page_text(&rt).contains("BLUE CARBUNCLE"));
    let position = book.position().unwrap();
    let landing = chapter_at(8, page_size((800.0, 1100.0))).landing(target.fragment.as_deref());
    assert_eq!((position.spine_index, &position.anchor), (8, &landing));

    // With the worker held back from every chapter but the one opened, the jump waits on the
    // old page; a turn made meanwhile adds to it; it lands once the gate opens.
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::gated_services()
    });
    let page = shown(&rt);
    pick(&mut rt, far);
    press(&mut rt, Key::Right, false);
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(3), page));
    testing::open_gate(&mut rt);
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(8), 1));
    let position = book.position().unwrap();
    assert_eq!((position.spine_index, &position.anchor), (8, &first_char(book)));
}

/// A tap outside the ToC, on the page's edge zone even, or Escape closes it with no jump and no
/// turn (#58: opening it by mistake is harmless).
#[test]
fn toc_closes_without_jump_or_turn() {
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::services()
    });
    press(&mut rt, Key::Right, false);
    let at = |rt: &Runtime<ook_ui::State>| {
        let book = rt.state.book().unwrap();
        (book.spine_index(), shown(rt), book.position().cloned())
    };
    let before = at(&rt);

    open_toc(&mut rt);
    // Below the ToC (it reaches y 914 here), in the edge zone. Not in its 4 pt padding: that's the
    // surface's, and takes the press (rule 1).
    tap(&mut rt, 790.0, 1000.0);
    assert!(rt.presented("toc-list").is_none(), "a tap outside closes the ToC");
    assert_eq!(at(&rt), before, "a tap outside turned or jumped");
    assert!(chapter_label(&rt).is_some(), "the chrome stays");

    open_toc(&mut rt);
    press(&mut rt, Key::Escape, false);
    assert!(rt.presented("toc-list").is_none(), "Escape closes the ToC");
    assert_eq!(at(&rt), before, "Escape turned or jumped");

    // The cover has no ToC entry, so no row takes focus as the ToC opens: the keys still go to
    // the list, not the page.
    let mut rt = tall(Services {
        spine: Some(0),
        ..testing::services()
    });
    open_toc(&mut rt);
    press(&mut rt, Key::Right, false);
    assert_eq!(
        rt.state.book().unwrap().spine_index(),
        Some(0),
        "→ turned under the ToC"
    );
    assert!(rt.presented("toc-list").is_some(), "→ closed the ToC");
    press(&mut rt, Key::Escape, false);
    assert!(
        rt.presented("toc-list").is_none(),
        "Escape closes the ToC with no entry focused"
    );
}

/// While the ToC is open, the keys are the list's (#58): page-turn keys don't turn the page under
/// it, Down moves from the current entry to the next, and Return picks it.
#[test]
fn toc_keys_go_to_the_list() {
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::services()
    });
    let (x, y) = centre_of(&rt, "chrome-toc");
    click(&mut rt, x, y);
    assert!(rt.presented("toc-list").is_some(), "the ToC opened");
    for key in [Key::Right, Key::PageDown, Key::Text(" ".into()), Key::Left, Key::PageUp] {
        press(&mut rt, key, false);
    }
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(3), 0));
    assert!(rt.presented("toc-list").is_some(), "the ToC stays open");

    press(&mut rt, Key::Down, false);
    press(&mut rt, Key::Enter, false);
    assert!(rt.presented("toc-list").is_none(), "picking an entry closes the ToC");
    let book = rt.state.book().unwrap();
    assert_eq!((book.spine_index(), shown(&rt)), (Some(4), 0));
    assert!(first_page_text(&rt).contains("A CASE OF IDENTITY"));

    // Closed, the keys turn again.
    press(&mut rt, Key::Right, false);
    assert_eq!((rt.state.book().unwrap().spine_index(), shown(&rt)), (Some(4), 1));
}

/// On the iPhone the ToC opens inside the safe area with its current entry scrolled into view
/// and marked to accessibility, its surface glass, and every row is a 44 pt touch target (#58).
#[test]
fn toc_opens_on_current_entry() {
    // The licence, whose entry is the ToC's last: the list is taller than the safe area.
    let mut rt = phone(Services {
        spine: Some(14),
        ..testing::services()
    });
    rt.set_safe_area(PORTRAIT_INSETS);
    settle(&mut rt);
    let (x, y) = centre_of(&rt, "chrome-toc");
    tap(&mut rt, x, y);
    let count = rt.state.book().unwrap().toc().len();
    let current = count - 1;

    // Below the chrome, inside the page's part of the safe area.
    let page = page_rect(PORTRAIT, PORTRAIT_INSETS);
    let (list, _) = rt.presented("toc-content").expect("the ToC is on screen");
    assert!(inside(list, page), "the ToC {list:?} leaves the page's area {page:?}");
    let (row, _) = rt.presented(&format!("toc-{current}")).expect("the current entry");
    assert!(
        inside(row, list),
        "the current entry {row:?} is scrolled out of {list:?}"
    );
    let (first, _) = rt.presented("toc-0").expect("the first entry");
    assert!(
        !inside(first, list),
        "toc-0 is still in view: the list didn't scroll to the current entry"
    );
    for i in 0..count {
        let ([.., h], _) = rt.presented(&format!("toc-{i}")).expect("a row");
        assert!(h >= 44.0, "row {i} is {h} pt tall");
    }

    // Its surface is glass (#318 §5, decision 5): a real blur, 22 pt corners. Its look (the current
    // row's tint, a hovered row's wash) is `chrome_and_controls::toc_rows_…_hold_their_contrast`'s,
    // read at 1× (here, at 3×, the blur would cost most of the test).
    let glass = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("toc-glass"))
        .expect("the ToC's glass");
    assert_eq!((glass.backdrop_blur, glass.radius), (20.0, 22.0), "the ToC's glass");
    let a11y = crate::a11y_json(&rt);
    let node = a11y_node(&a11y, &format!("toc-{current}")).expect("the current entry is accessible");
    assert_eq!(node["current"], "location", "{node}");
}

/// The node keyed `key` in an accessibility tree.
fn a11y_node<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    let children = tree.as_array().or(tree["children"].as_array()).into_iter().flatten();
    children.into_iter().find_map(|c| a11y_node(c, key))
}

/// Content document `spine` of pg1661 laid out at `viewport`, as the book view lays it out.
fn chapter_at(spine: usize, (width, height): (f32, f32)) -> ook_layout::Chapter {
    let book = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub")).expect("the fixture opens");
    let bytes = book.content_document(spine).expect("the spine item");
    let document = ook_layout::ContentDocument {
        href: &book.spine()[spine],
        bytes: &bytes,
    };
    use ook_layout::BookEngine;
    ook_layout::ReaderEngine::new()
        .paginate(
            document,
            &book,
            &ook_core::Typography::default(),
            ook_layout::Viewport { width, height },
        )
        .expect("the chapter lays out")
}

/// #92: an EPUB that won't open puts the path Ook tried and the reason on the page, where
/// accessibility reads them, wrapped inside the window with a margin. The stderr line (the
/// `eprintln!` in `book.rs`'s worker) can't be seen headless: checked by hand in PR #95.
#[test]
fn open_failure_names_the_path_tried_and_why() {
    let path = std::env::temp_dir()
        .join("ook-92-no-such-dir")
        .join("a-folder-with-a-long-name")
        .join("another-long-folder-name-to-fill-the-line")
        .join("book.epub");
    let mut rt = testing::headless(Services::new(&path), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let tree = crate::a11y_json(&rt);
    let message = format!("couldn't open {}: no such file", path.display());
    let label = a11y_label_containing(&tree, &message).unwrap_or_else(|| panic!("no label says {message}: {tree}"));
    assert_eq!(
        label["name"].as_str().unwrap().matches("ook-92-no-such-dir").count(),
        1,
        "{label}"
    );
    // A full path is long: the message wraps (more than one ~16 pt line) and keeps off both
    // window edges, instead of running off them.
    let [x, _, w, h]: [f64; 4] = serde_json::from_value(label["bounds"].clone()).expect("bounds");
    assert!(h > 24.0, "the message is a single line, {h} pt tall");
    assert!(x >= 16.0 && x + w <= 800.0 - 16.0, "the message spans {x}..{}", x + w);
}

/// #97: bytes have no path, so the page names the compiled-in book and gives the reason once.
#[test]
fn open_failure_of_the_compiled_in_book_names_the_book() {
    let mut rt = testing::headless(Services::compiled_in(b"not a zip"), (800.0, 600.0), 2.0);
    settle(&mut rt);
    let tree = crate::a11y_json(&rt);
    let message = "couldn't open the compiled-in book: not a zip archive, so not an EPUB";
    assert!(
        a11y_label_containing(&tree, message).is_some(),
        "no label says {message}: {tree}"
    );
}

/// The label in an accessibility tree whose text contains `needle`.
fn a11y_label_containing<'a>(tree: &'a serde_json::Value, needle: &str) -> Option<&'a serde_json::Value> {
    if tree["role"] == "label" && tree["name"].as_str().is_some_and(|n| n.contains(needle)) {
        return Some(tree);
    }
    let children = tree.as_array().or(tree["children"].as_array()).into_iter().flatten();
    children.into_iter().find_map(|c| a11y_label_containing(c, needle))
}

/// Clears the selection a drag left, so that a release that turns nothing isn't rule 4 (a)'s
/// clear (#217).
fn unselect(rt: &mut Runtime<ook_ui::State>) {
    rt.update(|_, tx| tx.clear_text_selection());
    settle(rt);
    assert_eq!(rt.selected_text(), None);
}

/// ADR-0005: a mouse press that travels past the 4 pt mouse slop isn't a tap, even released
/// where Rune still counts it as a press (beyond a line's end, where it selects nothing). A drag
/// from an edge zone's margin, out and back to where it started too, doesn't turn. A click that
/// wobbles within the slop still turns: first, as the drags leave text selected, and a click
/// with text selected only clears it (rule 4 (a), fed since #217).
#[test]
fn mouse_drag_from_edge_margin_does_not_turn() {
    let (mut rt, count) = league();
    rt.pointer_move(790.0, 300.0);
    rt.pointer_down(790.0, 300.0);
    rt.pointer_move(792.0, 302.0);
    rt.pointer_up(792.0, 302.0);
    settle(&mut rt);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")), "a wobbly click");

    let top = testing::page_origin(&rt)[1] + 10.0;
    for (from, to) in [((780.0, 590.0), (740.0, 590.0)), ((790.0, top), (750.0, top))] {
        unselect(&mut rt);
        drag(&mut rt, from, to);
        settle(&mut rt);
        assert_eq!(shown(&rt), 1, "a drag from {from:?} to {to:?} turned");
    }
    // Out and back, released where it went down (Rune still presses the page for these).
    for (from, to) in [((790.0, 300.0), (700.0, 300.0)), ((780.0, 590.0), (770.0, 590.0))] {
        unselect(&mut rt);
        rt.pointer_move(from.0, from.1);
        rt.pointer_down(from.0, from.1);
        travel(&mut rt, from, to);
        travel(&mut rt, to, from);
        rt.pointer_up(from.0, from.1);
        settle(&mut rt);
        assert_eq!(shown(&rt), 1, "a drag from {from:?} to {to:?} and back turned");
    }

    // 6 pt out and back: past the mouse's 4 pt, within a finger's 8 pt.
    unselect(&mut rt);
    rt.pointer_move(790.0, 590.0);
    rt.pointer_down(790.0, 590.0);
    travel(&mut rt, (790.0, 590.0), (784.0, 590.0));
    travel(&mut rt, (784.0, 590.0), (790.0, 590.0));
    rt.pointer_up(790.0, 590.0);
    settle(&mut rt);
    assert_eq!(shown(&rt), 1, "a 6 pt mouse drag and back turned");
}

/// The pointer moving over the page, held down or not, runs the view no more than it did before
/// the gesture arbiter heard every move: not at all while it hovers.
#[test]
fn pointer_moves_over_the_page_commit_nothing() {
    let (mut rt, _) = league();
    rt.check_live_only(false);
    let before = rt.stats.commits;
    for k in 0..20 {
        rt.pointer_move(300.0 + k as f32 * 10.0, 300.0);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.stats.commits, before, "hovering the page ran the view");
}

/// A finger that wobbles within Rune's 8 pt touch slop, more than the mouse's 4 pt, still taps.
#[test]
fn touch_wobble_within_slop_turns() {
    let (mut rt, count) = league();
    rt.touch(1, TouchPhase::Started, 790.0, 300.0, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Moved, 784.0, 300.0, 0.05);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, 784.0, 300.0, 0.1);
    settle(&mut rt);
    assert_eq!((shown(&rt), label(&rt)), (1, format!("2 of {count}")));
}

/// #91: a turn key on the frame after a ToC pick turns from where the pick landed (the window
/// script lost it within ~0.1 s of the pick). Picked by mouse, as on macOS.
#[test]
fn turn_key_right_after_toc_pick_turns() {
    let mut rt = tall(Services {
        spine: Some(3),
        ..testing::services()
    });
    let xi = entry(&rt, "XI. THE ADVENTURE OF THE BERYL CORONET", None);
    let target = rt.state.book().unwrap().toc()[xi].target.spine_index;
    let (x, y) = centre_of(&rt, "chrome-toc");
    click(&mut rt, x, y);
    let (x, y) = centre_of(&rt, &format!("toc-{xi}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let book = rt.state.book().unwrap();
    let count = book.pages().len();
    assert_eq!(
        (book.spine_index(), shown(&rt)),
        (Some(target - 1), count - 1),
        "← after the pick lands on the previous chapter's last page"
    );
}

/// An EPUB laid out like Calibre's (#125): `content.opf` at the root, a title page that is only
/// an SVG image, an image page whose paragraphs are blank, and the text from spine 2 on.
fn calibre_like_epub() -> Vec<u8> {
    use std::io::Write;
    let page = |body: &str| {
        format!(
            "<?xml version='1.0' encoding='utf-8'?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body class=\"calibre\">{body}</body></html>"
        )
    };
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">calibre-like</dc:identifier><dc:title>Calibre Like</dc:title><dc:language>en</dc:language></metadata><manifest><item id="t" href="titlepage.xhtml" media-type="application/xhtml+xml"/><item id="a" href="split_000.html" media-type="application/xhtml+xml"/><item id="b" href="split_001.html" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="t"/><itemref idref="a"/><itemref idref="b"/></spine></package>"#.to_owned(),
        ),
        (
            "titlepage.xhtml",
            page(r#"<div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 10 10"><image width="10" height="10" xlink:href="cover.jpeg"/></svg></div>"#),
        ),
        ("split_000.html", page(r#"<p class="calibre1"> </p><div><img src="images/1.jpg"/></div>"#)),
        ("split_001.html", page(r#"<h2>1</h2><p class="calibre4">The first chapter.<br class="calibre1"/>It has text.</p>"#)),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    for (name, body) in files {
        zip.start_file(name, stored).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// #125: a book lands where it opens, here spine 2, even when the view asks for its first
/// layout before the book has opened: with no stored position (a loose book's `--spine`; #125
/// was the first-text scan, which #182 replaced with the cover) and with one (#108). On the
/// iPhone the first layout often went out first; it carried the view's placeholder focus 0, the
/// worker laid out spines 0 and 1, and the view waited for spine 2 on a white page forever. The headless runtime can't pin that order (the worker
/// usually opens before the first layout report), so this drives the `Book` directly:
/// `resize` before any `poll` always sends the layout first.
#[test]
fn lands_when_laid_out_before_opened() {
    let stored = ook_core::Position {
        spine_index: 2,
        anchor: "1:4".parse().unwrap(),
    };
    for position in [None, Some(stored)] {
        let (woke, wakes) = std::sync::mpsc::channel();
        let wake: rune::Waker = std::sync::Arc::new(move || {
            let _ = woke.send(());
        });
        let opening = ook_ui::Opening {
            source: ook_ui::Source::CompiledIn(calibre_like_epub().leak()),
            spine: Some(2),
            position: position.clone(),
        };
        let mut book = ook_ui::Book::open(opening, None, wake);
        let viewport = ook_layout::Viewport {
            width: 390.0,
            height: 763.0,
        };
        book.resize(viewport, 3.0, 0.0);
        while !matches!(book.status(), ook_ui::Status::Ready) {
            // The timeout only bounds a failure (a book that never lands); a passing run never
            // waits on the clock, only on the worker's wakes.
            wakes
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap_or_else(|_| panic!("{position:?}: the book never landed: {:?}", book.status()));
            book.poll();
        }
        assert_eq!(book.spine_index(), Some(2), "{position:?}");
        assert!(book.pages()[0].text.contains("The first chapter."), "{position:?}");
        if let Some(stored) = &position {
            assert_eq!(book.position(), Some(stored), "the stored position moved");
        }
    }
}
