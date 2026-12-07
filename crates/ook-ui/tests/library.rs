//! The library screen under Rune's headless runtime (#106): the app opens on the books in its
//! data folder, a cover opens its book, and Close goes back. Input goes in the way the platform
//! sends it: a finger on an iPhone-sized runtime, a mouse on a Mac-sized one, keys as `KeyEvent`.
//! The data folder is a tempdir, seeded through `ook-core` (`testing::TestLibrary`).

use ook_ui::testing::{self, TestLibrary, settle};
use rune::{Key, KeyEvent, Mods, Runtime, TouchPhase};

type Rt = Runtime<ook_ui::State>;

/// An iPhone in portrait, at 3×, with its safe-area insets (top, right, bottom, left).
const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
const LANDSCAPE: (f32, f32) = (844.0, 390.0);
const LANDSCAPE_INSETS: [f32; 4] = [0.0, 59.0, 21.0, 59.0];
/// A Mac window, at 2×.
const MAC: (f32, f32) = (800.0, 600.0);

fn phone(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    // The headless runtime reports the macOS host's traffic lights; an iPhone has none.
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    rt
}

fn mac(library: &TestLibrary) -> Rt {
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    settle(&mut rt);
    rt
}

/// A finger tap, as a phone sends it.
fn tap(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(rt);
}

/// A mouse click.
fn click(rt: &mut Rt, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn key(rt: &mut Rt, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// The rect (x, y, width, height) of the element keyed `key` as presented.
fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

fn centre_of(rt: &Rt, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w * 0.5, y + h * 0.5)
}

fn cover(id: i64) -> String {
    format!("cover-{id}")
}

/// The titles of the covers on screen, in reading order (by row, then left to right).
fn grid_titles(rt: &Rt) -> Vec<String> {
    let mut covers: Vec<([f32; 4], String)> = (rt.state.library_books().iter())
        .filter_map(|b| rt.presented(&cover(b.id)).map(|(r, _)| (r, b.title.clone())))
        .collect();
    covers.sort_by(|(a, _), (b, _)| (a[1], a[0]).partial_cmp(&(b[1], b[0])).unwrap());
    covers.into_iter().map(|(_, t)| t).collect()
}

/// An EPUB of two short chapters titled `title`, by `author`.
fn epub(title: &str, author: &str) -> Vec<u8> {
    use std::io::Write;
    let chapter = |heading: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{heading}</title></head><body><h1>{heading}</h1><p>Some text.</p></body></html>"#
        )
    };
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        (
            "content.opf",
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">{title}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#
            ),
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
    zip.finish().unwrap().into_inner()
}

/// Opens the book under `cover` with the input `press` sends there, and waits for its first
/// page.
fn open_by(rt: &mut Rt, press: fn(&mut Rt, (f32, f32)), at: (f32, f32)) {
    press(rt, at);
    assert!(rt.state.book().is_some(), "the press at {at:?} opened no book");
}

/// The chrome's chapter label, if the chrome is shown.
fn chrome_shown(rt: &Rt) -> bool {
    rt.presented("chrome").is_some()
}

/// The book on its first page, with nothing done to it: The Adventures of Sherlock Holmes opens
/// at spine 1, its first content document with text.
fn assert_on_first_page(rt: &Rt, how: &str) {
    let book = rt.state.book().unwrap_or_else(|| panic!("{how}: no book open"));
    assert!(
        matches!(book.status(), ook_ui::Status::Ready),
        "{how}: {:?}",
        book.status()
    );
    assert_eq!(
        (book.spine_index(), book.current()),
        (Some(1), 0),
        "{how}: the page turned"
    );
    assert!(!chrome_shown(rt), "{how}: the chrome is shown");
}

