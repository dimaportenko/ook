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

pub(crate) fn mac(library: &TestLibrary) -> Rt {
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
pub(crate) fn click(rt: &mut Rt, (x, y): (f32, f32)) {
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
pub(crate) fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} isn't on screen")).0
}

pub(crate) fn centre_of(rt: &Rt, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w * 0.5, y + h * 0.5)
}

pub(crate) fn cover(id: i64) -> String {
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

/// An EPUB of two short chapters titled `title`, by `author`, with no cover.
pub(crate) fn epub(title: &str, author: &str) -> Vec<u8> {
    epub_with_cover(title, author, None)
}

/// A cover image in an EPUB: its file name, media type and bytes.
type CoverFile<'a> = (&'a str, &'a str, &'a [u8]);

/// [`epub`] with `cover` as its cover image (EPUB 2's `<meta name="cover">`).
pub(crate) fn epub_with_cover(title: &str, author: &str, cover: Option<CoverFile>) -> Vec<u8> {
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
                r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">{title}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language>{cover_meta}</metadata><manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/>{cover_item}</manifest><spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#,
                cover_meta = if cover.is_some() { r#"<meta name="cover" content="cover"/>"# } else { "" },
                cover_item = cover.map_or(String::new(), |(href, media_type, _)| format!(
                    r#"<item id="cover" href="{href}" media-type="{media_type}"/>"#
                )),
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
    if let Some((href, _, bytes)) = cover {
        zip.start_file(href, stored).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Opens the book under `cover` with the input `press` sends there, and waits for its first
/// page.
fn open_by(rt: &mut Rt, press: fn(&mut Rt, (f32, f32)), at: (f32, f32)) {
    press(rt, at);
    assert!(rt.state.book().is_some(), "the press at {at:?} opened no book");
}

/// The book on its first page, with nothing done to it: The Adventures of Sherlock Holmes opens
/// on its cover, spine 0 (#182), its chrome shown (#198) and its ToC closed.
fn assert_on_first_page(rt: &Rt, how: &str) {
    let book = rt.state.book().unwrap_or_else(|| panic!("{how}: no book open"));
    assert!(
        matches!(book.status(), ook_ui::Status::Ready),
        "{how}: {:?}",
        book.status()
    );
    assert_eq!(
        (book.spine_index(), book.current()),
        (Some(0), 0),
        "{how}: the page turned"
    );
    assert!(rt.presented("chrome").is_some(), "{how}: no chrome");
    assert!(rt.presented("toc-list").is_none(), "{how}: the ToC is open");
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
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert_eq!(grid_titles(&rt), ["An Older Book", "A Newer Book"]);
    let opened = library.library().list().unwrap();
    assert_eq!(opened[0].last_opened_at, Some(300), "the clock the library was given");
}

/// ADR-0005 and #102's input-overlap table: the press that opens a book is the cover's (rule 1),
/// the book view mounts under the pointer with a fresh arbiter, and the release with no page
/// sequence under way means nothing (rule 2). So a cover over the page's edge zone doesn't turn
/// it, by a finger on the phone and a click on the Mac.
#[test]
fn opening_from_a_cover_tap_does_not_turn() {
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

/// A book opens the same way every time (#102): the ToC closed and nothing focused, however the
/// last one was left. Here the last was closed with the ToC open, which only VoiceOver can do:
/// the ToC's scrim takes a pointer press on Close, so it presses the button through
/// accessibility.
#[test]
fn reopen_resets_toc() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let toc = centre_of(&rt, "chrome-toc");
    click(&mut rt, toc);
    assert!(rt.presented("toc-list").is_some(), "the ToC didn't open");

    assert!(rt.accessibility_action("chrome-close", rune::a11y::Action::Click, None));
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
    // A ToC left open would hold the turn keys.
    key(&mut rt, Key::Right);
    // From the one-page cover (#182) to the next chapter's first page.
    let spot = rt.state.book().unwrap().spot().unwrap();
    assert_eq!((spot.spine_index, spot.page), (1, 0), "→ didn't turn the reopened book");
}

/// On the library the turn keys aren't page input (ADR-0005 rule 6 is the book screen's): with
/// nothing focused they open and turn nothing and go on to the grid, whose scroll view pages
/// with Page Down; with a cover focused (by Tab, after Add) the arrows open nothing and Space
/// presses it.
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
    // The header's buttons come first in the focus order, Add, Edit, then Settings (#206), then
    // the covers.
    key(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("library-add"), "Tab reaches Add first");
    key(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("edit-toggle"), "Edit comes after Add");
    key(&mut rt, Key::Tab);
    assert_eq!(
        rt.presented_focus_key(),
        Some("library-settings"),
        "Settings comes after Edit"
    );
    key(&mut rt, Key::Tab);
    let focused = rt.presented_focus_key().map(str::to_owned);
    assert_eq!(
        focused.as_deref(),
        Some(cover(ids[0]).as_str()),
        "Tab reaches the first cover after Edit"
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

    rt.pointer_move(780.0, 300.0);
    rt.pointer_down(780.0, 300.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.accessibility_action("chrome-close", rune::a11y::Action::Click, None));
    settle(&mut rt);
    assert!(rt.state.book().is_none(), "VoiceOver's Close left the book open");
    assert!(rt.accessibility_action(&cover(id), rune::a11y::Action::Click, None));
    settle(&mut rt);
    rt.pointer_up(780.0, 300.0);
    settle(&mut rt);
    assert_on_first_page(&rt, "a press held across close and reopen");
}

/// The page on screen starts at the chrome's bottom and is laid out at the height left below it
/// (#198): nothing of it sits under the chrome.
fn assert_page_below_chrome(rt: &Rt, how: &str) {
    let [_, top, _, height] = rect(rt, "chrome");
    let [_, page_top] = testing::page_origin(rt);
    assert_eq!(
        page_top,
        top + height,
        "{how}: the page's top isn't the chrome's bottom"
    );
    let book = rt.state.book().expect("a book");
    let page = book.page(book.spot().expect("a page")).expect("laid out");
    assert_eq!(
        page_top + page.height,
        MAC.1,
        "{how}: the page isn't laid out at the height below the chrome"
    );
}

/// The traffic lights' band on macOS: the library's header and the book's chrome start below
/// it, so a title-bar drag starts on empty paper and Close isn't under the red light (#121's
/// review). The band is AppKit's 28 pt, as Rune's native window sets it; with no traffic lights
/// (iOS, full screen) the rows start at the top, and a revealed full-screen menu bar pushes them
/// below it. The page starts below the chrome in each (#198).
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
    for key in ["chrome", "chrome-close"] {
        let r = rect(&rt, key);
        assert!(r[1] >= BAND, "{key} {r:?} is under the {BAND} pt band");
    }
    assert_page_below_chrome(&rt, "with the band");
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);
    assert!(
        rt.state.book().is_none(),
        "a click on Close below the band didn't close"
    );

    // The Edit toggle is on the header too: its press lands below the band (#109).
    let edit = rect(&rt, "edit-toggle");
    assert!(edit[1] >= BAND, "Edit {edit:?} is under the {BAND} pt band");
    let at = centre_of(&rt, "edit-toggle");
    click(&mut rt, at);
    assert!(
        rt.presented(&delete_badge(id)).is_some(),
        "a click on Edit below the band didn't open edit mode"
    );
    let at = centre_of(&rt, "edit-toggle");
    click(&mut rt, at);

    // No traffic lights: the rows start at the top.
    rt.set_native_titlebar_band(0.0);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    assert_eq!(rect(&rt, "library-header")[1], 0.0);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    assert_eq!(rect(&rt, "chrome")[1], 0.0);
    assert_page_below_chrome(&rt, "with no band");

    // Full screen with the menu bar revealed over the content: a resize, laid out once the
    // debounce passes.
    rt.set_full_screen_top_inset(40.0);
    settle(&mut rt);
    rt.frame(0.2);
    settle(&mut rt);
    assert!(rect(&rt, "chrome")[1] >= 40.0, "the chrome is under the menu bar");
    assert_page_below_chrome(&rt, "under the menu bar");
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
    assert!(
        rt.presented("library-add").is_none(),
        "Add is offered on a library that won't open"
    );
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

/// A cover with no art (a book without a cover image) is a tinted card with the title and author
/// on it, in the ink, inside the cover's cell.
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
    // The study's padding: the title 45 pt down (clear of the 44 pt trash target), 16 in.
    let title = texts.iter().find(|(t, _)| t == "Placeholder Title").unwrap().1;
    assert!(
        title[1] - cell[1] >= 45.0 && title[1] - cell[1] < 50.0 && (title[0] - cell[0] - 16.0).abs() <= 0.5,
        "the title at {title:?} isn't 45 down and 16 in from the cover {cell:?}"
    );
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

/// A library of two books with a saved position on the first: the ids, and the first's managed
/// copy (counter names: the first book is `book-1`).
fn two_books(library: &TestLibrary) -> (i64, i64) {
    library.set_now(100);
    let first = library.seed("first", &epub("First Book", "A. Writer"));
    library.set_now(200);
    let second = library.seed("second", &epub("Second Book", "B. Writer"));
    (first, second)
}

/// Frames (at 60 Hz) for the library's transitions to land: rune-kit's press feedback, the delete
/// buttons fading in and out and the dialog's fade take 43 frames (0.7 s); an element that's
/// leaving is still `presented`, faded, until then.
const TRANSITION_FRAMES: usize = 60;

fn rest(rt: &mut Rt) {
    for _ in 0..TRANSITION_FRAMES {
        rt.frame(1.0 / 60.0);
    }
}

/// `press` at `at`, then the transitions it starts run out.
pub(crate) fn act(rt: &mut Rt, press: fn(&mut Rt, (f32, f32)), at: (f32, f32)) {
    press(rt, at);
    rest(rt);
}

fn key_rest(rt: &mut Rt, k: Key) {
    key(rt, k);
    rest(rt);
}

/// Whether the delete dialog is up (its Cancel is on screen).
pub(crate) fn dialog_open(rt: &Rt) -> bool {
    rt.presented("delete-cancel").is_some()
}

pub(crate) fn delete_badge(id: i64) -> String {
    format!("delete-{id}")
}

/// Edit mode (#109), by a tap on the phone and a click on the Mac: Edit shows a delete button on
/// each cover, and pressing one asks first. The badge alone deletes nothing; Cancel keeps the
/// book, its copy and its position; Delete removes the row, both files and the position, and the
/// grid shows the rest.
#[test]
fn delete_requires_confirm() {
    for (press, on_phone) in [(tap as fn(&mut Rt, (f32, f32)), true), (click, false)] {
        let library = TestLibrary::new();
        let (first, second) = two_books(&library);
        let position = ook_core::Position {
            spine_index: 1,
            anchor: "4/2/57:153".parse().expect("an anchor"),
        };
        library.library().save_position(first, &position, 300).unwrap();
        let mut rt = if on_phone { phone(&library) } else { mac(&library) };
        assert!(
            rt.presented(&delete_badge(first)).is_none(),
            "delete buttons show outside edit mode"
        );

        let edit = centre_of(&rt, "edit-toggle");
        act(&mut rt, press, edit);
        let badge = centre_of(&rt, &delete_badge(first));
        act(&mut rt, press, badge);
        assert!(dialog_open(&rt), "the badge opened no dialog");
        assert_eq!(
            library.library().list().unwrap().len(),
            2,
            "the badge alone deleted a book"
        );
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Delete book?"), "{tree}");
        assert!(tree.contains("First Book will be removed from this device."), "{tree}");

        // Cancel keeps everything.
        let cancel = centre_of(&rt, "delete-cancel");
        act(&mut rt, press, cancel);
        assert!(!dialog_open(&rt), "Cancel left the dialog open");
        let books = library.library().list().unwrap();
        assert_eq!(books.len(), 2);
        let books_dir = library.config().books_dir;
        assert!(books_dir.join("book-1.epub").exists(), "Cancel removed the copy");
        assert!(library.library().position(first).unwrap().is_some());

        // Delete removes the row, the files and the position.
        let badge = centre_of(&rt, &delete_badge(first));
        act(&mut rt, press, badge);
        let confirm = centre_of(&rt, "delete-confirm");
        act(&mut rt, press, confirm);
        assert!(!dialog_open(&rt), "Delete left the dialog open");
        let books = library.library().list().unwrap();
        assert_eq!(books.iter().map(|b| b.id).collect::<Vec<_>>(), [second]);
        assert!(
            !books_dir.join("book-1.epub").exists(),
            "the managed copy is still there"
        );
        assert!(books_dir.join("book-2.epub").exists(), "the other book's copy went too");
        assert!(
            library.library().position(first).unwrap().is_none(),
            "the position is still there"
        );
        assert_eq!(grid_titles(&rt), ["Second Book"]);
        assert!(
            rt.presented(&delete_badge(second)).is_some(),
            "edit mode ended with the delete"
        );
        // Back in edit mode, not still in the dialog's state: one Escape leaves it.
        key_rest(&mut rt, Key::Escape);
        assert!(
            rt.presented(&delete_badge(second)).is_none(),
            "Escape after Delete didn't leave edit mode"
        );
    }
}

/// In edit mode a tap on a cover itself does nothing (#102): a near miss of a delete button never
/// takes the reader into a book. Done leaves edit mode and the cover opens again.
#[test]
fn edit_mode_cover_tap_does_not_open() {
    for (press, on_phone) in [(tap as fn(&mut Rt, (f32, f32)), true), (click, false)] {
        let library = TestLibrary::new();
        let (first, _) = two_books(&library);
        let mut rt = if on_phone { phone(&library) } else { mac(&library) };
        let edit = centre_of(&rt, "edit-toggle");
        act(&mut rt, press, edit);
        let [x, y, w, h] = rect(&rt, &cover(first));
        act(&mut rt, press, (x + w * 0.5, y + h * 0.8));
        assert!(rt.state.book().is_none(), "a cover tap in edit mode opened the book");
        assert!(rt.presented(&delete_badge(first)).is_some(), "the tap left edit mode");

        let done = centre_of(&rt, "edit-toggle");
        act(&mut rt, press, done);
        assert!(rt.presented(&delete_badge(first)).is_none(), "Done left the badges");
        let at = centre_of(&rt, &cover(first));
        open_by(&mut rt, press, at);
    }
}

/// Keys, as `KeyEvent`s: the dialog opens on Cancel, so Return and Space alone never delete: each
/// cancels (#318 §4); Escape cancels the dialog and a second Escape leaves edit mode (#102). A
/// third does nothing.
#[test]
fn escape_cancels_delete_then_leaves_edit_mode() {
    let library = TestLibrary::new();
    let (first, _) = two_books(&library);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let badge = centre_of(&rt, &delete_badge(first));
    act(&mut rt, click, badge);
    assert_eq!(
        rt.presented_focus_key(),
        Some("delete-cancel"),
        "the dialog doesn't start on Cancel"
    );

    key_rest(&mut rt, Key::Escape);
    assert!(!dialog_open(&rt), "Escape left the dialog open");
    assert!(
        rt.presented(&delete_badge(first)).is_some(),
        "the first Escape left edit mode"
    );
    assert_eq!(library.library().list().unwrap().len(), 2);

    key_rest(&mut rt, Key::Escape);
    assert!(
        rt.presented(&delete_badge(first)).is_none(),
        "the second Escape stayed in edit mode"
    );
    assert!(rt.presented("edit-toggle").is_some());
    key_rest(&mut rt, Key::Escape);
    assert!(rt.state.book().is_none());
    assert_eq!(library.library().list().unwrap().len(), 2);

    // Return never deletes: it cancels. Space presses the focused Cancel.
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let badge = centre_of(&rt, &delete_badge(first));
    act(&mut rt, click, badge);
    key_rest(&mut rt, Key::Enter);
    assert_eq!(library.library().list().unwrap().len(), 2, "Return deleted the book");
    assert!(!dialog_open(&rt), "Return didn't cancel");
    act(&mut rt, click, badge);
    key_rest(&mut rt, Key::Text(" ".into()));
    assert!(!dialog_open(&rt), "Space didn't press Cancel");
    assert_eq!(
        library.library().list().unwrap().len(),
        2,
        "Space on Cancel deleted the book"
    );
}

/// A press on the dialog's scrim cancels it, and it never reaches the cover under it (ADR-0005
/// rule 1: a surface takes every press on it). Cancel and Delete sit over covers too: pressing
/// Cancel opens no book.
#[test]
fn dialog_presses_never_reach_the_covers_under_it() {
    let library = TestLibrary::new();
    // Ten books: two rows of five on the Mac, the dialog (centred) over the second.
    let ids: Vec<i64> = (0..10)
        .map(|i| {
            library.set_now(100 + i);
            library.seed_fixture(&format!("copy-{i}"))
        })
        .collect();
    let (first, second) = (ids[9], ids[8]);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let badge = centre_of(&rt, &delete_badge(second));
    act(&mut rt, click, badge);
    let covers: Vec<[f32; 4]> = ids.iter().map(|id| rect(&rt, &cover(*id))).collect();
    let over_a_cover = |(x, y): (f32, f32)| {
        covers
            .iter()
            .any(|[cx, cy, w, h]| (*cx..cx + w).contains(&x) && (*cy..cy + h).contains(&y))
    };

    let cancel = centre_of(&rt, "delete-cancel");
    let confirm = centre_of(&rt, "delete-confirm");
    assert!(
        over_a_cover(cancel) && over_a_cover(confirm),
        "the buttons aren't over covers: {cancel:?} {confirm:?} {covers:?}"
    );
    act(&mut rt, click, cancel);
    assert!(rt.state.book().is_none(), "Cancel's press reached a cover");
    assert!(rt.presented(&delete_badge(first)).is_some());

    // A press outside the panel (on a cover, under the scrim) cancels and opens nothing.
    act(&mut rt, click, badge);
    assert!(dialog_open(&rt));
    let outside = (covers[0][0] + 4.0, covers[0][1] + 4.0);
    act(&mut rt, click, outside);
    assert!(!dialog_open(&rt), "a press outside left the dialog open");
    assert!(rt.state.book().is_none(), "the press outside opened a cover");
    assert_eq!(library.library().list().unwrap().len(), 10);

    // Delete's press reaches no cover either: it deletes and stays in edit mode.
    act(&mut rt, click, badge);
    let confirm = centre_of(&rt, "delete-confirm");
    act(&mut rt, click, confirm);
    assert!(rt.state.book().is_none());
    assert_eq!(library.library().list().unwrap().len(), 9);
}

/// The delete button's hit area is 44 pt square, the iOS touch minimum, though what's drawn is
/// 28 pt: a press near the hit area's corner, outside the drawn button, still asks to delete.
#[test]
fn delete_button_hit_area_is_44pt() {
    for (press, on_phone) in [(tap as fn(&mut Rt, (f32, f32)), true), (click, false)] {
        let library = TestLibrary::new();
        let (first, _) = two_books(&library);
        let mut rt = if on_phone { phone(&library) } else { mac(&library) };
        let edit = centre_of(&rt, "edit-toggle");
        act(&mut rt, press, edit);
        let [x, y, w, h] = rect(&rt, &delete_badge(first));
        assert!(w >= 44.0 && h >= 44.0, "the delete button's hit area is {w}x{h} pt");
        // 3 pt in from the corner of the hit area: 8 pt outside the 28 pt drawn button.
        act(&mut rt, press, (x + 3.0, y + h - 3.0));
        assert!(dialog_open(&rt), "a press at the hit area's corner opened no dialog");
    }
}

/// A delete that fails (here a database that refuses the delete, or has lost its table) isn't a
/// dead library: it stays up in edit mode with the books it had, the dialog is gone, and the
/// next delete works once the fault is.
#[test]
fn delete_that_fails_leaves_the_library_up() {
    let library = TestLibrary::new();
    let (first, second) = two_books(&library);
    let mut rt = mac(&library);
    let db = rusqlite::Connection::open(library.config().app_dir.join("library.sqlite3")).unwrap();
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);

    let delete = |rt: &mut Rt, id: i64| {
        let badge = centre_of(rt, &delete_badge(id));
        act(rt, click, badge);
        let confirm = centre_of(rt, "delete-confirm");
        act(rt, click, confirm);
    };
    // The delete is refused: `remove` fails and `list` works.
    db.execute_batch("CREATE TRIGGER refuse BEFORE DELETE ON books BEGIN SELECT RAISE(ABORT, 'refused'); END;")
        .unwrap();
    delete(&mut rt, second);
    assert!(!dialog_open(&rt), "the dialog stayed open");
    assert_eq!(
        grid_titles(&rt),
        ["Second Book", "First Book"],
        "the failed delete changed the grid"
    );
    assert!(
        rt.presented(&delete_badge(first)).is_some(),
        "the failure left edit mode"
    );
    assert!(
        rt.presented("edit-toggle").is_some(),
        "the failure took the library's controls away"
    );

    // The table is gone: `remove` and `list` both fail; the grid keeps what it had.
    db.execute_batch("DROP TRIGGER refuse; ALTER TABLE books RENAME TO mislaid;")
        .unwrap();
    delete(&mut rt, second);
    assert_eq!(grid_titles(&rt), ["Second Book", "First Book"]);
    assert!(
        rt.presented("library-notice").is_none(),
        "the failure replaced the grid with a message"
    );
    assert!(rt.presented(&delete_badge(first)).is_some());

    // Fixed: the same library deletes.
    db.execute_batch("ALTER TABLE mislaid RENAME TO books;").unwrap();
    delete(&mut rt, second);
    assert_eq!(grid_titles(&rt), ["First Book"]);
    assert_eq!(library.library().list().unwrap().len(), 1);
}

/// The keyboard reaches Delete: Tab past Add to Edit, Space, Tab to the first delete button, Space
/// again. After the delete, focus goes to the nearest edit control left (#318 §4): the delete
/// button of the book now in the deleted one's place.
#[test]
fn tab_then_space_deletes_through_the_dialog() {
    let library = TestLibrary::new();
    let (first, second) = two_books(&library);
    let mut rt = mac(&library);
    // All by keyboard: Tab past Add to Edit, Space enters edit mode, Tab past Settings (#206) on to
    // the first delete button.
    key_rest(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("library-add"));
    key_rest(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("edit-toggle"));
    key_rest(&mut rt, Key::Text(" ".into()));
    assert!(
        rt.presented(&delete_badge(first)).is_some(),
        "Space on Edit didn't enter edit mode"
    );
    key_rest(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("library-settings"));
    key_rest(&mut rt, Key::Tab);
    assert_eq!(
        rt.presented_focus_key(),
        Some(delete_badge(second).as_str()),
        "Tab misses the first delete button"
    );
    key_rest(&mut rt, Key::Text(" ".into()));
    assert!(dialog_open(&rt), "Space on a delete button opened no dialog");
    assert_eq!(rt.presented_focus_key(), Some("delete-cancel"));
    key_rest(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("delete-confirm"));
    key_rest(&mut rt, Key::Text(" ".into()));
    assert_eq!(grid_titles(&rt), ["First Book"]);
    assert_eq!(library.library().list().unwrap()[0].id, first);
    assert_eq!(rt.presented_focus_key(), Some(delete_badge(first).as_str()));
    // The last book gone, focus goes to Done.
    key_rest(&mut rt, Key::Text(" ".into()));
    key_rest(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("delete-confirm"));
    key_rest(&mut rt, Key::Text(" ".into()));
    assert!(library.library().list().unwrap().is_empty());
    assert_eq!(rt.presented_focus_key(), Some("edit-toggle"));
}

/// Focus after Delete goes to the nearest edit control left (#318 §4): with three books, deleting
/// the middle one lands on the trash of the book now in its place (the next), and deleting the
/// last in the grid lands on the trash of the book before it.
#[test]
fn focus_after_delete_goes_to_the_next_book_else_the_one_before() {
    let library = TestLibrary::new();
    // Newest first: the grid reads third, second, first.
    let ids: Vec<i64> = ["first", "second", "third"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            library.set_now(100 + i as i64);
            library.seed(name, &epub(&format!("{name} book"), "A. Writer"))
        })
        .collect();
    let (first, second, third) = (ids[0], ids[1], ids[2]);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let delete = |rt: &mut Rt, id: i64| {
        let badge = centre_of(rt, &delete_badge(id));
        act(rt, click, badge);
        let confirm = centre_of(rt, "delete-confirm");
        act(rt, click, confirm);
    };
    // The middle one: the next book (first) takes its place.
    delete(&mut rt, second);
    assert_eq!(
        rt.presented_focus_key(),
        Some(delete_badge(first).as_str()),
        "the middle"
    );
    // The last in the grid (first): the book before it (third).
    delete(&mut rt, first);
    assert_eq!(rt.presented_focus_key(), Some(delete_badge(third).as_str()), "the last");
}

