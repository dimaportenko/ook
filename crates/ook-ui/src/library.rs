//! The library screen (#106, ADR-0006): the books in the data folder as a scrolling grid of
//! covers, most recently opened first. A cover opens its book; the book view's Close comes back
//! here. One **screen** shows at a time: this one while no book is open.
//!
//! The database is one connection, owned here on the UI thread (ADR-0006): it's opened the first
//! time the library shows, or at launch for a loose book from the command line, which reads and
//! saves the reading settings there and nothing else (#211's review). The list is read again each
//! time the library shows, so a book just closed is first.
//!
//! Add opens the system file picker, and the picked files are imported on the library worker
//! (`import`, #107), with their progress and then a summary in the header's status line. Add
//! leaves edit mode, and opening edit mode clears the status line. Edit shows a delete button on
//! each cover, and deleting asks first (#109). A cover shows the book's art once the library
//! worker has decoded it for the cell (`covers`, #110), and the placeholder until then.

use std::collections::HashSet;

use ook_core::library::{self, Library};
use ook_core::{Position, Theme};
use ook_layout::ImageBox;
use rune::{
    Align, Anim, Color, Cx, El, Family, FileDialogFilesResult, FileDialogOptions, Icon, Key, KeyEvent, Pixels,
    ScrollSpec, Shadow, SurfaceFit, TextStyle, Transition, Tx, col, el, icon, row, text,
};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::book::Opening;
use crate::covers::Covers;
use crate::import::{Holds, Imports};
use crate::theme::{Backdrop, FOCUS_RING, Layer, cover_fill, cover_shadows, folio, glass, ink, paper, quiet, roles};
use crate::{Source, State};

/// What the reader is doing on the library screen (#109).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Browsing,
    /// Edit mode: each cover has a delete button, and a tap on a cover does nothing.
    Editing,
    /// The confirm dialog is open for this book, over edit mode.
    Deleting(i64),
}