/// Close in the chrome goes back to the library (#106; it quit until slice 4, `close_quits`),
/// by a tap on the phone and a click on the Mac. It doesn't turn the page on its way. No cover
/// can take Close's release (#102's input-overlap row): that's structural, the library's header
/// sits under where Close was, and this pins it.
#[test]
fn close_returns_to_library() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    for (mut rt, press) in [
        (phone(&library), tap as fn(&mut Rt, (f32, f32))),
        (mac(&library), click),
    ] {
        let at = centre_of(&rt, &cover(id));
        open_by(&mut rt, press, at);
        let centre = centre_of(&rt, "book");
        press(&mut rt, centre);
        assert!(chrome_shown(&rt));
        let close = centre_of(&rt, "chrome-close");
        press(&mut rt, close);

        assert!(rt.state.book().is_none(), "Close left the book open");
        assert!(rt.presented(&cover(id)).is_some(), "the library isn't showing");
        let [x, y, w, h] = rect(&rt, "library-header");
        assert!(
            (x..x + w).contains(&close.0) && (y..y + h).contains(&close.1),
            "Close's point {close:?} isn't on the library's header {:?}",
            [x, y, w, h]
        );
        assert_eq!(rt.shell_request, None, "Close quit");
        // Another press opens it again, on its first page: nothing turned on the way out.
        let at = centre_of(&rt, &cover(id));
        open_by(&mut rt, press, at);
        assert_on_first_page(&rt, "reopened");
    }
}

/// The book just opened is first when the library shows again (ook-reader's sort: most recently
/// opened, else most recently added, first), on the grid as the reader sees it.
#[test]
fn opening_floats_book_to_top() {
    let library = TestLibrary::new();
    library.set_now(100);
    let older = library.seed("older", &epub("An Older Book", "A. Writer"));
    library.set_now(200);
    library.seed("newer", &epub("A Newer Book", "B. Writer"));
    let mut rt = mac(&library);
    assert_eq!(grid_titles(&rt), ["A Newer Book", "An Older Book"]);

    library.set_now(300);
    let at = centre_of(&rt, &cover(older));
    open_by(&mut rt, click, at);
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert_eq!(grid_titles(&rt), ["An Older Book", "A Newer Book"]);
    let opened = library.library().list().unwrap();
    assert_eq!(opened[0].last_opened_at, Some(300), "the clock the library was given");
}

/// ADR-0005 and #102's input-overlap table: the press that opens a book is the cover's (rule 1),
/// the book view mounts under the pointer with a fresh arbiter, and the release with no page
/// sequence under way means nothing (rule 2). So a cover over the page's edge zone doesn't turn
/// it and one over its centre doesn't show the chrome, by a finger on the phone and a click on
/// the Mac.
#[test]
fn opening_from_a_cover_tap_neither_turns_nor_shows_chrome() {
    let library = TestLibrary::new();
    let ids: Vec<i64> = ["a", "b", "c"].iter().map(|n| library.seed_fixture(n)).collect();
    let rt = phone(&library);
    // The phone's grid is two columns: the first cover's left part is over the page's left
    // edge zone (the outer 20 % of 390 pt), the second's left part over the centre and its
    // right part over the right edge zone.
    let checks = |rt: &Rt| {
        let [x0, y0, w0, h0] = rect(rt, &cover(ids[0]));
        let [x1, y1, w1, h1] = rect(rt, &cover(ids[1]));
        vec![
            (x0 + 12.0, y0 + h0 * 0.5),
            (x1 + 12.0, y1 + h1 * 0.5),
            (x1 + w1 - 12.0, y1 + h1 * 0.5),
            (x0 + w0 * 0.5, y0 + 12.0),
        ]
    };
    let width = PHONE.0;
    let points = checks(&rt);
    assert!(points[0].0 < width * 0.2 && points[2].0 > width * 0.8, "{points:?}");
    assert!((width * 0.2..width * 0.8).contains(&points[1].0), "{points:?}");
    drop(rt);
    for at in points {
        let mut rt = phone(&library);
        open_by(&mut rt, tap, at);
        assert_on_first_page(&rt, &format!("a tap at {at:?}"));
    }

    // The Mac's grid is five columns wide: the first cover is over the left edge zone (160 pt),
    // the third over the centre.
    let rt = mac(&library);
    let [x0, y0, _, h0] = rect(&rt, &cover(ids[0]));
    let third = centre_of(&rt, &cover(ids[2]));
    assert!(x0 + 12.0 < 160.0 && (160.0..640.0).contains(&third.0));
    drop(rt);
    for at in [(x0 + 12.0, y0 + h0 * 0.5), third] {
        let mut rt = mac(&library);
        open_by(&mut rt, click, at);
        assert_on_first_page(&rt, &format!("a click at {at:?}"));
    }
}

