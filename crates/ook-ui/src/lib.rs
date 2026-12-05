//! The Rune app: every screen of the reader, built by [`app`] from the [`Services`] a platform
//! shell hands it (#10). `apps/macos` runs it in a window; `apps/ios/ook-ios` hands it to Rune's
//! `RuneView` (ADR-0004). Tests run it headless with [`testing`]'s services.
//!
//! Slice 1 so far: the book scene is an empty page showing which publication it was given. The
//! book view (layout on a worker, `Pixels` pages, turns, selection) lands in the next tickets.

use std::path::PathBuf;

use rune::{App, AppSpec, Cx, El, oklch, text};

pub mod testing;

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
}

impl State {
    /// The publication the app was asked to open, if any.
    pub fn publication(&self) -> Option<&std::path::Path> {
        self.services.as_ref().map(|s| s.publication.as_path())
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
        ..AppSpec::new("Ook", (900.0, 1100.0), || State { services: None }, view)
    };
    App::new(spec).init(move || State {
        services: Some(services),
    })
}

/// The Day theme's page colours (ook-reader's `#ffffff` paper, `#121212` ink).
fn paper() -> rune::Color {
    oklch(1.0, 0.0, 0.0)
}
fn ink() -> rune::Color {
    oklch(0.18, 0.0, 0.0)
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let title = s
        .publication()
        .and_then(|p| p.file_name())
        .map_or_else(|| "No book".to_owned(), |n| n.to_string_lossy().into_owned());
    rune::col()
        .key("book")
        .w_full()
        .h_full()
        .center()
        .fill(paper())
        .child(text(title).color(ink()))
}
