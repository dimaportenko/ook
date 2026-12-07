//! The library screen (#106, ADR-0006): the books in the data folder as a scrolling grid of
//! covers, most recently opened first. A cover opens its book; the book view's Close comes back
//! here. One **screen** shows at a time: this one while no book is open.
//!
//! The database is one connection, owned here on the UI thread (ADR-0006): it's opened the first
//! time the library shows (a loose book from the command line never touches it) and the list is
//! read again each time it shows, so a book just closed is first.
//!
//! Later slice-4 tickets build on this screen: Add and the import status line (#107), Edit and
//! delete (#109) join the header, and covers get their art (#110).

use ook_core::library::{self, Library};
use rune::{Align, Cx, El, ScrollSpec, TextStyle, Tx, col, el, oklch, row, text};
use rune_kit::{Button, ButtonVariant};

use crate::book::Opening;
use crate::{Source, State, ink, kit, paper};

/// What the library screen has: its database and the books it lists.
pub(crate) enum Shelf {
    /// Not opened yet: the app launched on a loose book and hasn't shown the library.
    Closed,
    Open {
        library: Library,
        /// As `Library::list` last gave them: most recently opened (else added) first.
        books: Vec<library::Book>,
    },
    /// The database won't open or is newer than this Ook, or there's no data folder: the
    /// message shows in place of the grid, and nothing else here works until it's fixed by hand.
    Failed(String),
}

impl Shelf {
    /// The books listed, in order (none unless the library is open).
    pub(crate) fn books(&self) -> &[library::Book] {
        match self {
            Shelf::Open { books, .. } => books,
            Shelf::Closed | Shelf::Failed(_) => &[],
        }
    }
}

/// Shows the library: drops the open book (its worker ends with its channel), opens the
/// database if it isn't open, and reads the list again.
pub(crate) fn show(s: &mut State) {
    s.book = None;
    s.launch = None;
    if !matches!(s.shelf, Shelf::Open { .. }) {
        s.shelf = open(&s.services);
    }
    if let Shelf::Open { library, books } = &mut s.shelf {
        match library.list() {
            Ok(list) => *books = list,
            Err(e) => s.shelf = Shelf::Failed(e.to_string()),
        }
    }
}

fn open(services: &crate::Services) -> Shelf {
    let Some(config) = &services.data else {
        return Shelf::Failed("Ook has no folder to keep its library in (no home folder).".into());
    };
    match Library::open(config, services.names.clone()) {
        Ok(library) => Shelf::Open {
            library,
            books: Vec::new(),
        },
        Err(e) => {
            log::error!("{e}");
            Shelf::Failed(e.to_string())
        }
    }
}

/// A cover was pressed: marks the book opened now and opens its managed copy.
fn open_book(s: &mut State, id: i64, tx: &mut Tx) {
    let Shelf::Open { library, books } = &s.shelf else {
        return;
    };
    let Some(book) = books.iter().find(|b| b.id == id) else {
        return;
    };
    if let Err(e) = library.touch_opened(id, (s.services.clock)()) {
        // The book still opens; it just doesn't move up the list.
        log::warn!("couldn't mark {:?} opened: {e}", book.title);
    }
    let opening = library
        .file_path(&book.file_name)
        .map(|path| Opening {
            source: Source::Path(path),
            spine: None,
        })
        .map_err(|e| e.to_string());
    crate::open(s, opening, tx);
}

/// How far the header sits below the window's top on macOS when the traffic lights are drawn
/// over the content: the native titlebar band AppKit drags the window from (#78, #80). Rune
/// reports the traffic lights' width (`Cx::titlebar_inset`), not the band's height, so this is
/// AppKit's standard titlebar height. With the header below it, a title-bar drag only ever
/// starts on empty paper.
///
/// **No headless test can check this against AppKit**: the walk's real title-bar drag over the
/// header covers it (#112).
const TITLEBAR_BAND: f32 = 28.0;
/// The header row's height.
const HEADER: f32 = 44.0;
/// The grid's margin and the gap between covers.
const PAD: f32 = 16.0;
const GAP: f32 = 16.0;
/// A cover is at least this wide: two columns on an iPhone in portrait, more as the window widens.
const MIN_COVER: f32 = 140.0;
/// The placeholder cover's tint: a quiet blue-grey on the Day paper.
fn tint() -> rune::Color {
    oklch(0.94, 0.012, 250.0)
}
fn quiet() -> rune::Color {
    oklch(0.45, 0.0, 0.0)
}