/// What the library screen has: its database and the books it lists.
pub(crate) enum Shelf {
    /// Not opened yet: the app launched on a loose book and hasn't shown the library.
    Closed,
    Open {
        library: Library,
        /// As `Library::list` last gave them: most recently opened (else added) first.
        books: Vec<library::Book>,
        mode: Mode,
        /// The library worker, its imports and the status line (boxed: it's most of the size).
        imports: Box<Imports>,
        /// The covers' decoded art.
        covers: Box<Covers>,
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

    /// Whether a cover decode is asked for and unanswered (`--snap --settle` waits for them).
    pub(crate) fn decoding(&self) -> bool {
        matches!(self, Shelf::Open { covers, .. } if covers.decoding())
    }

    /// A memory warning: drops the covers that aren't on the library's screen, which with a
    /// book open is all of them (#102). True when it dropped art.
    pub(crate) fn trim_covers(&mut self) -> bool {
        match self {
            Shelf::Open { covers, .. } => covers.trim(),
            Shelf::Closed | Shelf::Failed(_) => false,
        }
    }

    /// The decoded covers' bytes, and those on screen (`testing::cover_footprint`).
    #[cfg(feature = "testing")]
    pub(crate) fn cover_footprint(&self) -> (usize, usize) {
        match self {
            Shelf::Open { covers, .. } => covers.footprint(),
            Shelf::Closed | Shelf::Failed(_) => (0, 0),
        }
    }

    fn mode(&self) -> Mode {
        match self {
            Shelf::Open { mode, .. } => *mode,
            Shelf::Closed | Shelf::Failed(_) => Mode::Browsing,
        }
    }

    fn set_mode(&mut self, to: Mode) {
        if let Shelf::Open { mode, .. } = self {
            *mode = to;
        }
    }

    /// Clears the header's status line.
    fn clear_status(&mut self) {
        if let Shelf::Open { imports, .. } = self {
            imports.clear_status();
        }
    }

    /// The header's status line, if one shows.
    fn status(&self) -> Option<&str> {
        match self {
            Shelf::Open { imports, .. } => imports.status(),
            Shelf::Closed | Shelf::Failed(_) => None,
        }
    }

    /// How many files the library worker owes and is free to stage (`testing::settle` waits).
    #[cfg(feature = "testing")]
    pub(crate) fn imports_owed(&self) -> usize {
        match self {
            Shelf::Open { imports, .. } => imports.owed(),
            Shelf::Closed | Shelf::Failed(_) => 0,
        }
    }

    /// Waits up to `timeout` for a library worker wake the app hasn't taken in, and returns the
    /// wakes so far (`Imports::wait`).
    #[cfg(feature = "testing")]
    pub(crate) fn wait_imports(&self, timeout: std::time::Duration) -> Option<u64> {
        match self {
            Shelf::Open { imports, .. } => imports.wait(timeout),
            Shelf::Closed | Shelf::Failed(_) => None,
        }
    }

    /// The library worker's wakes the app's poll has taken in (`Imports::taken`).
    #[cfg(feature = "testing")]
    pub(crate) fn imports_taken(&self) -> u64 {
        match self {
            Shelf::Open { imports, .. } => imports.taken(),
            Shelf::Closed | Shelf::Failed(_) => 0,
        }
    }

    #[cfg(feature = "testing")]
    pub(crate) fn debug_imports(&self) -> String {
        match self {
            Shelf::Open { imports, .. } => imports.debug_owed(),
            Shelf::Closed | Shelf::Failed(_) => "no library open".into(),
        }
    }
}

/// The library book on screen, and the reading position last stored for it (#108). A loose
/// book has none: its position is held in memory only.
pub(crate) struct Reading {
    id: i64,
    stored: Option<Position>,
}

/// The open library book's id: `None` with no book open, or a loose book.
pub(crate) fn reading_id(s: &State) -> Option<i64> {
    s.reading.as_ref().map(|r| r.id)
}

/// Stores the open library book's reading position if it moved since it was last stored: one
/// upsert on this thread's connection (ADR-0006). `poll` calls it once a frame, after that
/// frame's handlers and the worker's landings, so each turn, jump and awaited landing is written
/// in the frame it happens and killing the app loses nothing; a resize never moves the position,
/// so it writes nothing. Close calls it too ([`show`]).
///
/// A write that fails is logged and counted as stored, so it isn't retried (or logged again)
/// every frame: that move is saved only by the next one, and a kill before then loses it.
pub(crate) fn save_position(s: &mut State) {
    let (Some(reading), Some(book), Shelf::Open { library, .. }) = (&mut s.reading, &s.book, &s.shelf) else {
        return;
    };
    let Some(position) = book.position() else { return };
    // An unparseable stored anchor was read as its chapter's start, so landing there matches and
    // the bad string stays in the row until the reader moves.
    if reading.stored.as_ref() == Some(position) {
        return;
    }
    if let Err(e) = library.save_position(reading.id, position, (s.services.clock)()) {
        log::warn!("couldn't save book {}'s reading position: {e}", reading.id);
    }
    reading.stored = Some(position.clone());
}

/// Shows the library: stores the open book's position, drops the book (its worker ends with its
/// channel), opens the database if it isn't open, and reads the list again.
pub(crate) fn show(s: &mut State) {
    // Close saves too (#102). Rune runs a frame's whole action queue before its one `poll`, so
    // a turn or a jump queued in the same frame as Close's release reaches only this save: the
    // book is gone by `poll` (`turn_in_the_frame_of_close_is_saved`). A landing still owed by
    // the worker commits only in `Book::poll`, so it was never the position and isn't lost.
    save_position(s);
    s.book = None;
    // A tap's turn still waiting is the closed book's (#217): the next poll unwakes it.
    s.gesture = crate::gesture::Arbiter::default();
    s.reading = None;
    s.launch = None;
    open_store(s);
    reload(s);
}

/// Opens the library's database if it isn't open, and reads the reading settings from it as it
/// opens (#203). The library shows it; a loose book opens it at launch too, whenever there's a
/// data folder (`ook-macos <path>` always has one), so it opens in the saved theme and a change
/// there is saved (#211's review). With no data folder, or a database that won't open, the
/// settings are the defaults, kept in memory.
pub(crate) fn open_store(s: &mut State) {
    if matches!(s.shelf, Shelf::Open { .. }) {
        return;
    }
    s.shelf = open(&s.services);
    if let Shelf::Open { library, .. } = &s.shelf {
        match library.settings() {
            Ok(settings) => crate::adopt_settings(s, settings),
            Err(e) => log::warn!("couldn't read the reading settings: {e}; using the defaults"),
        }
    }
}

/// The library's database, while it's open.
pub(crate) fn store(s: &State) -> Option<&Library> {
    match &s.shelf {
        Shelf::Open { library, .. } => Some(library),
        Shelf::Closed | Shelf::Failed(_) => None,
    }
}

/// Stores the reading settings (#203): one upsert on this thread's connection, as a position
/// save is, on each change. With no database open (no data folder) they're kept in memory only.
/// A write that fails is logged; the next change writes them all again.
pub(crate) fn save_settings(s: &State) {
    let Shelf::Open { library, .. } = &s.shelf else {
        return;
    };
    if let Err(e) = library.save_settings(&s.settings) {
        log::warn!("couldn't save the reading settings: {e}");
    }
}

/// Reads the list again. A delete dialog whose book is no longer listed goes back to edit mode
/// (#122's review): no dialog is drawn for it, and Escape would otherwise do nothing.
fn reload(s: &mut State) {
    if let Shelf::Open {
        library,
        books,
        mode,
        covers,
        ..
    } = &mut s.shelf
    {
        match library.list() {
            Ok(list) => *books = list,
            Err(e) => {
                s.shelf = Shelf::Failed(e.to_string());
                return;
            }
        }
        covers.keep(
            &books
                .iter()
                .filter_map(|b| b.cover_name.as_deref())
                .collect::<HashSet<_>>(),
        );
        if let Mode::Deleting(id) = *mode
            && !books.iter().any(|b| b.id == id)
        {
            *mode = Mode::Editing;
        }
    }
}

/// Add was pressed: asks the platform for EPUBs, several at once (macOS's open panel, iOS's
/// Files picker), and imports what comes back.
///
/// **The picker itself is out of headless reach:** tests answer Rune's dialog with
/// `Runtime::resolve_file_dialog_files`, as the platform's does. On macOS the panel needs Rune's
/// `native-file-dialog` feature (`apps/macos/Cargo.toml`), and on iOS RuneView presents
/// `UIDocumentPickerViewController`; both are by-hand checks (#112's walk).
fn add(s: &mut State, tx: &mut Tx) {
    // Add leaves edit mode (#102).
    s.shelf.set_mode(Mode::Browsing);
    let options = FileDialogOptions {
        title: "Add books".into(),
        ..FileDialogOptions::default()
    }
    .filter("EPUB books", &["epub"]);
    tx.open_files(options, picked);
}

/// The picker's answer: the picked files go to the library worker. Cancel imports nothing and
/// leaves the status line as it was.
fn picked(s: &mut State, answer: FileDialogFilesResult, tx: &mut Tx) {
    let wake = s.wake.clone();
    let now = (s.services.clock)();
    let Shelf::Open { library, imports, .. } = &mut s.shelf else {
        return;
    };
    match answer {
        Ok(Some(sources)) => match wake {
            Some(wake) => imports.start(sources, library, now, &wake),
            // Unreachable: Add is pressed after `setup`, which gives the waker.
            None => {
                debug_assert!(false, "an import was picked before setup");
                imports.say("Couldn't import: the app isn't ready yet".into());
            }
        },
        Ok(None) => return,
        Err(e) => {
            log::error!("the file picker didn't open: {e}");
            imports.say(format!("Couldn't open the file picker: {e}"));
        }
    }
    tx.instant();
}

/// Commits what the library worker has staged, and reads the list again when a run ends; takes
/// in the covers it decoded. True when something on screen changed. Runs whichever screen shows:
/// a run goes on while a book is open.
pub(crate) fn poll(s: &mut State) -> bool {
    let clock = s.services.clock.clone();
    let Shelf::Open {
        library,
        imports,
        covers,
        ..
    } = &mut s.shelf
    else {
        return false;
    };
    if !imports.owes() {
        return false;
    }
    let polled = imports.poll(library, clock());
    let art = covers.took(imports.take_decoded());
    // A worker that died took its decodes with it: the near covers are asked for again
    // (`a_decode_lost_with_a_dead_worker_is_asked_again`).
    let again = if imports.lost_decodes() {
        covers.lost();
        covers.wants()
    } else {
        Vec::new()
    };
    if polled == Some(true) {
        reload(s);
    }
    ask(s, again);
    polled.is_some() || art
}

/// Asks the library worker for the covers in `wants`, each decoded to fill its size.
fn ask(s: &mut State, wants: Vec<(String, ImageBox)>) {
    if wants.is_empty() {
        return;
    }
    let Some(wake) = s.wake.clone() else {
        // Only before `setup`: nothing is laid out before the first frame.
        debug_assert!(false, "covers asked for before setup");
        return;
    };
    let now = (s.services.clock)();
    let Shelf::Open { library, imports, .. } = &mut s.shelf else {
        return;
    };
    for (name, size) in wants {
        imports.decode(name, size, library, now, &wake);
    }
}

/// The cover `name` is laid out at `rect`: asks for its art if it's near the grid's viewport and
/// isn't decoded for this size and scale. A report changes nothing on screen.
fn cover_laid_out(s: &mut State, name: &str, rect: [f32; 4], tx: &mut Tx) {
    tx.live_only();
    let Shelf::Open { covers, .. } = &mut s.shelf else {
        return;
    };
    if let Some(size) = covers.laid_out(name, rect, tx.scale()) {
        ask(s, vec![(name.to_owned(), size)]);
    }
}

/// The grid's viewport is `rect`: asks for the art of the covers that came near.
fn grid_laid_out(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    tx.live_only();
    let Shelf::Open { covers, .. } = &mut s.shelf else {
        return;
    };
    let wants = covers.viewport(rect);
    ask(s, wants);
}

fn open(services: &crate::Services) -> Shelf {
    let Some(config) = &services.data else {
        return Shelf::Failed("Ook has no folder to keep its library in (no home folder).".into());
    };
    match Library::open(config, services.names.clone()) {
        Ok(library) => Shelf::Open {
            library,
            books: Vec::new(),
            mode: Mode::Browsing,
            imports: Box::new(Imports::new(Holds {
                imports: services.import_gate.clone(),
                covers: services.cover_gate.clone(),
            })),
            covers: Box::new(services.cover_budget.map_or_else(Covers::default, Covers::with_budget)),
        },
        Err(e) => {
            log::error!("{e}");
            Shelf::Failed(e.to_string())
        }
    }
}

/// A cover was pressed: marks the book opened now and opens its managed copy on its stored
/// reading position.
fn open_book(s: &mut State, id: i64, tx: &mut Tx) {
    let Shelf::Open {
        library,
        books,
        imports,
        covers,
        ..
    } = &mut s.shelf
    else {
        return;
    };
    imports.clear_status();
    covers.hide();
    let Some(book) = books.iter().find(|b| b.id == id) else {
        return;
    };
    if let Err(e) = library.touch_opened(id, (s.services.clock)()) {
        // The book still opens; it just doesn't move up the list.
        log::warn!("couldn't mark {:?} opened: {e}", book.title);
    }
    let stored = library.position(id).unwrap_or_else(|e| {
        // The book still opens, at its start.
        log::warn!("couldn't read {:?}'s reading position: {e}", book.title);
        None
    });
    let opening = library
        .file_path(&book.file_name)
        .map(|path| Opening {
            source: Source::Path(path),
            spine: None,
            position: stored.clone(),
        })
        .map_err(|e| e.to_string());
    crate::open(s, opening, tx);
    s.reading = Some(Reading { id, stored });
}

/// The gear was pressed: the Settings screen takes the window (#206). Opening it leaves edit mode
/// (as Add does), and the status line stays for when the reader comes back.
pub(crate) fn open_settings(s: &mut State, tx: &mut Tx) {
    s.shelf.set_mode(Mode::Browsing);
    crate::settings_screen::open(s);
    tx.instant();
}

/// Escape on the library, when nothing has taken it: leaves edit mode. (The delete dialog takes
/// the first Escape itself, as a surface.) Returns whether it was used.
pub(crate) fn on_key(s: &mut State, ev: &KeyEvent) -> bool {
    // Rune hands the window only an unmodified Escape (⌘-Escape never gets here:
    // `escape_cancels_delete_then_leaves_edit_mode` pins that), so no modifier check.
    if ev.key == Key::Escape && s.shelf.mode() == Mode::Editing {
        s.shelf.set_mode(Mode::Browsing);
        return true;
    }
    false
}

/// Deletes the book the dialog is open for (its row, position, copy and cover) and lists the
/// rest; back to edit mode either way. A failure (a locked database, a full disk) is logged and
/// the library stays up with the books it had, as a mid-session hiccup isn't an unopenable
/// database (`Shelf::Failed` is for that); the list is read again whether or not the delete
/// worked, since `Library::remove` takes the row first and may have got that far.
///
/// Focus goes to the nearest edit control left (#318 §4): the delete button of the book now in
/// the deleted one's place, else of the one before it, else Done.
fn delete_confirmed(s: &mut State, tx: &mut Tx) {
    let Mode::Deleting(id) = s.shelf.mode() else {
        return;
    };
    s.shelf.set_mode(Mode::Editing);
    let Shelf::Open { library, books, .. } = &mut s.shelf else {
        return;
    };
    let at = books.iter().position(|b| b.id == id).unwrap_or(0);
    if let Err(e) = library.remove(id) {
        log::error!("couldn't delete book {id}: {e}");
    }
    match library.list() {
        Ok(list) => *books = list,
        Err(e) => log::error!("couldn't list the library after deleting book {id}: {e}"),
    }
    let next = books
        .get(at)
        .or_else(|| at.checked_sub(1).and_then(|i| books.get(i)))
        .map_or_else(|| "edit-toggle".to_owned(), |b| delete_key(b.id));
    let ring = tx.focus_visible();
    tx.focus(next, ring);
}

/// The grid's geometry at a usable width (#318 §4's table): its share of the width (capped),
/// the columns, the gap between them as a share of the grid, and the gap between rows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    /// The grid's (and the header's) width, centred in the usable width.
    width: f32,
    count: usize,
    gap: f32,
    row_gap: f32,
}