/// An entry whose managed copy is already gone can still be cleared (ADR-0006, ook-reader's
/// `remove_succeeds_when_the_managed_copy_is_already_missing`, through the screen).
#[test]
fn delete_works_with_missing_file() {
    let library = TestLibrary::new();
    let (first, _) = two_books(&library);
    std::fs::remove_file(library.config().books_dir.join("book-1.epub")).unwrap();
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let badge = centre_of(&rt, &delete_badge(first));
    act(&mut rt, click, badge);
    let confirm = centre_of(&rt, "delete-confirm");
    act(&mut rt, click, confirm);
    assert_eq!(grid_titles(&rt), ["Second Book"]);
    assert_eq!(library.library().list().unwrap().len(), 1);
}

/// The dialog reads on the Day paper: dark text on a light panel, a scrim that dims the library
/// (rune-kit's default look is a decision to check, CODING_STANDARDS).
#[test]
fn delete_dialog_is_legible_on_the_day_paper() {
    let library = TestLibrary::new();
    let (first, _) = two_books(&library);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let badge = centre_of(&rt, &delete_badge(first));
    act(&mut rt, click, badge);
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    let pixels = rt.capture_subtree_pixels("library").expect("the library draws");
    let (width, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    let at = |[x, y, w, h]: [f32; 4]| {
        let (mut lo, mut hi) = ([u8::MAX; 3], [0u8; 3]);
        for py in (y * 2.0) as usize..((y + h) * 2.0) as usize {
            for px in (x * 2.0) as usize..((x + w) * 2.0) as usize {
                let i = (py * width as usize + px) * 4;
                for c in 0..3 {
                    lo[c] = lo[c].min(rgba[i + c]);
                    hi[c] = hi[c].max(rgba[i + c]);
                }
            }
        }
        (lo, hi)
    };
    let title = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Delete book?"))
        .expect("the title is drawn");
    // The panel's own fill, in its padding above the title.
    let (_, light) = at([title.rect[0], title.rect[1] - 10.0, 40.0, 4.0]);
    assert!(light.iter().all(|&c| c > 225), "the panel isn't light: {light:?}");
    let (dark, _) = at(title.rect);
    assert!(dark.iter().all(|&c| c < 110), "the title has no dark ink: {dark:?}");
    let body = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("First Book will be removed"))
        })
        .expect("the description is drawn");
    let (dark, _) = at(body.rect);
    assert!(dark.iter().all(|&c| c < 160), "the description has no ink: {dark:?}");
    // The scrim dims the library: a corner of the paper isn't the paper any more.
    let (_, corner) = at([2.0, MAC.1 - 20.0, 20.0, 10.0]);
    assert!(corner.iter().all(|&c| c < 245), "no scrim over the library: {corner:?}");
}