/// A book opens the same way every time (#102): the chrome hidden, the ToC closed and nothing
/// focused, however the last one was left. Here the last was closed with the chrome shown and
/// the ToC open over it, which only VoiceOver can do: the ToC's scrim takes a pointer press on
/// Close, so it presses the button through accessibility.
#[test]
fn reopen_resets_chrome_and_toc() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    let toc = centre_of(&rt, "chrome-toc");
    click(&mut rt, toc);
    assert!(rt.presented("toc-list").is_some(), "the ToC didn't open");

    assert!(rt.accessibility_action("chrome-close", rune::accesskit::Action::Click, None));
    settle(&mut rt);
    assert!(
        rt.state.book().is_none(),
        "VoiceOver's press on Close left the book open"
    );

    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    assert_on_first_page(&rt, "reopened");
    assert!(rt.presented("toc-list").is_none(), "the ToC is open");
    assert_eq!(rt.presented_focus_key(), None, "something is focused");
    // A ToC left open would hold the turn keys, and show again with the chrome.
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.book().unwrap().current(), 1, "→ didn't turn the reopened book");
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    assert!(chrome_shown(&rt));
    assert!(rt.presented("toc-list").is_none(), "the ToC came back with the chrome");
}

/// On the library the turn keys aren't page input (ADR-0005 rule 6 is the book screen's): with
/// nothing focused they open and turn nothing and go on to the grid, whose scroll view pages
/// with Page Down; with a cover focused (by Tab) the arrows open nothing and Space presses it.
#[test]
fn turn_keys_do_nothing_on_the_library() {
    let library = TestLibrary::new();
    let ids: Vec<i64> = (0..12).map(|i| library.seed_fixture(&format!("copy-{i}"))).collect();
    let mut rt = mac(&library);
    let top = rect(&rt, &cover(ids[0]))[1];
    for k in [Key::Right, Key::Left, Key::Text(" ".into()), Key::PageUp] {
        key(&mut rt, k.clone());
        assert!(rt.state.book().is_none(), "{k:?} opened a book");
    }
    key(&mut rt, Key::PageDown);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.book().is_none());
    assert!(rect(&rt, &cover(ids[0]))[1] < top, "Page Down didn't reach the grid");

    let mut rt = mac(&library);
    key(&mut rt, Key::Tab);
    let focused = rt.presented_focus_key().map(str::to_owned);
    assert_eq!(
        focused.as_deref(),
        Some(cover(ids[0]).as_str()),
        "Tab reaches the first cover"
    );
    for k in [Key::Right, Key::Left, Key::PageDown, Key::PageUp] {
        key(&mut rt, k.clone());
        assert!(rt.state.book().is_none(), "{k:?} opened a book");
    }
    key(&mut rt, Key::Text(" ".into()));
    assert_on_first_page(&rt, "Space on a focused cover");
}

/// ADR-0005 rule 2 across screens: a mouse press held on the page's right edge zone while
/// VoiceOver closes the book and opens it again ends, on release, on the new book's page. Its
/// sequence started on the old book, so the release means nothing: the reopened book doesn't
/// turn (#121's review: the new book gets a fresh arbiter).
#[test]
fn press_held_across_close_and_reopen_does_nothing() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    assert!(chrome_shown(&rt));

    rt.pointer_move(780.0, 300.0);
    rt.pointer_down(780.0, 300.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.accessibility_action("chrome-close", rune::accesskit::Action::Click, None));
    settle(&mut rt);
    assert!(rt.state.book().is_none(), "VoiceOver's Close left the book open");
    assert!(rt.accessibility_action(&cover(id), rune::accesskit::Action::Click, None));
    settle(&mut rt);
    rt.pointer_up(780.0, 300.0);
    settle(&mut rt);
    assert_on_first_page(&rt, "a press held across close and reopen");
}