impl Columns {
    /// The table's rows: above 1050 points of usable width, 851–1050, 701–850, 496–700, and up to
    /// 495.
    fn at(usable: f32) -> Columns {
        let (share, cap, count, gap, row_gap) = if usable > 1050.0 {
            (0.89, 1180.0, 6, 0.031, 40.0)
        } else if usable > 850.0 {
            (0.92, f32::MAX, 5, 0.031, 30.0)
        } else if usable > 700.0 {
            (0.92, f32::MAX, 4, 0.04, 28.0)
        } else if usable > COMPACT {
            (0.92, f32::MAX, 3, 0.05, 24.0)
        } else {
            (0.92, f32::MAX, 2, 0.06, 24.0)
        };
        let width = (usable * share).min(cap);
        Columns {
            width,
            count,
            gap: gap * width,
            row_gap,
        }
    }
}

/// A window this wide or narrower has the header's compact look (#318 §3, §4: the screen heading
/// at 34/38, 24/24 above and below, 6 between the tools, pills with 13 of padding at 14 pt).
const HEADER_COMPACT: f32 = 700.0;
/// The room under the grid's last row, for its shadows and the reader's thumb.
const GRID_BOTTOM: f32 = 64.0;
/// A cover's corner radius (#318 §4: 3–7 pt).
const COVER_RADIUS: f32 = 5.0;
/// A tool's glyph: the plus and the gear (#318 §3: line glyphs of about 21).
const TOOL_GLYPH: f32 = 21.0;
/// "Library" in the screen heading's Literata, 42 pt, tracked: this wide (153.75), for the status line's
/// choice between free space and a line of its own (an estimate: nothing is measured here).
const TITLE_WIDTH: f32 = 154.0;
/// The tools' widest (Add, Done and the gear with their gaps) and the gear alone (a failed
/// library), for that choice.
const TOOLS_WIDTH: f32 = 250.0;
const GEAR_WIDTH: f32 = 44.0;
/// An average character of the status line (14 pt), for that choice.
const STATUS_CHAR: f32 = 7.0;