/// Presses Add with `press` and checks the dialog it asks the platform for: an Open dialog,
/// several files at once, offering EPUBs only (#107).
pub(crate) fn press_add(rt: &mut Rt, press: fn(&mut Rt, (f32, f32))) {
    let at = centre_of(rt, "library-add");
    press(rt, at);
    let (kind, options) = rt.file_dialog().expect("Add opened no file dialog");
    assert_eq!(kind, rune::FileDialogKind::Open);
    assert!(rt.file_dialog_multiple(), "the dialog picks one file");
    let extensions: Vec<&str> = options
        .filters
        .iter()
        .flat_map(|(_, exts)| exts.iter().map(String::as_str))
        .collect();
    assert_eq!(extensions, ["epub"], "the dialog offers more than EPUBs");
}

/// Answers the open file dialog as the platform's does (`None` is Cancel), and waits for the
/// import it starts.
pub(crate) fn pick(rt: &mut Rt, paths: Option<Vec<std::path::PathBuf>>) {
    rt.resolve_file_dialog_files(paths).expect("a file dialog is open");
    settle(rt);
}

/// Writes `bytes` to `<dir>/<name>`, as a file the reader has, and returns its path.
pub(crate) fn file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The text of the header's status line, if it shows.
pub(crate) fn status_line(rt: &Rt) -> Option<String> {
    rt.presented("library-status")?;
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("library-status"))
        .and_then(|e| e.text)
}

/// Add, then a book picked in the system picker: it's copied in and shows in the grid, by a
/// click on the Mac and a finger on the phone, and the status line says so.
#[test]
fn import_shows_book_in_grid() {
    let files = tempfile::tempdir().unwrap();
    let source = file(files.path(), "book.epub", &epub("Picked Book", "A. Picker"));
    for (make, press) in [
        (mac as fn(&TestLibrary) -> Rt, click as fn(&mut Rt, (f32, f32))),
        (phone, tap),
    ] {
        let library = TestLibrary::new();
        let mut rt = make(&library);
        assert!(rt.presented("library-notice").is_some(), "the library isn't empty");

        press_add(&mut rt, press);
        pick(&mut rt, Some(vec![source.clone()]));

        assert_eq!(grid_titles(&rt), ["Picked Book"]);
        assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
        let books = library.library().list().unwrap();
        assert_eq!(books.len(), 1);
        let copy = library.config().books_dir.join(&books[0].file_name);
        assert_eq!(std::fs::read(copy).unwrap(), std::fs::read(&source).unwrap());
    }
}

/// One bad file costs only itself (#102 story 19): Sherlock Holmes, a book without a cover (every
/// [`epub`] has none) and a file that isn't an EPUB, picked together, bring in two covers, and the status line counts
/// the one that failed. The failure leaves nothing behind in the data folder.
#[test]
fn batch_import_reports_failures() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let holmes = std::fs::read(ook_testkit::fixture("pg1661.epub")).unwrap();
    let sources = vec![
        file(files.path(), "holmes.epub", &holmes),
        file(files.path(), "plain.epub", &epub("A Plain Book", "A. Writer")),
        file(files.path(), "notes.epub", b"just some notes, not a zip"),
    ];
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(&mut rt, Some(sources));

    assert_eq!(status_line(&rt).as_deref(), Some("Imported 2 books, 1 failed"));
    let mut titles = grid_titles(&rt);
    titles.sort();
    assert_eq!(titles, ["A Plain Book", "The Adventures of Sherlock Holmes"]);
    let mut names: Vec<String> = std::fs::read_dir(&library.config().books_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [".staging", "book-1.cover.jpg", "book-1.epub", "book-2.epub"],
        "two copies and Holmes's cover, nothing of the failed file"
    );
    let staging = library.config().books_dir.join(".staging");
    assert_eq!(std::fs::read_dir(staging).unwrap().count(), 0, "staging isn't empty");
}

/// Cancelling the picker changes nothing (#102 story 21): no book, and the status line from the
/// last import stays as it was.
#[test]
fn cancelled_picker_imports_nothing() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let mut rt = phone(&library);
    press_add(&mut rt, tap);
    pick(&mut rt, None);
    assert!(rt.presented("library-notice").is_some(), "the library isn't empty");
    assert_eq!(status_line(&rt), None);
    assert!(library.library().list().unwrap().is_empty());

    let source = file(files.path(), "book.epub", &epub("Picked Book", "A. Picker"));
    press_add(&mut rt, tap);
    pick(&mut rt, Some(vec![source]));
    press_add(&mut rt, tap);
    pick(&mut rt, None);
    assert_eq!(grid_titles(&rt), ["Picked Book"]);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
}