/// The traffic lights' band on macOS: the library's header and the book's chrome start below
/// it, so a title-bar drag starts on empty paper and Close isn't under the red light (#121's
/// review). The band is AppKit's 28 pt, as Rune's native window sets it; with no traffic lights
/// (iOS, full screen) the rows start at the top, and a revealed full-screen menu bar pushes them
/// below it.
#[test]
fn header_and_chrome_sit_below_the_titlebar_band() {
    const BAND: f32 = 28.0;
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    rt.set_native_titlebar_band(BAND);
    rt.set_titlebar_inset(70.0);
    settle(&mut rt);
    let header = rect(&rt, "library-header");
    assert!(header[1] >= BAND, "the header {header:?} is under the {BAND} pt band");

    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    for key in ["chrome", "chrome-close"] {
        let r = rect(&rt, key);
        assert!(r[1] >= BAND, "{key} {r:?} is under the {BAND} pt band");
    }
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert!(
        rt.state.book().is_none(),
        "a click on Close below the band didn't close"
    );

    // No traffic lights: the rows start at the top.
    rt.set_native_titlebar_band(0.0);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    assert_eq!(rect(&rt, "library-header")[1], 0.0);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let centre = centre_of(&rt, "book");
    click(&mut rt, centre);
    assert_eq!(rect(&rt, "chrome")[1], 0.0);

    // Full screen with the menu bar revealed over the content.
    rt.set_full_screen_top_inset(40.0);
    settle(&mut rt);
    assert!(rect(&rt, "chrome")[1] >= 40.0, "the chrome is under the menu bar");
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert!(
        rect(&rt, "library-header")[1] >= 40.0,
        "the header is under the menu bar"
    );
}

/// A library book whose managed copy is gone opens on its message, with a way back that works
/// by finger and by mouse.
#[test]
fn missing_book_file_shows_error_with_way_back() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let copy = library.config().books_dir.join("book-1.epub");
    std::fs::remove_file(&copy).expect("the managed copy was book-1.epub");
    for (mut rt, press) in [
        (phone(&library), tap as fn(&mut Rt, (f32, f32))),
        (mac(&library), click),
    ] {
        let at = centre_of(&rt, &cover(id));
        open_by(&mut rt, press, at);
        let book = rt.state.book().unwrap();
        assert!(
            matches!(book.status(), ook_ui::Status::Failed(_)),
            "{:?}",
            book.status()
        );
        let tree = rt.accessibility_json().to_string();
        assert!(
            tree.contains("book-1.epub"),
            "the message doesn't name the file: {tree}"
        );
        assert!(tree.contains("Back to library"), "{tree}");
        let back = centre_of(&rt, "back-to-library");
        press(&mut rt, back);
        assert!(rt.state.book().is_none(), "Back to library left the book open");
        assert!(rt.presented(&cover(id)).is_some());
    }
}

/// A library database that won't open shows why, with its path, in place of the grid (ADR-0006:
/// it's never deleted or rewritten), and the app still runs.
#[test]
fn unreadable_library_shows_its_error_in_place_of_the_grid() {
    let library = TestLibrary::new();
    let config = library.config();
    std::fs::create_dir_all(&config.app_dir).unwrap();
    let db = config.app_dir.join("library.sqlite3");
    std::fs::write(&db, b"not a database, but somebody's file").unwrap();
    let rt = mac(&library);
    let tree = rt.accessibility_json().to_string();
    assert!(
        tree.contains(&format!(
            "couldn't open the library at {}",
            config.app_dir.join("library.sqlite3").display()
        )),
        "{tree}"
    );
    assert!(rt.presented("library-grid").is_none());
    assert_eq!(
        std::fs::read(&db).unwrap(),
        b"not a database, but somebody's file",
        "the file was changed"
    );
}

/// The mean colour over a rect (window points) of the view as drawn at `scale`, and the darkest
/// channel there.
fn ink_in(rt: &mut Rt, scale: f32, [x, y, w, h]: [f32; 4]) -> u8 {
    let pixels = rt.capture_subtree_pixels("library").expect("the library draws");
    let (width, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    let mut min = u8::MAX;
    for py in (y * scale) as usize..((y + h) * scale) as usize {
        for px in (x * scale) as usize..((x + w) * scale) as usize {
            let i = (py * width as usize + px) * 4;
            min = min.min(rgba[i]).min(rgba[i + 1]).min(rgba[i + 2]);
        }
    }
    min
}

/// A cover with no art (all of them until #110) is a tinted card with the title and author on
/// it, in the ink, inside the cover's cell.
#[test]
fn placeholder_cover_shows_title_and_author() {
    let library = TestLibrary::new();
    let id = library.seed("book", &epub("Placeholder Title", "Some Author"));
    let mut rt = mac(&library);
    let cell = rect(&rt, &cover(id));
    let texts: Vec<(String, [f32; 4])> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            Some((
                e.text?,
                rt.presented(e.key.as_deref()?).map(|(r, _)| r).unwrap_or(e.rect),
            ))
        })
        .collect();
    for want in ["Placeholder Title", "Some Author"] {
        let r = texts
            .iter()
            .find(|(t, _)| t == want)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("{want:?} isn't drawn: {texts:?}"));
        let [x, y, w, h] = r;
        assert!(
            x >= cell[0] && y >= cell[1] && x + w <= cell[0] + cell[2] && y + h <= cell[1] + cell[3],
            "{want:?} at {r:?} is outside the cover {cell:?}"
        );
        assert!(ink_in(&mut rt, 2.0, r) < 128, "{want:?} has no ink in its rect");
    }
    // Below the text the cover is its tint, not the paper.
    let [x, y, w, h] = cell;
    let below = [x + 4.0, y + h - 20.0, w - 8.0, 12.0];
    let tint = ink_in(&mut rt, 2.0, below);
    assert!(
        (200..250).contains(&tint),
        "the cover's lower part is {tint}, not the tint"
    );
}