/// The library screen: the header, then the grid (or what's there instead), inside the safe
/// area with the paper filling the whole view.
pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    // Below the macOS window's own controls, so a title-bar drag starts on empty paper (#78).
    let band = crate::top_band(cx);
    let (window_width, _) = cx.window_size();
    let usable = (window_width - left - right).max(0.0);
    let columns = Columns::at(usable);
    let side = ((usable - columns.width) / 2.0).max(0.0);
    let compact = usable <= HEADER_COMPACT;
    let reduced = cx.system_reduced_transparency();
    // Every colour here is the theme's (#203): the screen is drawn in the one `State` shows.
    let theme = s.theme();
    let mode = s.shelf.mode();
    let open = matches!(s.shelf, Shelf::Open { .. });
    let r = roles(theme);

    let title = screen_heading("Library", compact, theme).key("library-title");

    // The tools: Add, Edit (Done) and the gear, each its own piece of glass over the paper (the
    // flat composite: no blur runs here, decision 5 on #318). Only an open library takes books: one
    // that failed to open shows why, and nothing else here works until it's fixed by hand (#102).
    // The gear is there whatever the library's state: the settings work without a database.
    let gap = if compact { 6.0 } else { 10.0 };
    let mut tools = row()
        .key("library-tools")
        // Not a node of its own: the tools are the header's controls to a screen reader.
        .role("presentation")
        .flex_wrap()
        .grow(1.0)
        .justify_end()
        .items_center()
        .gap(gap);
    if open {
        tools = tools
            .child(
                rune_kit::headless::Button::new(tool_look(
                    theme,
                    reduced,
                    compact,
                    "Add",
                    Some(&rune_kit::glyphs::PLUS),
                    true,
                ))
                .label("Add books")
                .on_press(add)
                .build()
                .key("library-add"),
            )
            .child(edit_toggle(mode, theme, reduced, compact));
    }
    tools = tools.child(crate::settings_screen::gear_button(theme, reduced));

    // The batch status takes the free room beside the heading, and a line of its own when it
    // doesn't fit there (always, on a compact width).
    let status = s.shelf.status().map(|line| {
        let free = columns.width - TITLE_WIDTH - if open { TOOLS_WIDTH } else { GEAR_WIDTH } - 2.0 * gap;
        let inline = !compact && line.chars().count() as f32 * STATUS_CHAR <= free;
        let words = text(line.to_owned())
            .key("library-status")
            .role("status")
            .font(TextStyle::new(14.0, 400.0))
            .color(r.quiet);
        (
            inline,
            if inline {
                words.truncate().grow(1.0).min_w(0.0)
            } else {
                words.wrap().w_full()
            },
        )
    });
    let (inline, own_line) = match status {
        Some((true, words)) => (Some(words), None),
        Some((false, words)) => (None, Some(words)),
        None => (None, None),
    };
    let mut header = col()
        .key("library-header")
        .w_full()
        // The paper behind the tools: the grid scrolls below this, never under it.
        .fill(r.paper)
        .px(side)
        .pt(if compact { 24.0 } else { 40.0 })
        .pb(if compact { 24.0 } else { 30.0 })
        .gap(gap)
        .child(
            row()
                .key("library-heading")
                .role("presentation")
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(gap)
                .child(title)
                .children(inline)
                .child(tools),
        )
        .children(own_line);
    if let Some(stamp) = s.services.build_stamp {
        header = header.child(
            text(stamp)
                .key("build-stamp")
                // A dev build's commit is for the eye, not the header's reading (#229's review).
                .a11y_hidden()
                .font(TextStyle::new(10.0, 400.0))
                .color(folio(theme))
                .pin(Some(side), Some(2.0), None, None),
        );
    }
    let body = match &s.shelf {
        Shelf::Closed => el().grow(1.0),
        Shelf::Failed(message) => notice(message.clone(), theme),
        Shelf::Open { books, .. } if books.is_empty() => notice("No books yet".into(), theme),
        Shelf::Open { books, covers, .. } => grid(
            books,
            covers,
            columns,
            side,
            cx.env().scale,
            mode != Mode::Browsing,
            theme,
        ),
    };
    let screen = col()
        .pin(Some(left), Some(top + band), Some(right), Some(bottom))
        .min_h(0.0)
        .child(header)
        .child(body);
    let mut layer = Vec::new();
    if let Mode::Deleting(id) = mode
        && let Some(book) = s.shelf.books().iter().find(|b| b.id == id)
    {
        confirm_dialog(
            book,
            theme,
            cx.window_size(),
            (reduced, cx.is_reduced_motion()),
            &mut layer,
        );
    }
    el().key("library")
        .w_full()
        .h_full()
        .fill(paper(theme))
        .child(screen)
        .children(layer)
}

