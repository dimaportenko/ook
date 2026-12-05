//! The Rune app: every screen of the reader, built by [`app`] from the [`Services`] a platform
//! shell hands it (#10). `apps/macos` runs it in a window; `apps/ios/ook-ios` hands it to Rune's
//! `RuneView` (ADR-0004). Tests run it headless with [`testing`]'s services.
//!
//! Slice 1 so far: the book view opens one chapter, lays it out on a worker thread and shows its
//! first page as `Pixels`. Turns, selection and resize handling land in the next tickets.

use std::path::PathBuf;

use ook_layout::Viewport;
use rune::{App, AppSpec, Cx, El, Waker, el, oklch, text};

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
            !s.book().is_some_and(|b| matches!(b.status(), Status::Loading))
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

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let stage =
        el().key("book")
            .w_full()
            .h_full()
            .fill(paper())
            .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
                let scale = tx.scale();
                if let Some(book) = &mut s.book {
                    book.resize(Viewport { width, height }, scale);
                }
            });
    let Some(book) = &s.book else {
        return stage.center().child(text("No book").color(ink()));
    };
    match book.status() {
        Status::Loading => stage,
        Status::Failed(e) => stage.center().child(text(e.clone()).color(ink())),
        Status::Ready => {
            let page = &book.pages()[0];
            stage.child(
                el().key("page-0")
                    .absolute(0.0, 0.0)
                    .size(page.width, page.height)
                    .pixels(book.pixels())
                    .a11y_hidden(),
            )
        }
    }
}