/// A file whose staging panics (a parser on a hostile EPUB) fails alone (#107's review, S1; #102
/// story 19): the other file in the batch comes in, the run ends with the panic counted as one
/// failure, and a later Add imports as usual.
#[test]
fn a_file_that_panics_the_importer_fails_alone() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![
            file(files.path(), testing::fault::PANICS_THE_IMPORTER, b"whatever"),
            file(files.path(), "good.epub", &epub("Good Book", "A. Writer")),
        ]),
    );
    assert_eq!(grid_titles(&rt), ["Good Book"]);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book, 1 failed"));

    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "later.epub", &epub("Later Book", "B. Writer"))]),
    );
    let mut titles = grid_titles(&rt);
    titles.sort();
    assert_eq!(titles, ["Good Book", "Later Book"]);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
}

/// A library worker that dies outright still ends its run (#107's review, S1): every file it owed
/// counts as failed, the status line says so instead of "Importing…" forever, and the next Add
/// starts a new worker that imports its batch.
#[test]
fn a_dead_worker_ends_its_run_and_the_next_add_starts_another() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![
            file(files.path(), testing::fault::KILLS_THE_WORKER, b"whatever"),
            file(files.path(), "unreached.epub", &epub("Unreached", "A. Writer")),
        ]),
    );
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 0 books, 2 failed"));
    assert!(rt.presented("library-notice").is_some(), "a book came in");

    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "later.epub", &epub("Later Book", "B. Writer"))]),
    );
    assert_eq!(grid_titles(&rt), ["Later Book"]);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
}

/// Picking a file that's already in the library updates it (#102 story 20, ADR-0006's upsert
/// key): one cover, the same book, its copy replaced by the file as it is now.
#[test]
fn reimport_does_not_duplicate() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let source = file(files.path(), "book.epub", &epub("First Title", "A. Writer"));
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(&mut rt, Some(vec![source.clone()]));
    let id = rt.state.library_books()[0].id;

    file(files.path(), "book.epub", &epub("Second Title", "A. Writer"));
    press_add(&mut rt, click);
    pick(&mut rt, Some(vec![source]));

    assert_eq!(grid_titles(&rt), ["Second Title"]);
    assert_eq!(rt.state.library_books()[0].id, id, "the book got a new id");
    assert!(rt.presented(&cover(id)).is_some());
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
}

/// The library stays usable while a batch imports (#102 story 22): the status line shows the
/// progress, a second Add's batch queues behind the first and reports with it, and a cover opens
/// its book and Close comes back, all while the worker holds the files. Opening the book cleared
/// the status line. The batch then finishes while the book is open again: the grid has the new
/// books when the library shows, and the status line says what came in.
#[test]
fn library_takes_input_while_importing() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let files = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(testing::hold_imports(library.services()), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);

    press_add(&mut rt, tap);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "one.epub", &epub("Book One", "A. Writer"))]),
    );
    assert_eq!(status_line(&rt).as_deref(), Some("Importing 1 of 1…"));
    press_add(&mut rt, tap);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "two.epub", &epub("Book Two", "B. Writer"))]),
    );
    assert_eq!(status_line(&rt).as_deref(), Some("Importing 1 of 2…"));
    assert_eq!(grid_titles(&rt), ["The Adventures of Sherlock Holmes"]);

    let close_book = |rt: &mut Rt| {
        let close = centre_of(rt, "chrome-close");
        tap(rt, close);
        assert!(rt.state.book().is_none(), "Close left the book open");
    };
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, tap, at);
    assert_on_first_page(&rt, "opened while importing");
    close_book(&mut rt);
    assert_eq!(status_line(&rt), None, "opening a book didn't clear the status line");

    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, tap, at);
    testing::release_imports(&mut rt);
    settle(&mut rt);
    close_book(&mut rt);

    let mut titles = grid_titles(&rt);
    titles.sort();
    assert_eq!(titles, ["Book One", "Book Two", "The Adventures of Sherlock Holmes"]);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 2 books"));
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

/// Frames (at 60 Hz) for rune-kit's press feedback and the library's own transitions to land
/// (about 0.7 s: see `TRANSITION_FRAMES`).
const PRESS_FEEDBACK_FRAMES: usize = TRANSITION_FRAMES;

/// The library draws nothing at rest: empty, with a cover decoding and decoded, after coming back
/// from a book, in edit mode and with the delete dialog open.
#[test]
fn not_animating_in_library_states() {
    let library = TestLibrary::new();
    let mut rt = phone(&library);
    assert!(rt.presented("library-notice").is_some());
    assert_still_for(&mut rt, 10.0, "the empty library");

    let id = library.seed_fixture("holmes");
    // Its cover decoding, held, and then decoded (#110).
    let mut rt = testing::headless(testing::hold_covers(library.services()), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    assert_still_for(&mut rt, 10.0, "a cover decoding");
    testing::release_covers(&mut rt);
    settle(&mut rt);
    assert!(shows_holmes(&mut rt, 3.0, &cover(id)) < SAME_ART, "the art didn't land");
    assert_still_for(&mut rt, 10.0, "the grid with its art");
    let mut rt = phone(&library);
    assert_still_for(&mut rt, 10.0, "the grid");

    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, tap, at);
    let close = centre_of(&rt, "chrome-close");
    tap(&mut rt, close);
    assert!(rt.state.book().is_none());
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "the library after a book");

    // Edit mode, and the delete dialog open over it (#109).
    let edit = centre_of(&rt, "edit-toggle");
    tap(&mut rt, edit);
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "edit mode");
    let badge = centre_of(&rt, &delete_badge(id));
    tap(&mut rt, badge);
    assert!(dialog_open(&rt));
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "the delete dialog");

    // An import held mid-batch, its progress in the status line; then the batch done, its
    // summary shown.
    let files = tempfile::tempdir().unwrap();
    let mut rt = testing::headless(testing::hold_imports(library.services()), PHONE, 3.0);
    settle(&mut rt);
    press_add(&mut rt, tap);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "one.epub", &epub("Book One", "A. Writer"))]),
    );
    assert!(status_line(&rt).is_some_and(|s| s.starts_with("Importing")));
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "an import under way");
    testing::release_imports(&mut rt);
    settle(&mut rt);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));
    assert_still_for(&mut rt, 10.0, "the status line after a batch");
}

// The reading position (#108): saved for a library book each time navigation moves it, and the
// book opens on it. Each test opens the book by a finger on its cover, as the phone does.

/// Opens library book `id` by a tap on its cover, from the library.
pub(crate) fn open_book(rt: &mut Rt, id: i64) {
    let at = centre_of(rt, &cover(id));
    open_by(rt, tap, at);
}

/// Closes the open book by a tap on the chrome's Close.
pub(crate) fn close_book(rt: &mut Rt) {
    let close = centre_of(rt, "chrome-close");
    tap(rt, close);
    assert!(rt.state.book().is_none(), "Close left the book open");
}

/// A tap in the page's right edge zone (the outer 20 % of the phone's width), which turns forward.
fn edge_tap(rt: &mut Rt) {
    let [x, y, w, h] = rect(rt, "book");
    tap(rt, (x + w * 0.95, y + h * 0.5));
}

/// The spot on screen and the committed reading position of the open book.
fn place(rt: &Rt) -> (ook_core::Spot, ook_core::Position) {
    let book = rt.state.book().expect("a book is open");
    assert!(matches!(book.status(), ook_ui::Status::Ready), "{:?}", book.status());
    (
        book.spot().expect("a page landed"),
        book.position().expect("a position is committed").clone(),
    )
}

/// The text of the page on screen.
fn page_text(rt: &Rt) -> String {
    let book = rt.state.book().expect("a book is open");
    book.page(book.spot().expect("a page landed"))
        .expect("its chapter is held")
        .text
        .clone()
}

/// Whether the page on screen holds `anchor`'s char (ADR-0003: the page is derived from it).
fn holds(rt: &Rt, anchor: &ook_core::TextAnchor) -> bool {
    let book = rt.state.book().expect("a book is open");
    let page = book
        .page(book.spot().expect("a page landed"))
        .expect("its chapter is held");
    page.segments
        .iter()
        .any(|s| *s.path == *anchor.path && s.source.contains(&anchor.offset))
}

/// Turns the open book by → until it's on spine `spine`, then by `taps` edge taps: across a
/// chapter boundary, by keys and by finger.
fn read_into(rt: &mut Rt, spine: usize, taps: usize) {
    while rt.state.book().unwrap().spine_index() != Some(spine) {
        let before = rt.state.book().unwrap().spot();
        key(rt, Key::Right);
        assert_ne!(rt.state.book().unwrap().spot(), before, "→ didn't turn");
    }
    for _ in 0..taps {
        let before = rt.state.book().unwrap().spot();
        edge_tap(rt);
        assert_ne!(rt.state.book().unwrap().spot(), before, "the edge tap didn't turn");
    }
}

/// A book closed and opened again lands on the same page with the same reading position: here
/// after turning by keys across a chapter boundary and on by edge taps.
#[test]
fn reopen_restores_page() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    read_into(&mut rt, 2, 2);
    let left = place(&rt);
    assert!(left.0.page > 0, "{left:?}");

    close_book(&mut rt);
    open_book(&mut rt, id);
    assert_eq!(place(&rt), left);
}

/// #198: the page is shorter than it was before the chrome took a row above it, so a position
/// saved at one page height opens at another. The position is a text anchor, so the book lands
/// on the page holding it, the position unchanged: here a Mac window whose titlebar band goes
/// between close and reopen, so the page is laid out 28 pt taller.
#[test]
fn reopen_at_a_new_page_height_lands_on_the_same_text() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    for _ in 0..6 {
        key(&mut rt, Key::Right);
    }
    let (left, position) = place(&rt);
    let height = rt.state.book().unwrap().page(left).unwrap().height;
    let close = centre_of(&rt, "chrome-close");
    click(&mut rt, close);

    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    let at = centre_of(&rt, &cover(id));
    open_by(&mut rt, click, at);
    let (spot, reopened) = place(&rt);
    let book = rt.state.book().unwrap();
    let page = book.page(spot).unwrap();
    assert_eq!(page.height, height + 28.0, "laid out at the new height");
    assert_eq!(reopened, position, "the reading position moved");
    assert_eq!(spot.spine_index, position.spine_index);
    assert!(
        page.segments
            .iter()
            .any(|s| *s.path == *position.anchor.path && s.source.contains(&position.anchor.offset)),
        "page {spot:?} doesn't hold {:?}",
        position.anchor
    );
}