/// A screen's heading (#318 §3: 42/46 semibold in Literata, tracked −1.4; 34/38 and −1.1 on a
/// `compact` window): the library's and Settings'. Literata is registered by
/// [`register_heading_faces`] before the first layout.
pub(crate) fn screen_heading(words: &'static str, compact: bool, theme: Theme) -> El {
    let (size, line, tracking) = if compact {
        (34.0, 38.0, -1.1)
    } else {
        (42.0, 46.0, -1.4)
    };
    text(words)
        .role("heading")
        .level(1)
        .font(
            TextStyle::new(size, 600.0)
                .lh(line)
                .tracking(tracking)
                .family(Family::Named("Literata")),
        )
        .color(roles(theme).ink)
}

/// Registers the faces the heading is set in, Literata's (the default reading face), with Rune. The
/// app's `poll` calls it once, in the first frame and before that frame's layout, so the heading
/// is never drawn in a fallback face first. Rune's font collection is process-wide and keeps each
/// face once, so a second call costs nothing.
pub(crate) fn register_heading_faces(tx: &mut Tx) {
    for face in ook_layout::reading_faces(ook_core::FontFamily::Publisher).1 {
        tx.add_static_font(face);
    }
}

/// A pill's shape (#318 §3): 44 high with round ends, its padding (13 compact, else 19) and its
/// ring, 2 pt in the accent 3 pt out, on keyboard focus. The chat's Reset, Send and Stop are
/// pills (#325); the caller adds the fill, the label and the press.
pub(crate) fn pill(compact: bool, ring: Color) -> El {
    row()
        .h(PILL)
        .px(if compact { 13.0 } else { 19.0 })
        .radius(PILL / 2.0)
        .items_center()
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, ring)
}

/// A disabled control's opacity (#318 §3: "mute toward 50 %").
pub(crate) const DISABLED: f32 = 0.5;

/// The words on a pill: 15 pt medium, 14 compact (#318 §3), out of the a11y tree (the button
/// carries the name). Keyed `<key>-label`.
pub(crate) fn pill_label(key: &str, words: &'static str, compact: bool, color: Color) -> El {
    text(words)
        .key(format!("{key}-label"))
        .font(TextStyle::new(if compact { 14.0 } else { 15.0 }, 500.0))
        .color(color)
        .a11y_hidden()
}

/// A neutral pill on `shape` (a [`pill`]): glass's flat composite (it sits on paper or flat
/// glass), with the hover and press washes, and the delete dialog's Cancel's edge: one that holds
/// 3:1 against the glass or paper round it (#318 §2, "essential control boundaries"; the study's
/// white rim alone is about 1.1:1; decided for every neutral pill at once in #327). A `disabled`
/// one keeps its place, its words muted to half (#318 §3): the glass keeps its edge. The chat's
/// Reset and Stop, Settings' Reset to default and Use global.
pub(crate) fn neutral_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
    reduced: bool,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let ink = if disabled {
        Color { a: DISABLED, ..r.ink }
    } else {
        r.ink
    };
    let look = washed(
        glass(
            shape.child(pill_label(key, words, compact, ink)),
            theme,
            Layer::Control,
            Backdrop::Uniform,
            reduced,
        )
        .border(1.0, r.control_edge),
        theme,
    );
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// The primary action on `shape` (a [`pill`]): ink with paper lettering (#318 §3). Off, its fill
/// is muted halfway to the paper, opaque. The chat's Send, Settings' Save.
pub(crate) fn primary_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let fill = if disabled { muted(r.ink, r.paper) } else { r.ink };
    let look = shape
        .fill(fill)
        .hover(Color { a: 0.14, ..r.paper })
        .press(Color { a: 0.24, ..r.paper })
        .child(pill_label(key, words, compact, r.paper));
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// A destructive action on `shape` (a [`pill`]): `#C83930` with white, `#AD3029` under the
/// pointer and pressed (#318 §3). Off, its fill is muted halfway to the paper. Settings' Forget.
pub(crate) fn destructive_pill(
    shape: El,
    key: &str,
    words: &'static str,
    compact: bool,
    disabled: bool,
    theme: Theme,
) -> rune_kit::headless::Button {
    let r = roles(theme);
    let look = if disabled {
        shape.fill(muted(r.destructive, r.paper))
    } else {
        shape
            .fill(r.destructive)
            .hover_fill(r.destructive_pressed)
            .press_fill(r.destructive_pressed)
    };
    let look = look.child(pill_label(key, words, compact, r.on_destructive));
    rune_kit::headless::Button::new(look).label(words).disabled(disabled)
}

