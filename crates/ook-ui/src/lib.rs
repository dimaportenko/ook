//! The Rune app: every screen of the reader, built by [`app`] from the [`Services`] a platform
//! shell hands it (#10). `apps/macos` runs it in a window; `apps/ios/ook-ios` hands it to Rune's
//! `RuneView` (ADR-0004). Tests run it headless with [`testing`]'s services.
//!
//! Slice 1 so far: the book view opens one chapter, lays it out on a worker thread, shows its
//! pages as `Pixels` and turns them by key and edge click, with an "N of M" label. Selection
//! and resize handling land in the next tickets.

use std::path::PathBuf;

use ook_core::page_label;
use ook_layout::Viewport;
use rune::{Align, App, AppSpec, Cx, El, Key, KeyEvent, TextStyle, Tx, Waker, el, oklch, text};

mod book;
pub mod testing;

pub use book::{Book, Status};

/// What the app is given by its platform shell. Later slices add one field each (the library,
/// the platform services, the AI provider).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Services {
    /// The publication to open.
    pub publication: PathBuf,
    /// The spine index to open, or `None` for the first content document with text.
    pub spine: Option<usize>,
}

impl Services {
    pub fn new(publication: impl Into<PathBuf>) -> Services {
        Services {
            publication: publication.into(),
            spine: None,
        }
    }
}

/// The app's state.
pub struct State {
    services: Option<Services>,
    book: Option<Book>,
}

impl State {
    /// The open book, once the app has started.
    pub fn book(&self) -> Option<&Book> {
        self.book.as_ref()
    }
}

/// A named state `--snap --scene <name>` renders: a change to the initial state.
type Scene = (&'static str, fn(&mut State));

/// The scenes `--snap --scene <name>` renders (#21: every screen registers one). The book
/// scene is the app as it opens.
const SCENES: &[Scene] = &[("book", |_| {})];

/// The whole app over `services`, ready to `run()`, embed, or run headless.
pub fn app(services: Services) -> App<State> {
    let spec = AppSpec {
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(
            "Ook",
            (900.0, 1100.0),
            || State {
                services: None,
                book: None,
            },
            view,
        )
    };
    App::new(spec)
        .init(move || State {
            services: Some(services),
            book: None,
        })
        // `--snap --settle` waits for the layout worker before capturing.
        .settle_ready(std::time::Duration::from_secs(10), |s: &State| {
            !s.book().is_some_and(Book::busy)
        })
}

/// Starts the layout worker, which wakes the app whenever it has pages.
fn setup(s: &mut State, wake: Waker) {
    if let Some(services) = s.services.clone() {
        s.book = Some(Book::open(services, wake));
    }
}

fn poll(s: &mut State, _clock: f64, _tx: &mut rune::Tx) -> bool {
    s.book.as_mut().is_some_and(Book::poll)
}

/// The Day theme's page colours (ook-reader's `#ffffff` paper, `#121212` ink).
fn paper() -> rune::Color {
    oklch(1.0, 0.0, 0.0)
}
fn ink() -> rune::Color {
    oklch(0.18, 0.0, 0.0)
}
/// The "N of M" label's colour: quieter than the text.
fn folio() -> rune::Color {
    oklch(0.55, 0.0, 0.0)
}

/// How far the top of the "N of M" label sits above the view's bottom edge, inside the page
/// gutter.
const LABEL_RISE: f32 = 20.0;

/// The share of the view's width at either edge where a click turns the page (ook-reader's
/// turn zones). The centre is left for the chrome toggle (slice 3).
const EDGE_ZONE: f32 = 0.2;

/// Page turns from the keyboard: →, Space and PageDown forward; ←, Shift+Space and PageUp back.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let delta = match &ev.key {
        Key::Right | Key::PageDown => 1,
        Key::Left | Key::PageUp => -1,
        Key::Text(t) if t == " " && !ev.mods.cmd => {
            if ev.mods.shift {
                -1
            } else {
                1
            }
        }
        _ => return false,
    };
    turn(s, delta, tx);
    true
}

/// A click in an edge zone turns the page that way; a click in the centre does nothing.
fn on_stage_press(s: &mut State, tx: &mut Tx) {
    let Some(p) = tx.press_point() else { return };
    let delta = if p.x < p.w * EDGE_ZONE {
        -1
    } else if p.x > p.w * (1.0 - EDGE_ZONE) {
        1
    } else {
        return;
    };
    turn(s, delta, tx);
}

/// A page turn. It snaps: the pages land in place and the one leaving the mounted five goes at
/// once (slice 5 animates turns).
fn turn(s: &mut State, delta: isize, tx: &mut Tx) {
    if s.book.as_mut().is_some_and(|b| b.turn(delta)) {
        tx.instant();
    }
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let stage = el()
        .key("book")
        .w_full()
        .h_full()
        .fill(paper())
        .clip_soft(0.0)
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            if let Some(book) = &mut s.book {
                book.resize(Viewport { width, height }, scale);
            }
        })
        .on_background_press_tx(on_stage_press);
    let Some(book) = &s.book else {
        return stage.center().child(text("No book").color(ink()));
    };
    match book.status() {
        Status::Loading => stage,
        Status::Failed(e) => stage.center().child(text(e.clone()).color(ink())),
        Status::Ready => {
            let mut stage = stage;
            // The mounted pages side by side, the current one over the view. A turn snaps
            // (slice 5 animates it).
            for i in book.mounted() {
                let page = &book.pages()[i];
                let dx = (i as f32 - book.current() as f32) * page.width;
                let mut el = el()
                    .key(format!("page-{i}"))
                    .absolute(dx, 0.0)
                    .size(page.width, page.height);
                if let Some(pixels) = book.pixels(i) {
                    el = el.pixels(pixels);
                }
                stage = stage.child(el.a11y_hidden());
            }
            let page = &book.pages()[book.current()];
            stage.child(
                text(page_label(book.current(), book.pages().len()))
                    .key("page-label")
                    .font(TextStyle::new(12.0, 400.0))
                    .color(folio())
                    .absolute(0.0, page.height - LABEL_RISE)
                    .w(page.width)
                    .align(Align::Center),
            )
        }
    }
}