/// Close saves too (#102), and that save is the only one a turn in Close's own frame gets: Rune
/// runs the frame's whole action queue (the →, then Close's release) before its one `poll`, so
/// the book is gone by the time `poll` would have saved the turn. Reopened, the book lands where
/// a turn and a Close in separate frames leave it.
#[test]
fn turn_in_the_frame_of_close_is_saved() {
    let run = |batched: bool| {
        let library = TestLibrary::new();
        let id = library.seed_fixture("holmes");
        let mut rt = phone(&library);
        open_book(&mut rt, id);
        read_into(&mut rt, 2, 1);
        let close = centre_of(&rt, "chrome-close");
        let before = place(&rt);
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        if !batched {
            settle(&mut rt);
            assert_ne!(place(&rt), before, "→ didn't turn");
        }
        // No frame between the key and the tap: one action queue, one poll after it.
        rt.touch(1, TouchPhase::Started, close.0, close.1, 0.0);
        rt.touch(1, TouchPhase::Ended, close.0, close.1, 0.0);
        settle(&mut rt);
        assert!(rt.state.book().is_none(), "Close left the book open");
        drop(rt);

        let mut rt = phone(&library);
        open_book(&mut rt, id);
        let reopened = place(&rt);
        assert_ne!(
            reopened, before,
            "the turn in Close's frame was lost (batched: {batched})"
        );
        reopened
    };
    assert_eq!(run(true), run(false));
}

/// Killing the app loses nothing (#102: no lifecycle hook): the runtime is dropped with the book
/// open, never closed, and a new one over the same data folder opens it on the same text.
#[test]
fn position_survives_restart() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    read_into(&mut rt, 2, 3);
    let (left, text) = (place(&rt), page_text(&rt));
    drop(rt);

    let mut rt = phone(&library);
    open_book(&mut rt, id);
    assert_eq!(place(&rt), left);
    assert_eq!(page_text(&rt), text);
}

/// The position is the text, not a page number (ADR-0003): reopened at another size and scale,
/// the book lands on the page holding the stored anchor, and keeps that anchor.
#[test]
fn restored_page_holds_across_sizes() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    read_into(&mut rt, 2, 5);
    let (spot, left) = place(&rt);
    drop(rt);

    // An iPad-sized window at 2×, opened by a finger too.
    let mut rt = testing::headless(library.services(), (1024.0, 768.0), 2.0);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    open_book(&mut rt, id);
    let (wide, position) = place(&rt);
    assert_eq!(position, left);
    assert_eq!(wide.spine_index, spot.spine_index);
    assert!(holds(&rt, &left.anchor), "page {wide:?} doesn't hold {}", left.anchor);
    assert_ne!(wide.page, spot.page, "the sizes paginate alike; the test shows nothing");
}

/// A resize or a rotation re-paginates and never moves the position (ADR-0003), so it writes
/// nothing. Another connection stores a stand-in position after the last turn: a write from the
/// app would replace it.
#[test]
fn resize_writes_no_position() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    read_into(&mut rt, 2, 3);
    let (_, left) = place(&rt);
    assert_eq!(
        library.library().position(id).unwrap(),
        Some(left.clone()),
        "the turn wasn't saved"
    );
    let stand_in = ook_core::Position {
        spine_index: 7,
        anchor: "1/2:3".parse().unwrap(),
    };
    library.library().save_position(id, &stand_in, 5).unwrap();

    for (size, insets) in [(LANDSCAPE, LANDSCAPE_INSETS), (PHONE, PORTRAIT_INSETS)] {
        rt.set_viewport(size, 3.0);
        rt.set_safe_area(insets);
        rt.frame(0.0);
        // Past the resize's debounce, on the virtual clock.
        rt.frame(0.2);
        settle(&mut rt);
        let (_, position) = place(&rt);
        assert_eq!(position, left, "the resize moved the position");
    }
    assert_eq!(
        library.library().position(id).unwrap(),
        Some(stand_in),
        "the resize wrote"
    );
}

/// A stored position that doesn't resolve never blocks opening (ADR-0003, #58): an anchor naming
/// no element of its chapter (the book was re-imported or edited) lands on that chapter's start,
/// and a spine index past the book's end opens it as if it had never been read, on its cover
/// (#182).
#[test]
fn stale_position_opens_at_chapter_start() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    for (stored, spine) in [((3, "9999/0:0"), 3), ((9999, "0:0"), 0)] {
        let position = ook_core::Position {
            spine_index: stored.0,
            anchor: stored.1.parse().unwrap(),
        };
        library.library().save_position(id, &position, 5).unwrap();
        let mut rt = phone(&library);
        open_book(&mut rt, id);
        let (spot, _) = place(&rt);
        assert_eq!(
            (spot.spine_index, spot.page),
            (spine, 0),
            "stored {position:?} opened elsewhere"
        );
    }
}

/// Chapter `spine` of the fixture, laid out at `size`.
fn chapter_at(spine: usize, (width, height): (f32, f32)) -> ook_layout::Chapter {
    use ook_layout::BookEngine;
    let book = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub")).expect("the fixture opens");
    let bytes = book.content_document(spine).expect("the spine item");
    let document = ook_layout::ContentDocument {
        href: &book.spine()[spine],
        bytes: &bytes,
    };
    ook_layout::ReaderEngine::new()
        .paginate(
            document,
            &book,
            &ook_core::Typography::default(),
            ook_layout::Viewport { width, height },
        )
        .expect("the chapter lays out")
}

/// A ToC jump to a section's `#fragment` is saved as the fragment's own anchor, not its page's
/// first char (#58), and a restart lands there.
#[test]
fn toc_jump_with_fragment_is_saved() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    let toc = rt.state.book().unwrap().toc();
    let story = toc.iter().position(|e| e.label == "I. A SCANDAL IN BOHEMIA").unwrap();
    let section = story + toc[story..].iter().position(|e| e.label == "III.").unwrap();
    let target = toc[section].target.clone();
    let fragment = target.fragment.clone().expect("the section's entry names a fragment");
    let button = centre_of(&rt, "chrome-toc");
    tap(&mut rt, button);
    let entry = centre_of(&rt, &format!("toc-{section}"));
    tap(&mut rt, entry);
    let (spot, jumped) = place(&rt);
    // The safe area less the chrome (#198).
    let anchor = chapter_at(target.spine_index, (390.0, 751.0 - 44.0))
        .fragment_anchor(&fragment)
        .unwrap();
    assert_eq!((jumped.spine_index, &jumped.anchor), (target.spine_index, &anchor));
    assert!(spot.page > 0, "the section starts its chapter: the test shows nothing");
    drop(rt);

    let mut rt = phone(&library);
    open_book(&mut rt, id);
    assert_eq!(place(&rt), (spot, jumped));
}

/// A reopened book draws nothing at rest on its restored page (#102).
#[test]
fn not_animating_after_reopen() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = phone(&library);
    open_book(&mut rt, id);
    read_into(&mut rt, 2, 2);
    let (left, _) = place(&rt);
    close_book(&mut rt);
    open_book(&mut rt, id);
    assert_eq!(place(&rt).0, left);
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    assert_still_for(&mut rt, 10.0, "the restored page");
}

/// The library's accessibility shape: the header (Add, named "Add books", the heading, the
/// status line as a status and the build stamp) and each cover a button named "Open <title>" in
/// the grid's list. The second book comes in through Add, so the status line shows.
#[test]
fn a11y_library() {
    let library = TestLibrary::new();
    library.set_now(100);
    library.seed("first", &epub("First Book", "A. Writer"));
    library.set_now(200);
    let files = tempfile::tempdir().unwrap();
    let second = file(files.path(), "second.epub", &epub("Second Book", "B. Writer"));
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(&mut rt, Some(vec![second]));
    for _ in 0..PRESS_FEEDBACK_FRAMES {
        rt.frame(1.0 / 60.0);
    }
    ook_testkit::assert_json_golden("crates/ook-ui/tests/golden/a11y/library.json", &crate::a11y_json(&rt));
}

/// The library in edit mode: Done, and a delete button on each cover labelled for its book.
#[test]
fn a11y_library_edit() {
    let library = TestLibrary::new();
    two_books(&library);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    click(&mut rt, edit);
    ook_testkit::assert_json_golden(
        "crates/ook-ui/tests/golden/a11y/library_edit.json",
        &crate::a11y_json(&rt),
    );
}

/// Add leaves edit mode (#102, deferred from #109): pressed in edit mode, by a click and by a
/// finger, it asks for the picker and the covers lose their delete buttons.
#[test]
fn add_leaves_edit_mode() {
    for (press, on_phone) in [(tap as fn(&mut Rt, (f32, f32)), true), (click, false)] {
        let library = TestLibrary::new();
        let (first, _) = two_books(&library);
        let mut rt = if on_phone { phone(&library) } else { mac(&library) };
        let edit = centre_of(&rt, "edit-toggle");
        act(&mut rt, press, edit);
        assert!(rt.presented(&delete_badge(first)).is_some());

        press_add(&mut rt, press);
        rest(&mut rt);
        assert!(
            rt.presented(&delete_badge(first)).is_none(),
            "Add left the library in edit mode"
        );
        pick(&mut rt, None);
        // Out of edit mode, not only drawn so: a cover opens its book.
        let at = centre_of(&rt, &cover(first));
        open_by(&mut rt, press, at);
    }
}

/// Opening edit mode clears the status line (#102, deferred from #109), and Done doesn't bring
/// it back.
#[test]
fn opening_edit_mode_clears_the_status_line() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let mut rt = mac(&library);
    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![file(files.path(), "book.epub", &epub("Picked Book", "A. Picker"))]),
    );
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 1 book"));

    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    assert_eq!(status_line(&rt), None, "edit mode kept the status line");
    let done = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, done);
    assert_eq!(status_line(&rt), None, "Done brought the status line back");
}

/// An import that lands while the delete dialog is open (#122's review): the list is read again
/// under it. The dialog stays, for the same book, when that book is still there. When it's gone
/// (here another connection removed it, as a second Ook could), the dialog goes with it and the
/// library is in edit mode, so Escape leaves edit mode instead of doing nothing.
#[test]
fn an_import_landing_under_the_delete_dialog() {
    let library = TestLibrary::new();
    let (first, second) = two_books(&library);
    let files = tempfile::tempdir().unwrap();
    let held = |library: &TestLibrary| {
        let mut rt = testing::headless(testing::hold_imports(library.services()), MAC, 2.0);
        settle(&mut rt);
        rt
    };
    let import_then_dialog = |rt: &mut Rt, name: &str, id: i64| {
        press_add(rt, click);
        pick(rt, Some(vec![file(files.path(), name, &epub(name, "C. Writer"))]));
        let edit = centre_of(rt, "edit-toggle");
        act(rt, click, edit);
        let badge = centre_of(rt, &delete_badge(id));
        act(rt, click, badge);
        assert!(dialog_open(rt));
    };

    // The book is still there: the dialog stays, for it.
    let mut rt = held(&library);
    import_then_dialog(&mut rt, "third.epub", first);
    testing::release_imports(&mut rt);
    settle(&mut rt);
    rest(&mut rt);
    assert!(
        grid_titles(&rt).contains(&"third.epub".to_owned()),
        "the import didn't land"
    );
    assert!(dialog_open(&rt), "the import closed the dialog");
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("First Book will be removed from this device."), "{tree}");
    let cancel = centre_of(&rt, "delete-cancel");
    act(&mut rt, click, cancel);
    assert_eq!(library.library().list().unwrap().len(), 3);
    drop(rt);

    // The book went: no dialog, edit mode, and Escape leaves it.
    let mut rt = held(&library);
    import_then_dialog(&mut rt, "fourth.epub", second);
    assert!(library.library().remove(second).unwrap());
    testing::release_imports(&mut rt);
    settle(&mut rt);
    rest(&mut rt);
    assert!(!dialog_open(&rt), "the dialog stayed for a book that's gone");
    assert!(
        rt.presented(&delete_badge(first)).is_some(),
        "the library left edit mode"
    );
    key_rest(&mut rt, Key::Escape);
    assert!(
        rt.presented(&delete_badge(first)).is_none(),
        "Escape didn't leave edit mode"
    );
}