/// `color` muted halfway toward `toward` (#318 §3: a disabled control "mutes toward 50 %"),
/// opaque, mixed in sRGB as the role table's mixes are.
pub(crate) fn muted(color: Color, toward: Color) -> Color {
    use rune::color::{srgb_decode, srgb_encode};
    let m = |a: f32, b: f32| srgb_decode(srgb_encode(a) + (srgb_encode(b) - srgb_encode(a)) * DISABLED);
    Color {
        r: m(color.r, toward.r),
        g: m(color.g, toward.g),
        b: m(color.b, toward.b),
        a: 1.0,
    }
}

/// A [`pill`] whose ring shows however it was focused (a click or a tap too): the header's tools
/// and the delete dialog's two buttons, so the dialog opens with Cancel's ring showing.
fn pill_shape(compact: bool, ring: Color) -> El {
    pill(compact, ring).focus_ring_always()
}

/// The header's hover and press washes over a tool's glass (#318 §3: 6 % and 12 % ink): they
/// tint what's under them, so the press doesn't move the hit box. The chat's glass controls take
/// them too.
pub(crate) fn washed(tool: El, theme: Theme) -> El {
    let r = roles(theme);
    tool.hover(Color { a: 0.06, ..r.ink }).press(Color { a: 0.12, ..r.ink })
}

/// A header tool as a pill of flat glass: its words in `label`, and `glyph` before them. The
/// accent ink marks the primary one (Add). The press goes on the button built around it.
fn tool_look(
    theme: Theme,
    reduced: bool,
    compact: bool,
    label: &'static str,
    glyph: Option<&'static Icon>,
    accent: bool,
) -> El {
    let r = roles(theme);
    let color = if accent { r.accent_ink } else { r.ink };
    // The study's `.add{gap:5px;padding-left:14px}` (13 on a compact width, as every pill).
    let mut look = pill_shape(compact, r.focus).gap(5.0);
    if glyph.is_some() && !compact {
        look = look.pl(14.0);
    }
    if let Some(glyph) = glyph {
        look = look.child(icon(glyph, TOOL_GLYPH).color(color).a11y_hidden());
    }
    let look = look.child(
        text(label)
            .a11y_hidden()
            .font(TextStyle::new(if compact { 14.0 } else { 15.0 }, 500.0))
            .color(color),
    );
    washed(glass(look, theme, Layer::Control, Backdrop::Uniform, reduced), theme)
}

/// A header tool as a 44 pt circle of flat glass holding `glyph` (the gear). The press goes on
/// the button built around it.
pub(crate) fn round_tool(theme: Theme, reduced: bool, glyph: &'static Icon) -> El {
    let r = roles(theme);
    let look = row()
        .size(PILL, PILL)
        .radius(PILL / 2.0)
        .center()
        .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
        .focus_ring_always()
        .child(icon(glyph, TOOL_GLYPH).color(r.ink).a11y_hidden());
    washed(glass(look, theme, Layer::Control, Backdrop::Uniform, reduced), theme)
}

/// Edit, or Done while in edit mode: the header's tool beside Add.
fn edit_toggle(mode: Mode, theme: Theme, reduced: bool, compact: bool) -> El {
    let editing = mode != Mode::Browsing;
    let words = if editing { "Done" } else { "Edit" };
    rune_kit::headless::Button::new(tool_look(theme, reduced, compact, words, None, false))
        .label(if editing { "Done" } else { "Edit library" })
        .on_press(move |s: &mut State| {
            s.shelf.set_mode(if editing { Mode::Browsing } else { Mode::Editing });
            // Opening edit mode clears the status line (#102).
            if !editing {
                s.shelf.clear_status();
            }
        })
        .build()
        .key("edit-toggle")
}

/// The delete dialog's widest (#318 §4), and its share of a narrower window.
const DIALOG_MAX: f32 = 410.0;
const DIALOG_SHARE: f32 = 0.92;
/// A window this narrow or narrower is compact (#318 §4: the grid's two-column width): the
/// dialog's padding, its pills' padding and their type step down.
const COMPACT: f32 = 495.0;
/// The pills' height, and their ends' radius: half of it, so the ends are round (#318 §3).
const PILL: f32 = 44.0;