/// The grid reflows when the phone turns: more columns in landscape, and every cover inside the
/// safe area either way, clear of the notch and the home indicator.
#[test]
fn library_reflows_on_rotation() {
    let library = TestLibrary::new();
    let ids: Vec<i64> = (0..3).map(|i| library.seed_fixture(&format!("copy-{i}"))).collect();
    let mut rt = phone(&library);
    let inside = |rt: &Rt, (w, h): (f32, f32), [top, right, bottom, left]: [f32; 4]| {
        let rows: Vec<f32> = ids
            .iter()
            .map(|id| {
                let [x, y, cw, ch] = rect(rt, &cover(*id));
                assert!(
                    x >= left && y >= top && x + cw <= w - right && y + ch <= h - bottom,
                    "cover {id} at {:?} isn't inside the safe area of {w}x{h} {:?}",
                    [x, y, cw, ch],
                    [top, right, bottom, left]
                );
                y
            })
            .collect();
        rows
    };
    let portrait = inside(&rt, PHONE, PORTRAIT_INSETS);
    assert!(
        portrait[2] > portrait[0],
        "three covers fit one row in portrait: {portrait:?}"
    );

    rt.set_viewport(LANDSCAPE, 3.0);
    rt.set_safe_area(LANDSCAPE_INSETS);
    settle(&mut rt);
    let landscape = inside(&rt, LANDSCAPE, LANDSCAPE_INSETS);
    assert!(
        landscape.iter().all(|&y| y == landscape[0]),
        "landscape didn't reflow: {landscape:?}"
    );
}

/// Runs `seconds` of virtual time at 60 Hz, asserting the app asks for no frame on any of them.
fn assert_still_for(rt: &mut Rt, seconds: f64, state: &str) {
    for frame in 0..(seconds * 60.0) as usize {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.animating && rt.wake_deadline().is_none(),
            "{state}: asked for a frame at frame {frame} (deadline {:?})",
            rt.wake_deadline()
        );
    }
}

/// Frames (at 60 Hz) for rune-kit's press feedback springs to land (about 0.35 s).
const PRESS_FEEDBACK_FRAMES: usize = 30;

/// The library draws nothing at rest: empty, with covers, and after coming back from a book.
#[test]
fn not_animating_in_library_states() {
    let library = TestLibrary::new();
    let mut rt = phone(&library);
    assert!(rt.presented("library-notice").is_some());
    assert_still_for(&mut rt, 10.0, "the empty library");

    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    assert_still_for(&mut rt, 10.0, "the grid");

    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, tap, at);
    let centre = centre_of(&rt, "book");
    tap(&mut rt, centre);
    let close = centre_of(&rt, "chrome-close");
    tap(&mut rt, close);
    assert!(rt.state.book().is_none());
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "the library after a book");
}

/// The library's accessibility shape: the header (its heading and the build stamp) and each
/// cover a button named "Open <title>" in the grid's list.
#[test]
fn a11y_library() {
    let library = TestLibrary::new();
    library.set_now(100);
    library.seed("first", &epub("First Book", "A. Writer"));
    library.set_now(200);
    library.seed("second", &epub("Second Book", "B. Writer"));
    let rt = mac(&library);
    ook_testkit::assert_json_golden("crates/ook-ui/tests/golden/a11y/library.json", &rt.accessibility_json());
}