// Covers (#110): the book's own art, decoded on the library worker to fill the cell at the
// display's scale, and the placeholder until then, or when the art can't be had.

/// The pixels of the cover keyed `key` as drawn at `scale`: (width, height, RGBA) in device
/// pixels, from the cell's top-left.
fn drawn_cover(rt: &mut Rt, scale: f32, key: &str) -> Cell {
    let at = rect(rt, key);
    cell_of(&capture(rt), at, scale)
}

/// The library as drawn: its width in device pixels and its RGBA.
fn capture(rt: &mut Rt) -> (usize, Vec<u8>) {
    let pixels = rt.capture_subtree_pixels("library").expect("the library draws");
    let (width, _, rgba) = pixels.to_rgba().expect("CPU pixels");
    (width as usize, rgba)
}

/// A cell's pixels: (width, height, RGBA) in device pixels.
type Cell = (usize, usize, Vec<u8>);

/// The part of `captured` (see [`capture`]) at `rect` (window points) at `scale`.
fn cell_of((width, rgba): &(usize, Vec<u8>), [x, y, w, h]: [f32; 4], scale: f32) -> Cell {
    let (x0, y0) = ((x * scale).round() as usize, (y * scale).round() as usize);
    let (cw, ch) = ((w * scale).round() as usize, (h * scale).round() as usize);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for py in y0..y0 + ch {
        let row = (py * width + x0) * 4;
        out.extend_from_slice(&rgba[row..row + cw * 4]);
    }
    (cw, ch, out)
}

/// The mean difference per channel between the cover drawn in `key`'s cell and `want`, over the
/// cell less a 6 pt margin (the rounded corners).
fn cover_differs_by(rt: &mut Rt, scale: f32, key: &str, want: &ook_layout::Raster) -> f32 {
    differs(&drawn_cover(rt, scale, key), scale, want)
}

/// [`cover_differs_by`] for a cell already cut out.
fn differs((cw, ch, got): &Cell, scale: f32, want: &ook_layout::Raster) -> f32 {
    let (cw, ch) = (*cw, *ch);
    let margin = (6.0 * scale) as usize;
    let (mut sum, mut n) = (0u64, 0u64);
    for y in margin..ch - margin {
        for x in margin..cw - margin {
            let g = &got[(y * cw + x) * 4..][..3];
            let (wx, wy) = (x.min(want.width as usize - 1), y.min(want.height as usize - 1));
            let w = &want.rgba[(wy * want.width as usize + wx) * 4..][..3];
            sum += g.iter().zip(w).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>();
            n += 3;
        }
    }
    sum as f32 / n as f32
}

/// The mean RGB over the cover in `key`'s cell, its corners left out.
pub(crate) fn cover_colour(rt: &mut Rt, scale: f32, key: &str) -> [u8; 3] {
    let (cw, ch, got) = drawn_cover(rt, scale, key);
    let margin = (6.0 * scale) as usize;
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    for y in margin..ch - margin {
        for x in margin..cw - margin {
            for c in 0..3 {
                sum[c] += u64::from(got[(y * cw + x) * 4 + c]);
            }
            n += 1;
        }
    }
    sum.map(|v| (v / n) as u8)
}

/// pg1661's cover decoded to fill a box the size of `key`'s cell at `scale`, as the decoder makes
/// it (#104).
fn holmes_cover_for(rt: &Rt, scale: f32, key: &str) -> ook_layout::Raster {
    let [_, _, w, h] = rect(rt, key);
    let book = ook_core::Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    let cover = book.metadata().cover.expect("pg1661 has a cover");
    let size = ook_layout::ImageBox::new((w * scale).round() as u32, (h * scale).round() as u32);
    ook_layout::decode_image_filling(&cover.bytes, Some(&cover.media_type), size).unwrap()
}

/// How close a cover drawn from the decoder's raster at its cell's size comes to it. The cell is
/// a whole number of device pixels, so the art is drawn a pixel to a pixel and the difference is
/// 0; the 2× raster stretched over a 3× cell is about 1.8 off, and the placeholder far more.
const SAME_ART: f32 = 0.5;

/// Whether `key`'s cell shows Sherlock Holmes's cover, decoded for that cell at `scale`.
fn shows_holmes(rt: &mut Rt, scale: f32, key: &str) -> f32 {
    let want = holmes_cover_for(rt, scale, key);
    cover_differs_by(rt, scale, key, &want)
}

/// A cover shows the book's own art, sharp at the screen's scale (#102 story 5): pg1661's cell
/// holds the cover decoded at the cell's size at the Mac's 2×, at 3× once the window moves to a
/// 3× display (decoded again for it), and on the phone at 3×. Its title isn't drawn over it.
#[test]
fn cover_shows_book_art() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = mac(&library);
    let at_2x = shows_holmes(&mut rt, 2.0, &cover(id));
    assert!(at_2x < SAME_ART, "at 2× the cell is {at_2x} from the art");
    assert!(
        rt.presented(&format!("cover-{id}-title")).is_none(),
        "the title is drawn over the art"
    );

    rt.set_viewport(MAC, 3.0);
    settle(&mut rt);
    let at_3x = shows_holmes(&mut rt, 3.0, &cover(id));
    assert!(
        at_3x < SAME_ART,
        "at 3× the cell is {at_3x} from the art decoded for 3×"
    );

    let mut rt = phone(&library);
    let phone_3x = shows_holmes(&mut rt, 3.0, &cover(id));
    assert!(phone_3x < SAME_ART, "on the phone the cell is {phone_3x} from the art");
}

/// A square cover would lose a third of its width to a crop, and with it its title: it's fitted
/// whole in the middle of its cell, on the placeholder's tint, with no title drawn over it.
#[test]
fn a_cover_of_another_shape_is_fitted_whole() {
    let library = TestLibrary::new();
    let square = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="300"><rect width="300" height="300" fill="#d02010"/></svg>"##;
    let id = library.seed(
        "square",
        &epub_with_cover(
            "Square Art",
            "A. Painter",
            Some(("cover.svg", "image/svg+xml", square.as_bytes())),
        ),
    );
    let mut rt = mac(&library);
    assert!(
        rt.presented(&format!("cover-{id}-title")).is_none(),
        "the title is drawn"
    );
    let [x, y, w, h] = rect(&rt, &cover(id));
    let (cw, ch, got) = drawn_cover(&mut rt, 2.0, &cover(id));
    let at = |fx: f32, fy: f32| {
        let (px, py) = ((fx * cw as f32) as usize, (fy * ch as f32) as usize);
        let p = &got[(py * cw + px) * 4..][..3];
        [p[0], p[1], p[2]]
    };
    let red = at(0.5, 0.5);
    assert!(red[0] > 180 && red[1] < 80, "the middle isn't the art: {red:?}");
    // The art is as wide as the cell, so a sixth of the height above and below is the tint.
    for (what, p) in [("above", at(0.5, 0.06)), ("below", at(0.5, 0.94))] {
        assert!(
            p.iter().all(|&c| (200..255).contains(&c)),
            "{what} the art is {p:?}, not the tint ({x}, {y}, {w}, {h})"
        );
    }
    // A pixel in from the side: the art runs to the edge, crisp (no soft clip fading it).
    let edge = at(1.5 / cw as f32, 0.5);
    assert!(
        edge[0] > 180 && edge[1] < 80,
        "the art doesn't reach the cell's sides: {edge:?}"
    );
}

/// A cover SVG of one colour, 2:3, behind a licence comment longer than a kilobyte, so only its
/// media type says it's an SVG (#104's sniffing reads the first kilobyte).
pub(crate) fn solid_svg(colour: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0"?><!-- {} --><svg xmlns="http://www.w3.org/2000/svg" width="200" height="300"><rect width="200" height="300" fill="{colour}"/></svg>"#, "Licensed to the reader. ".repeat(50)).into_bytes()
}

/// A PNG's signature and a header claiming `width × height` 8-bit grey, and no pixels: too large
/// to be a cover, refused from its header (#104's limits).
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let crc = |bytes: &[u8]| {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    };
    let chunk = |kind: &[u8], data: &[u8]| {
        let body = [kind, data].concat();
        [&(data.len() as u32).to_be_bytes()[..], &body, &crc(&body).to_be_bytes()].concat()
    };
    let ihdr = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
    [
        &b"\x89PNG\r\n\x1a\n"[..],
        &chunk(b"IHDR", &ihdr),
        &chunk(b"IDAT", &[]),
        &chunk(b"IEND", &[]),
    ]
    .concat()
}

/// A cover that can't be had shows the placeholder, its title and author on the tint (#104's
/// `Corrupt` and `TooLarge`, and a cover file gone from the data folder), beside a book whose art
/// shows. The library still comes to rest.
#[test]
fn undecodable_cover_shows_placeholder() {
    let library = TestLibrary::new();
    let holmes = library.seed_fixture("holmes");
    let corrupt = library.seed(
        "corrupt",
        &epub_with_cover(
            "Corrupt Cover",
            "A. Writer",
            Some(("cover.jpg", "image/jpeg", b"not a JPEG at all")),
        ),
    );
    let huge = library.seed(
        "huge",
        &epub_with_cover(
            "Huge Cover",
            "A. Writer",
            Some(("cover.png", "image/png", &png_header(9000, 9000))),
        ),
    );
    let gone = library.seed(
        "gone",
        &epub_with_cover(
            "Gone Cover",
            "A. Writer",
            Some(("cover.svg", "image/svg+xml", &solid_svg("#c03020"))),
        ),
    );
    let books = library.library().list().unwrap();
    let gone_cover = books
        .iter()
        .find(|b| b.id == gone)
        .unwrap()
        .cover_name
        .clone()
        .expect("a cover was written");
    std::fs::remove_file(library.config().books_dir.join(gone_cover)).unwrap();
    for id in [corrupt, huge, gone] {
        let name = &books.iter().find(|b| b.id == id).unwrap().cover_name;
        assert!(name.is_some(), "book {id}'s cover wasn't stored, so this tests nothing");
    }

    let mut rt = mac(&library);
    assert!(
        shows_holmes(&mut rt, 2.0, &cover(holmes)) < SAME_ART,
        "the good cover shows its art"
    );
    for (id, title) in [(corrupt, "Corrupt Cover"), (huge, "Huge Cover"), (gone, "Gone Cover")] {
        assert!(
            rt.presented(&format!("cover-{id}-title")).is_some(),
            "{title}: no placeholder title"
        );
        let [r, g, b] = cover_colour(&mut rt, 2.0, &cover(id));
        assert!(
            (200..250).contains(&r) && (200..250).contains(&g) && (200..255).contains(&b),
            "{title}: the cell is {:?}, not the placeholder's tint",
            [r, g, b]
        );
    }
    assert_still_for(&mut rt, 10.0, "the library with undecodable covers");
}