/// "Delete book?" (#109, restyled by #318 §4): a centred modal of glass over edit mode, blurring
/// the covers under it, with the book's title in its message and two matching pills, Cancel
/// (neutral glass) then Delete (solid destructive). It opens on Cancel, its first control (Rune's
/// modal focuses the first; `escape_cancels_delete_then_leaves_edit_mode` pins it), with its ring
/// showing however it was opened (`focus_ring_always`: a click or a tap too), so a slip of Return
/// presses Cancel. Escape and a press outside are Cancel too, and Rune's modal hands focus back to
/// the book's delete button. Focus stays on one of the two pills while it's open (a click on its
/// words moves none), so Return always presses one of them. Under Reduce Transparency (`reduced`)
/// it's opaque. Under Reduce Motion (`still`) it shows and goes at once, scrim and all (#327):
/// otherwise both fade in, and Rune's Reduce Motion keeps a short fade, the glass's blur building
/// up with it (Apple: no animating into and out of blurs).
fn confirm_dialog(
    book: &library::Book,
    theme: Theme,
    (window_width, window_height): (f32, f32),
    (reduced, still): (bool, bool),
    layer: &mut Vec<El>,
) {
    let r = roles(theme);
    let compact = window_width <= COMPACT;
    let pad = if compact { 18.0 } else { 24.0 };
    let message = format!("{} will be removed from this device.", book.title);
    let cancel = |s: &mut State| s.shelf.set_mode(Mode::Editing);
    let pill = |key: &'static str, label: &'static str, color: Color| {
        pill_shape(compact, r.focus).key(key).child(
            text(label)
                .key(format!("{key}-label"))
                .font(TextStyle::new(if compact { 14.0 } else { 15.0 }, 500.0))
                .color(color)
                .a11y_hidden(),
        )
    };
    let cancel_pill = glass(
        pill("delete-cancel", "Cancel", r.ink),
        theme,
        Layer::Control,
        Backdrop::Uniform,
        reduced,
    )
    // Quiet, but an edge that holds 3:1 on the glass (#318 §2).
    .border(1.0, r.control_edge)
    .hover_fill(r.hover)
    .press_fill(r.pressed);
    let delete_pill = pill("delete-confirm", "Delete", r.on_destructive)
        .fill(r.destructive)
        .border(1.0, r.destructive_edge)
        .hover_fill(r.destructive_pressed)
        .press_fill(r.destructive_pressed);
    let actions = row()
        .key("delete-actions")
        .w_full()
        .justify_end()
        .gap(12.0)
        .child(
            rune_kit::headless::Button::new(cancel_pill)
                .label("Cancel")
                .on_press(cancel)
                .build(),
        )
        .child(
            rune_kit::headless::Button::new(delete_pill)
                .label("Delete")
                .on_press(delete_confirmed)
                .build(),
        );
    // The title and the message scroll if a long title needs it; the actions stay in view.
    let words = col()
        .key("delete-words")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(12.0)
        .child(
            text("Delete book?")
                .key("delete-title")
                .font(TextStyle::new(29.0, 600.0).lh(34.0))
                .color(r.ink)
                .wrap()
                .w_full(),
        )
        .child(
            text(message.clone())
                .key("delete-message")
                .font(TextStyle::new(14.0, 400.0).lh(21.0))
                .color(r.quiet_on_glass)
                .wrap()
                .w_full(),
        );
    let margin = 16.0;
    let panel = col()
        .w((window_width * DIALOG_SHARE).min(DIALOG_MAX))
        .max_h((window_height - 2.0 * margin).max(0.0))
        .min_h(0.0)
        .padding(pad)
        .gap(24.0)
        .radius(26.0)
        .child(words)
        .child(actions);
    let panel = glass(panel, theme, Layer::Modal, Backdrop::Changing, reduced);
    let mut scrim = el().fill(r.scrim);
    let panel = if still {
        scrim = scrim.transition(Transition::none());
        panel.transition(Transition::none())
    } else {
        panel
    };
    rune_kit::headless::Dialog::new("delete-dialog")
        .open(true)
        .label("Delete book?")
        .description(message)
        .scrim(scrim)
        // The panel fades in (Rune's default), what holds it doesn't (#333). An ancestor drawn
        // as a layer of its own (fading or below full opacity, `group_opacity`, `blur`, `cache`
        // or a rotation: Rune's Backdrop Roots, `El::backdrop_blur`) makes the blur inside it
        // sample only that layer, so for the container's whole fade (0.3 s and its tail, ~0.7 s)
        // the glass was its thin fill over sharp covers. The panel's own fade fades the blur
        // with it and still blurs the covers. Instant out too: the dialog goes whole.
        .layer_box(
            col()
                .padding(margin)
                .center()
                .transition_motion(Anim::INSTANT, Anim::INSTANT),
        )
        .content(panel)
        .on_close(cancel)
        .build(layer);
}

/// A message in place of the grid, centred.
fn notice(message: String, theme: Theme) -> El {
    col().key("library-notice").grow(1.0).center().px(24.0).child(
        text(message)
            .font(TextStyle::new(15.0, 400.0))
            .color(quiet(theme))
            .wrap()
            .shrink()
            .align(Align::Center),
    )
}

/// The covers in rows of `columns.count` (#318 §4's table), centred in the width and scrolling
/// vertically; the last row is left-aligned, and the rows are one continuous grid. A cover is a
/// whole number of device pixels (at `scale`) wide and high, so its art, decoded to that size, is
/// drawn a pixel to a pixel; what's left over goes to the right margin.
fn grid(
    books: &[library::Book],
    covers: &Covers,
    columns: Columns,
    side: f32,
    scale: f32,
    editing: bool,
    theme: Theme,
) -> El {
    let cover_width = ((columns.width - columns.gap * (columns.count - 1) as f32) / columns.count as f32).max(1.0);
    let scale = scale.max(1.0);
    let size = (
        ((cover_width * scale).floor() / scale).max(1.0),
        (cover_width * 1.5 * scale).round() / scale,
    );
    // Keyed, so a reflow that changes the number of rows doesn't reassign the rows' identity
    // (Rune's "unkeyed sibling shift" warning on a resize, #126's review).
    let rows = books.chunks(columns.count).enumerate().map(|(i, chunk)| {
        row()
            .key(format!("library-row-{i}"))
            // Not a node of its own: the covers stay the grid's list items to a screen reader.
            .role("presentation")
            .gap(columns.gap)
            .children(chunk.iter().map(|book| {
                let art = book.cover_name.as_deref().and_then(|name| covers.pixels(name));
                cover(book, art, size, editing, theme)
            }))
    });
    col()
        .key("library-grid")
        // Where the covers come near, so their art is asked for (`covers`).
        .on_layout_tx(grid_laid_out)
        .role("list")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .pb(GRID_BOTTOM)
        .px(side)
        .gap(columns.row_gap)
        .children(rows)
}

/// The key of book `id`'s cover.
pub(crate) fn cover_key(id: i64) -> String {
    format!("cover-{id}")
}

/// The key of book `id`'s delete button in edit mode.
pub(crate) fn delete_key(id: i64) -> String {
    format!("delete-{id}")
}

/// The delete button's hit area, a square this many points on a side.
pub(crate) const DELETE_HIT: f32 = 44.0;
/// The drawn button: a red circle this wide (#318 §4), centred in the hit area.
const DELETE_DISC: f32 = 30.0;
/// Its glyph's size.
const DELETE_GLYPH: f32 = 18.0;