/// The library screen: the header, then the grid (or what's there instead), inside the safe
/// area with the paper filling the whole view.
pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    let band = if cx.titlebar_inset() > 0.0 { TITLEBAR_BAND } else { 0.0 };
    let (window_width, _) = cx.window_size();
    let width = (window_width - left - right).max(0.0);
    let mut header = row()
        .key("library-header")
        .w_full()
        .h(HEADER)
        .px(PAD)
        .gap(8.0)
        .items_center()
        .child(
            text("Library")
                .key("library-title")
                .role("heading")
                .level(1)
                .font(TextStyle::new(17.0, 600.0))
                .color(ink())
                .grow(1.0),
        );
    if let Some(stamp) = s.services.build_stamp {
        header = header.child(
            text(stamp)
                .key("build-stamp")
                .font(TextStyle::new(10.0, 400.0))
                .color(crate::folio()),
        );
    }
    let body = match &s.shelf {
        Shelf::Closed => el().grow(1.0),
        Shelf::Failed(message) => notice(message.clone()),
        Shelf::Open { books, .. } if books.is_empty() => notice("No books yet".into()),
        Shelf::Open { books, .. } => grid(books, width),
    };
    let screen = col()
        .pin(Some(left), Some(top + band), Some(right), Some(bottom))
        .min_h(0.0)
        .child(header)
        .child(body);
    el().key("library").w_full().h_full().fill(paper()).child(screen)
}

/// A message in place of the grid, centred.
fn notice(message: String) -> El {
    col().key("library-notice").grow(1.0).center().px(24.0).child(
        text(message)
            .font(TextStyle::new(15.0, 400.0))
            .color(quiet())
            .wrap()
            .shrink()
            .align(Align::Center),
    )
}

/// The covers in rows, as many columns as fit `width` (at least two), scrolling vertically.
fn grid(books: &[library::Book], width: f32) -> El {
    let columns = (((width - 2.0 * PAD + GAP) / (MIN_COVER + GAP)).floor() as usize).max(2);
    let cover_width = ((width - 2.0 * PAD - GAP * (columns - 1) as f32) / columns as f32).max(1.0);
    let rows = books.chunks(columns).map(|chunk| {
        row()
            .gap(GAP)
            .children(chunk.iter().map(|book| cover(book, cover_width)))
    });
    col()
        .key("library-grid")
        .role("list")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .padding(PAD)
        .gap(GAP)
        .children(rows)
}

/// The key of book `id`'s cover.
pub(crate) fn cover_key(id: i64) -> String {
    format!("cover-{id}")
}

/// A book's cover, 2:3: for now always the placeholder, its title and author on a quiet tint
/// (#110 draws the book's art). The whole cover is one button, "Open <title>".
fn cover(book: &library::Book, width: f32) -> El {
    let id = book.id;
    let mut cover = col()
        .key(cover_key(id))
        .role("button")
        .label(format!("Open {}", book.title))
        .focusable(true)
        .size(width, width * 1.5)
        .padding(12.0)
        .gap(6.0)
        .radius(4.0)
        .fill(tint())
        .clip_soft(4.0)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| open_book(s, id, tx))
        .child(
            text(book.title.clone())
                .key(format!("cover-{id}-title"))
                .a11y_hidden()
                .font(TextStyle::new(15.0, 600.0))
                .color(ink())
                .wrap()
                .shrink(),
        );
    if let Some(author) = &book.author {
        cover = cover.child(
            text(author.clone())
                .key(format!("cover-{id}-author"))
                .a11y_hidden()
                .font(TextStyle::new(13.0, 400.0))
                .color(quiet())
                .wrap()
                .shrink(),
        );
    }
    cover
}

/// The book view's way out when its book failed to open: "Back to library".
pub(crate) fn back_button() -> El {
    Button::new("Back to library")
        .variant(ButtonVariant::Outline)
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            show(s);
            tx.instant();
        })
        .build(&kit())
        .key("back-to-library")
}