/// Importing a book again with new art shows the new art (#110: the cover file changed, so it's
/// decoded again), by a finger on the phone.
#[test]
fn reimport_redecodes_cover() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let mut rt = phone(&library);
    let red = epub_with_cover(
        "Art Book",
        "A. Painter",
        Some(("cover.svg", "image/svg+xml", &solid_svg("#d02010"))),
    );
    let source = file(files.path(), "art.epub", &red);
    press_add(&mut rt, tap);
    pick(&mut rt, Some(vec![source.clone()]));
    let id = rt.state.library_books()[0].id;
    let [r, g, b] = cover_colour(&mut rt, 3.0, &cover(id));
    assert!(r > 180 && g < 80 && b < 80, "the first art isn't red: {:?}", [r, g, b]);

    let blue = epub_with_cover(
        "Art Book",
        "A. Painter",
        Some(("cover.svg", "image/svg+xml", &solid_svg("#1040d0"))),
    );
    file(files.path(), "art.epub", &blue);
    press_add(&mut rt, tap);
    pick(&mut rt, Some(vec![source]));
    assert_eq!(rt.state.library_books()[0].id, id, "the re-import made a new book");
    let [r, g, b] = cover_colour(&mut rt, 3.0, &cover(id));
    assert!(b > 180 && r < 80, "the re-imported art isn't blue: {:?}", [r, g, b]);
}

/// A memory warning while a book is open drops the library's decoded covers (#102), and they're
/// decoded again when the library shows: until then the placeholder shows. Without the warning
/// the art is there the moment the book closes. The library worker's decodes are held, so what
/// shows in between doesn't depend on timing.
#[test]
fn memory_warning_drops_covers_while_reading() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(testing::hold_covers(library.services()), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    assert!(
        rt.presented(&format!("cover-{id}-title")).is_some(),
        "a held decode shows the placeholder"
    );
    testing::release_covers(&mut rt);
    settle(&mut rt);
    assert!(shows_holmes(&mut rt, 3.0, &cover(id)) < SAME_ART, "the art shows");

    // Read and come back: the art is kept.
    testing::hold_covers_again(&mut rt);
    open_book(&mut rt, id);
    close_book(&mut rt);
    assert!(
        shows_holmes(&mut rt, 3.0, &cover(id)) < SAME_ART,
        "the art went without a warning"
    );

    // Read, a memory warning, and come back: the placeholder, until the art is decoded again.
    open_book(&mut rt, id);
    rt.update_if(ook_ui::on_memory_warning);
    close_book(&mut rt);
    assert!(
        rt.presented(&format!("cover-{id}-title")).is_some(),
        "the art was kept through the memory warning"
    );
    testing::release_covers(&mut rt);
    settle(&mut rt);
    assert!(
        shows_holmes(&mut rt, 3.0, &cover(id)) < SAME_ART,
        "the art wasn't decoded again"
    );
}

/// While covers are still decoding the library takes input (#102 story 22's rule for covers):
/// Edit and Done work and a cover opens its book, and the art shows once the decodes land,
/// without moving the cover.
#[test]
fn library_takes_input_while_covers_decode() {
    let library = TestLibrary::new();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(testing::hold_covers(library.services()), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, tap, edit);
    assert!(rt.presented(&delete_badge(id)).is_some(), "Edit didn't open edit mode");
    act(&mut rt, tap, edit);
    assert!(rt.presented(&delete_badge(id)).is_none(), "Done didn't leave edit mode");
    open_book(&mut rt, id);
    close_book(&mut rt);
    assert!(
        rt.presented(&format!("cover-{id}-title")).is_some(),
        "the decode wasn't held"
    );
    let before = rect(&rt, &cover(id));
    testing::release_covers(&mut rt);
    settle(&mut rt);
    assert!(shows_holmes(&mut rt, 3.0, &cover(id)) < SAME_ART, "the art didn't land");
    // The art lands in the cell as it was: no re-layout of the grid (#110).
    assert_eq!(rect(&rt, &cover(id)), before, "the cover moved when its art landed");
}

/// A finger drag up the phone's grid by `dy` points from `(x, y)`, as the phone sends it, then
/// the scroll's glide runs out and the decodes it asked for land.
fn swipe_up(rt: &mut Rt, (x, y): (f32, f32), dy: f32) {
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for step in 1..=10 {
        rt.frame(1.0 / 60.0);
        let t = step as f64 / 60.0;
        rt.touch(1, TouchPhase::Moved, x, y - dy * step as f32 / 10.0, t);
    }
    rt.touch(1, TouchPhase::Ended, x, y - dy, 11.0 / 60.0);
    for _ in 0..180 {
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

/// Only the covers near the grid's viewport are decoded (the memory bound): a cover far down a
/// long library gets its art when a swipe brings it near, as the phone scrolls.
#[test]
fn scrolling_brings_far_covers_their_art() {
    let library = TestLibrary::new();
    for i in 0..14 {
        library.seed_fixture(&format!("copy-{i}"));
    }
    let mut rt = phone(&library);
    // The grid's last cover, seven rows down, past what counts as near.
    let last = cover(rt.state.library_books().last().unwrap().id);
    assert!(rect(&rt, &last)[1] > 2.0 * PHONE.1, "the last cover isn't far down");
    while rect(&rt, &last)[1] + rect(&rt, &last)[3] > PHONE.1 - PORTRAIT_INSETS[2] {
        let before = rect(&rt, &last)[1];
        swipe_up(&mut rt, (PHONE.0 * 0.5, 600.0), 400.0);
        assert!(rect(&rt, &last)[1] < before, "the swipe didn't scroll");
    }
    let off = shows_holmes(&mut rt, 3.0, &last);
    assert!(off < SAME_ART, "the cover scrolled into view is {off} from its art");
}

/// A cover decode queued behind an import whose worker dies is asked for again on a new worker
/// (#126's review): the Mac window moves to a 3× display while a batch is held, so a 3× decode
/// waits behind the batch; the worker dies on the batch's file, owing it; the art still lands.
#[test]
fn a_decode_lost_with_a_dead_worker_is_asked_again() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let id = library.seed_fixture("holmes");
    let mut rt = testing::headless(testing::hold_imports(library.services()), MAC, 2.0);
    settle(&mut rt);
    assert!(
        shows_holmes(&mut rt, 2.0, &cover(id)) < SAME_ART,
        "the 2× art didn't land"
    );
    press_add(&mut rt, click);
    pick(
        &mut rt,
        Some(vec![file(files.path(), testing::fault::KILLS_THE_WORKER, b"x")]),
    );
    rt.set_viewport(MAC, 3.0);
    settle(&mut rt);
    testing::release_imports(&mut rt);
    settle(&mut rt);
    assert_eq!(status_line(&rt).as_deref(), Some("Imported 0 books, 1 failed"));
    let off = shows_holmes(&mut rt, 3.0, &cover(id));
    assert!(
        off < SAME_ART,
        "the 3× art lost with the worker wasn't asked for again: {off}"
    );
}

/// The decoded covers stay within their budget, plus what's on screen (#126's review): with a
/// budget of about four covers, a Mac window showing twelve (the third row of four cut by its
/// bottom) keeps those, with their art, and no more: none of the four in the row below is kept.
/// (#323: an 800 pt window has four columns and a taller header, so the window is 800 pt high.)
#[test]
fn decoded_covers_stay_within_the_budget_plus_the_screen() {
    let library = TestLibrary::new();
    for i in 0..20 {
        library.seed_fixture(&format!("copy-{i}"));
    }
    let budget = 2 << 20;
    let window = (MAC.0, 800.0);
    let mut rt = testing::headless(testing::cover_budget(library.services(), budget), window, 2.0);
    settle(&mut rt);
    let (bytes, on_screen) = testing::cover_footprint(&rt);
    let [_, top, _, height] = rect(&rt, "library-grid");
    let shown: Vec<i64> = (rt.state.library_books().iter())
        .map(|b| b.id)
        .filter(|&id| {
            let [_, y, _, h] = rect(&rt, &cover(id));
            y + h > top && y < top + height
        })
        .collect();
    assert_eq!(shown.len(), 12, "three rows of four on screen");
    // The rows wholly in the window are checked by their pixels; the last is cut by its edge.
    let want = holmes_cover_for(&rt, 2.0, &cover(shown[0]));
    let drawn = capture(&mut rt);
    for &id in &shown {
        let at = rect(&rt, &cover(id));
        if at[1] + at[3] <= window.1 {
            let off = differs(&cell_of(&drawn, at, 2.0), 2.0, &want);
            assert!(off < SAME_ART, "cover {id} on screen has no art: {off}");
        }
    }
    assert!(
        on_screen > budget,
        "the screen alone should pass the budget: {on_screen}"
    );
    assert!(
        bytes <= budget.max(on_screen),
        "{bytes} bytes of covers kept, past the budget ({budget}) and the screen ({on_screen})"
    );
}

// The grid, the header and the edit button (#323, #318 §4).

/// A library of `n` books without art, in a window of `size` at 2×.
fn grid_runtime(n: usize, size: (f32, f32)) -> (TestLibrary, Vec<i64>, Rt) {
    let library = TestLibrary::new();
    (0..n).for_each(|i| {
        library.seed(&format!("book-{i}"), &epub(&format!("Book {i}"), "An Author"));
    });
    let mut rt = testing::headless(library.services(), size, 2.0);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    // In the grid's order: most recently added first, then by title.
    let ids = rt.state.library_books().iter().map(|b| b.id).collect::<Vec<_>>();
    (library, ids, rt)
}

/// How many covers share the first one's row, and the first row's cover size.
fn first_row(rt: &Rt, ids: &[i64]) -> (usize, [f32; 4]) {
    let first = rect(rt, &cover(ids[0]));
    let across = ids
        .iter()
        .filter(|id| rt.presented(&cover(**id)).is_some_and(|(r, _)| r[1] == first[1]))
        .count();
    (across, first)
}

/// The grid's columns follow #318 §4's table, on both sides of each breakpoint: six above 1050,
/// five to 851, four to 701, three to 496, two up to 495. A cover's slot is 2:3 within a point,
/// the grid is centred at its share of the width (89 % capped at 1180 above 1050, else 92 %),
/// a row gap is the table's, and nothing under a cover reads as a caption (every word in the grid
/// is inside a cover).
#[test]
fn columns_follow_the_width_on_both_sides_of_each_breakpoint() {
    // (width, columns, grid's share, row gap)
    let table = [
        (1400.0, 6, 1180.0 / 1400.0, 40.0),
        (1280.0, 6, 0.89, 40.0),
        (1051.0, 6, 0.89, 40.0),
        (1050.0, 5, 0.92, 30.0),
        (851.0, 5, 0.92, 30.0),
        (850.0, 4, 0.92, 28.0),
        (701.0, 4, 0.92, 28.0),
        (700.0, 3, 0.92, 24.0),
        (496.0, 3, 0.92, 24.0),
        (495.0, 2, 0.92, 24.0),
        (390.0, 2, 0.92, 24.0),
        (320.0, 2, 0.92, 24.0),
    ];
    let (_library, ids, mut rt) = grid_runtime(13, (1280.0, 900.0));
    for (width, columns, share, row_gap) in table {
        rt.set_viewport((width, 900.0), 2.0);
        settle(&mut rt);
        rt.frame(0.2);
        settle(&mut rt);
        let (across, first) = first_row(&rt, &ids);
        assert_eq!(across, columns, "{width} pt wide: {across} columns");
        assert!(
            (first[3] - first[2] * 1.5).abs() <= 1.0,
            "{width} pt: a cover slot {first:?} isn't 2:3"
        );
        // The header's 30 (24 compact) under its tools is the whole gap to the first row.
        let header = rect(&rt, "library-header");
        assert!(
            (first[1] - (header[1] + header[3])).abs() <= 0.5,
            "{width} pt: the first row {first:?} isn't flush with the header {header:?}"
        );
        let last = rect(&rt, &cover(ids[columns - 1]));
        let span = last[0] + last[2] - first[0];
        assert!(
            // Each cover is a whole number of device pixels, so the grid is up to 0.5 pt a cover short.
            (span - width * share).abs() <= 3.5 && (first[0] - (width - width * share) / 2.0).abs() <= 1.0,
            "{width} pt: the grid is {span} wide from {}, not {} centred",
            first[0],
            width * share
        );
        let below = rect(&rt, &cover(ids[columns]));
        assert_eq!(below[0], first[0], "{width} pt: the last row isn't left-aligned");
        assert!(
            (below[1] - (first[1] + first[3]) - row_gap).abs() <= 0.5,
            "{width} pt: the row gap is {}, not {row_gap}",
            below[1] - first[1] - first[3]
        );
        // No caption: every word in the grid is inside a cover.
        let covers: Vec<[f32; 4]> = ids
            .iter()
            .filter_map(|id| rt.presented(&cover(*id)).map(|(r, _)| r))
            .collect();
        for e in rt.elements() {
            let Some(words) = e.text else { continue };
            let Some((r, _)) = e.key.as_deref().and_then(|k| rt.presented(k)) else {
                continue;
            };
            if r[1] < rect(&rt, "library-grid")[1] {
                continue;
            }
            assert!(
                covers.iter().any(|c| r[0] >= c[0]
                    && r[1] >= c[1]
                    && r[0] + r[2] <= c[0] + c[2] + 0.5
                    && r[1] + r[3] <= c[1] + c[3] + 0.5),
                "{width} pt: {words:?} at {r:?} sits outside every cover"
            );
        }
    }
}

/// The header's rects overlap nothing at 320 pt (its tools wrap under the heading when they must)
/// and stay inside the window; the heading is 34/38 at 700 and narrower and 42/46 above.
#[test]
fn header_targets_do_not_overlap_at_320_and_the_heading_steps_down() {
    let (_library, _ids, mut rt) = grid_runtime(2, (320.0, 568.0));
    let keys = ["library-title", "library-add", "edit-toggle", "library-settings"];
    let rects: Vec<[f32; 4]> = keys.iter().map(|k| rect(&rt, k)).collect();
    for (i, a) in rects.iter().enumerate() {
        assert!(
            a[0] >= 0.0 && a[0] + a[2] <= 320.0,
            "{} {a:?} is off the window",
            keys[i]
        );
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
            assert!(apart, "{} {a:?} overlaps {} {b:?}", keys[i], keys[j]);
        }
    }
    for k in &keys[1..] {
        let r = rect(&rt, k);
        assert!(r[2] >= 44.0 && r[3] >= 44.0, "{k} is {}x{}", r[2], r[3]);
    }
    let title = |rt: &Rt| rect(rt, "library-title")[3];
    assert!(title(&rt) <= 38.5, "the compact heading is {} high", title(&rt));
    rt.set_viewport((701.0, 900.0), 2.0);
    settle(&mut rt);
    rt.frame(0.2);
    settle(&mut rt);
    assert!(title(&rt) >= 45.5, "the heading above 700 is {} high", title(&rt));
}