/// The delete button's glyph: a bin.
static TRASH: Icon = Icon {
    name: "ook-trash",
    view: 16.0,
    body: r#"<path d="M3 4.5H13M6.5 4.5V3H9.5V4.5M4.5 4.5L5 13H11L11.5 4.5M7 7V11M9 7V11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A book's cover, 2:3 with rounded corners and a soft contact shadow: its `art` filling the
/// cell, cropped centred (decoded to the cell's size, so drawn a pixel to a pixel) or, for a cover
/// of another shape, fitted whole on the tint; until then, or when it has none, the placeholder:
/// its title and author on a quiet tint, and nothing else (no caption sits under a cover). The
/// whole cover is one button, "Open <title>"; in edit mode it is none (a tap does nothing) and
/// carries a delete button, "Delete <title>", instead.
fn cover(book: &library::Book, art: Option<&Pixels>, (width, height): (f32, f32), editing: bool, theme: Theme) -> El {
    let id = book.id;
    let r = roles(theme);
    let mut cover = col()
        .key(cover_key(id))
        .size(width, height)
        .radius(COVER_RADIUS)
        // A crisp rounded edge: a soft clip would fade the art's outer pt.
        .clip_rounded(COVER_RADIUS);
    cover = match art {
        // A cover of another shape is fitted whole, on the tint (`ook_layout::MAX_CROP`).
        Some(_) => cover.fill(cover_fill(theme)),
        None => placeholder(cover, book, theme),
    };
    // The art fills the cover. It's keyed on the cover file's name, so a re-imported cover is a
    // new element, which reports where it's laid out and so asks for its art (`covers`).
    if let Some(name) = book.cover_name.clone() {
        let mut layer = el()
            .key(format!("art-{name}"))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .a11y_hidden()
            .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| cover_laid_out(s, &name, rect, tx));
        if let Some(art) = art {
            layer = layer.pixels_fit(art, SurfaceFit::Fit);
        }
        cover = cover.child(layer);
    }
    cover = if editing {
        cover.role("group").label(book.title.clone())
    } else {
        cover
            .role("button")
            .label(format!("Open {}", book.title))
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| open_book(s, id, tx))
    };
    if editing {
        // A 30 pt red circle in a 44 pt hit area (the iOS touch minimum), at the cover's upper
        // trailing corner: the wrapper takes the press, labelled and focusable, and the circle
        // inside is the look, with the ring round it (a ring on the wrapper would sit 5 pt outside
        // the cover's corner, where the clip cuts it). It's over the art or above the
        // placeholder's title.
        let disc = el()
            .size(DELETE_DISC, DELETE_DISC)
            .radius(DELETE_DISC / 2.0)
            .center()
            .fill(r.destructive)
            .group_fill(r.destructive_pressed)
            .box_shadow(Shadow {
                y: 1.0,
                blur: 5.0,
                color: Color {
                    a: 0.27,
                    ..Color::BLACK
                },
                ..Shadow::default()
            })
            .focus_ring(FOCUS_RING.width, FOCUS_RING.offset, r.focus)
            .focus_ring_always()
            .child(icon(&TRASH, DELETE_GLYPH).color(r.on_destructive).a11y_hidden());
        cover = cover.child(
            el().key(delete_key(id))
                .role("button")
                .label(format!("Delete {}", book.title))
                .focusable(true)
                .no_focus_ring()
                .hover_group()
                .size(DELETE_HIT, DELETE_HIT)
                .center()
                .pin(None, Some(0.0), Some(0.0), None)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.shelf.set_mode(Mode::Deleting(id));
                    // Under Reduce Motion the dialog shows whole at once, its words and pills
                    // too, not fading in (#327): see `confirm_dialog`.
                    if s.reduced_motion.get() {
                        tx.instant();
                    }
                })
                .child(disc),
        );
    }
    // The shadow is on a slot of its own: a clip would cut the cover's own.
    let [near, far] = cover_shadows();
    el().key(format!("slot-{id}"))
        .role("presentation")
        .size(width, height)
        .radius(COVER_RADIUS)
        .box_shadow(near)
        .box_shadow(far)
        .child(cover)
}

/// The placeholder in `cover`: the book's title and author on the tint, with room above the
/// title for the delete button in edit mode (so it never moves).
fn placeholder(cover: El, book: &library::Book, theme: Theme) -> El {
    let id = book.id;
    // The study's padding: 45 above (it clears the 44 pt delete target), 16 aside, 12 below.
    let mut cover = cover.px(16.0).pt(45.0).pb(12.0).gap(6.0).fill(cover_fill(theme));
    cover = cover.child(
        text(book.title.clone())
            .key(format!("cover-{id}-title"))
            .a11y_hidden()
            .font(TextStyle::new(15.0, 600.0))
            .color(ink(theme))
            .wrap()
            .shrink(),
    );
    if let Some(author) = &book.author {
        cover = cover.child(
            text(author.clone())
                .key(format!("cover-{id}-author"))
                .a11y_hidden()
                .font(TextStyle::new(13.0, 400.0))
                .color(quiet(theme))
                .wrap()
                .shrink(),
        );
    }
    cover
}

/// The book view's way out when its book failed to open: "Back to library".
pub(crate) fn back_button(kit: &Kit) -> El {
    Button::new("Back to library")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State, tx: &mut Tx| {
            show(s);
            tx.instant();
        })
        .build(kit)
        .key("back-to-library")
}

/// The `library-edit` and `library-delete` scenes: edit mode, and with `dialog` the confirm
/// dialog for the first book.
pub(crate) fn edit_scene(s: &mut State, dialog: bool) {
    let first = s.shelf.books().first().map(|b| b.id);
    s.shelf.set_mode(match first {
        Some(id) if dialog => Mode::Deleting(id),
        _ => Mode::Editing,
    });
}

/// The `library-book-panel` scenes (#249): the library's first book opens at launch, as a press on
/// its cover opens it (on its first page), with the reading settings panel open on its This book
/// group. With no book in `--data-dir` the library shows.
pub(crate) fn book_panel_scene(s: &mut State) {
    show(s);
    let Shelf::Open { library, books, .. } = &s.shelf else {
        return;
    };
    let Some(book) = books.first() else { return };
    let Ok(path) = library.file_path(&book.file_name) else {
        return;
    };
    s.launch = Some(Opening {
        source: crate::Source::Path(path),
        spine: None,
        position: None,
    });
    s.reading = Some(Reading {
        id: book.id,
        stored: None,
    });
    s.panel_open = true;
    crate::prompt_template::opened(s, crate::prompt_template::Which::Book);
}