/// The batch status takes the free room beside the heading when it fits and a line of its own
/// when it doesn't (always on a compact width).
#[test]
fn the_status_line_uses_free_space_then_a_line_of_its_own() {
    let files = tempfile::tempdir().unwrap();
    let bad = file(files.path(), "broken.epub", b"not an epub");
    for (size, own_line) in [
        ((1280.0, 900.0), false),
        ((701.0, 900.0), false),
        ((700.0, 900.0), true),
        ((390.0, 844.0), true),
    ] {
        let (_library, _ids, mut rt) = grid_runtime(2, size);
        press_add(&mut rt, click);
        pick(&mut rt, Some(vec![bad.clone()]));
        assert!(status_line(&rt).is_some(), "{size:?}: no status");
        let (title, status) = (rect(&rt, "library-title"), rect(&rt, "library-status"));
        assert_eq!(
            status[1] >= title[1] + title[3],
            own_line,
            "{size:?}: the status {status:?} under the heading {title:?}"
        );
    }
}

/// After a scroll no cover pixel is under a header label: the header's pixels are the same
/// scrolled and not, though covers (with art) pass under its place, and the grid starts below it.
#[test]
fn no_cover_pixel_is_under_the_header_after_a_scroll() {
    let library = TestLibrary::new();
    for i in 0..14 {
        library.seed_fixture(&format!("copy-{i}"));
    }
    let mut rt = phone(&library);
    let header = rect(&rt, "library-header");
    let at_rest = cell_of(&capture(&mut rt), header, 3.0);
    let grid = rect(&rt, "library-grid");
    assert!(
        grid[1] >= header[1] + header[3],
        "the grid {grid:?} starts inside the header {header:?}"
    );
    swipe_up(&mut rt, (195.0, 600.0), 300.0);
    let moved = rect(&rt, &cover(rt.state.library_books()[0].id));
    assert!(
        moved[1] < grid[1],
        "the first cover {moved:?} didn't scroll past the grid's top {grid:?}"
    );
    let scrolled = cell_of(&capture(&mut rt), header, 3.0);
    assert!(at_rest == scrolled, "the header's pixels changed with the scroll");
}

/// In edit mode a cover is not a button and the trash is: a 30 pt circle of the destructive red
/// in a 44 pt target named for the book, in every theme.
#[test]
fn edit_mode_draws_a_30pt_red_trash_circle_in_a_44pt_target() {
    for theme in ook_core::Theme::ALL {
        let library = TestLibrary::new();
        let id = library.seed("book", &epub("Trash Book", "An Author"));
        let mut rt = mac(&library);
        testing::choose_theme(&mut rt, theme);
        let at = centre_of(&rt, "edit-toggle");
        click(&mut rt, at);
        let target = rect(&rt, &delete_badge(id));
        let cell = rect(&rt, &cover(id));
        assert_eq!(
            (target[2], target[3]),
            (44.0, 44.0),
            "{theme:?}: the target isn't 44 square"
        );
        // Upper trailing corner of the cover.
        assert!(
            (target[0] + target[2] - (cell[0] + cell[2])).abs() < 0.5 && (target[1] - cell[1]).abs() < 0.5,
            "{theme:?}: the target {target:?} isn't at the cover's upper trailing corner {cell:?}"
        );
        // The button fades in as edit mode opens.
        rest(&mut rt);
        let red = |rt: &mut Rt, dx: f32| {
            let (cx, cy) = centre_of(rt, &delete_badge(id));
            let (width, rgba) = capture(rt);
            let (px, py) = (((cx + dx) * 2.0) as usize, (cy * 2.0) as usize);
            let i = (py * width + px) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        };
        // Level with the centre, 11 pt to the side is inside the disc (radius 15) and clear of its
        // glyph; 19 pt is outside.
        assert_eq!(
            red(&mut rt, -11.0),
            [0xc8, 0x39, 0x30],
            "{theme:?}: no red inside the disc"
        );
        assert_ne!(
            red(&mut rt, 19.0),
            [0xc8, 0x39, 0x30],
            "{theme:?}: the red reaches past 30 pt"
        );
    }
}

/// The heading is in Literata from the first frame: a cold launch never draws it in a fallback
/// face first. Rune's font collection is process-wide, so earlier tests in this binary have
/// registered Literata already and could hide a late registration: the check runs in a child
/// process of its own (the pattern of `testing`'s fixture test), where this is the first test.
/// Literata's "Library" at 42 pt is 153.75 wide; the fallback face's was 133.6.
#[test]
fn cold_launch_draws_the_heading_in_literata_from_frame_zero() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", COLD_CHILD, "--test-threads=1"])
        .env("OOK_COLD_LAUNCH_CHILD", "1")
        .output()
        .unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "child failed:\n{stdout}{stderr}");
    // A misspelt `COLD_CHILD` runs no test and passes.
    assert!(stdout.contains("1 passed"), "the child ran no test:\n{stdout}");
}

const COLD_CHILD: &str = "library::cold_launch_child_reads_the_heading_at_frame_zero";

/// Does nothing unless the test above set `OOK_COLD_LAUNCH_CHILD`: the helper, not a test of its
/// own.
#[test]
fn cold_launch_child_reads_the_heading_at_frame_zero() {
    if std::env::var_os("OOK_COLD_LAUNCH_CHILD").is_none() {
        return;
    }
    let library = TestLibrary::new();
    library.seed("book", &epub("A Book", "An Author"));
    let mut rt = testing::headless(library.services(), MAC, 2.0);
    // No `settle`: the first frame is all that has run.
    rt.frame(0.0);
    let [_, _, w, _] = rect(&rt, "library-title");
    assert!(
        (w - 153.75).abs() < 0.5,
        "frame 0 draws the heading {w} wide, not in Literata"
    );
}
