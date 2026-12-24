//! The Rune app: every screen of the reader, built by [`app`] from the [`Services`] a platform
//! shell hands it (#10). `apps/macos` runs it in a window; `apps/ios/ook-ios` hands it to Rune's
//! `RuneView` (ADR-0004). Tests run it headless with [`testing`]'s services.
//!
//! The app shows one **screen** at a time (#106): the library (`library`), where it opens, or
//! the book view. A cover opens its book; the chrome's Close goes back to the library. A loose
//! book (a path on the macOS command line) opens straight into the book view and isn't imported.
//!
//! The book view is one page strip across chapters (#12): the current chapter and its
//! neighbours are laid out on a worker thread and shown as `Pixels` under one selectable text
//! layer per block, turned by key, edge click and edge tap across chapter boundaries, with an
//! "N of M" label for the current chapter. Every turn slides the strip on one spring (#135,
//! [`strip`]). The current page is the accessible document (#23). A
//! resize lays the chapters out again once it pauses, on the page holding the reading position.
//! A memory warning (iOS) gives back the layout worker's glyph cache and keeps the mounted pages.
//! On iOS the page sits inside the safe area, with the paper filling the view to its edges.
//! The chrome is always shown (#198): a header row at the top of the safe area with a close
//! button, the chapter label and a ToC button, and the page sits below it, never under it. The
//! ToC button opens the ToC in a popover, and picking an entry jumps to it, `#fragment` included.
//! A tap or click in the centre of the page does nothing. What a press, a drag or a key on the
//! page means is decided in one place, the gesture arbiter ([`gesture`], ADR-0005); the page's
//! handlers only translate.
//!
//! The theme paints every screen (#203, [`theme`]): the reading settings are read from the
//! library's database as it opens and saved on each change. The header's "Aa" button opens the
//! reading settings panel ([`panel`]) below it. A theme change repaints the pages on the worker,
//! with no layout, and the view swaps the page, the paper and the chrome to the new theme in one
//! frame, once the page on screen's new raster is in. A typography step ([`stepper`], #204) lays
//! the window out again under a new key, restyling the worker's kept blocks with no parse, and
//! lands on the reading position's page, the old page's pixels kept over it until it's drawn.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ook_core::{ReadingSettings, Spot, Theme, TocEntry, Typography};
use ook_core::{folio, folio_label, page_words};
use ook_layout::Viewport;
use rune::{
    Align, Anim, App, AppSpec, ColorScheme, Current, Cursor, Curve, Cx, Easing, El, GesturePhase, Icon, Key, KeyEvent,
    Link, LinkPaint, LiveRegion, PointerButton, PointerKind, StatusBarStyle, SystemChrome, TextStyle, Tx, WakeKey,
    Waker, WheelEvent, col, el, positioned_text, row, text,
};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Placement, Popover, SelectState, popover};

mod ai_settings;
mod audio_session;
mod book;
mod chat;
mod counter;
mod covers;
mod gate;
mod gesture;
mod import;
pub mod keychain;
mod library;
mod panel;
mod pills;
mod prompt_template;
mod scrubber;
mod selection_menu;
mod settings_screen;
mod slide;
mod speak;
mod speak_popup;
mod stepper;
mod strip;
#[cfg(feature = "testing")]
pub mod testing;
mod theme;

pub use ai_settings::Secrets;
pub use audio_session::{KeepAlive, SerialSession, SpeechSession};
#[doc(hidden)]
pub use book::Holds;
pub use book::{Book, Followed, Opening, Status};
use book::{CountWatch, ImageLayer, OpeningWatch};
#[cfg(feature = "testing")]
pub use book::{FirstOpen, ThemeChange, TypographyChange};
pub use chat::{Providers, providers};
#[doc(hidden)]
pub use gate::Gate;
use gesture::{Arbiter, Element, Input, LinkAt, Phase, Pointer, Verdict};
pub use settings_screen::NOTICES;
pub use speak::{SpeechFactory, system as system_speech};

/// Unix seconds now: the wall clock in the apps (`ook_core::clock::now_secs`), a settable one in
/// tests (`testing::TestLibrary`), so no test reads the wall clock.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// What the app is given by its platform shell. Later slices add one field each (the platform
/// services, the AI provider).
#[derive(Clone)]
pub struct Services {
    /// A loose book to open at launch (`ook-macos <path>`): not imported, its position held in
    /// memory only. `None` opens the library.
    pub publication: Option<Source>,
    /// The loose book's spine index to open, or `None` for its first spine document (its cover,
    /// #182).
    pub spine: Option<usize>,
    /// The data folder the library lives in (ADR-0006), or `None` when there's none to be had
    /// (no home folder): the library screen then says so.
    pub data: Option<ook_core::Config>,
    /// What the library stamps `added_at` and `last_opened_at` with.
    pub clock: Clock,
    /// Where managed copies get their names: UUIDs in the apps, a counter in tests.
    pub names: ook_core::library::Names,
    /// Tests only (`testing::gated_services`): holds the layout worker back from neighbour
    /// chapters. Always `None` in the apps.
    #[doc(hidden)]
    pub neighbour_gate: Option<Gate>,
    /// Tests only (`testing::hold_opening`): holds the layout worker back from opening the
    /// book at all. Always `None` in the apps.
    #[doc(hidden)]
    pub opening_hold: Option<Gate>,
    /// Tests only (`testing::hold_rasters`): holds the layout worker back from drawing rasters.
    /// Always `None` in the apps.
    #[doc(hidden)]
    pub raster_hold: Option<Gate>,
    /// The tests' hold on the book counter (#360): closed, no book is counted. Closed by default
    /// in test builds (the `testing` feature), so the ~480 headless tests never count a book;
    /// `testing::counting` lets a test count, as the apps do. Always `None` in the apps.
    #[doc(hidden)]
    pub count_hold: Option<Gate>,
    /// Tests only (`testing::hold_count_between_chapters`): holds the counter between its
    /// chapters, so a test can change the key while a count is under way. Always `None` in the
    /// apps.
    #[doc(hidden)]
    pub count_between: Option<Gate>,
    /// Tests only (`testing::hold_imports`): holds the library worker back from staging the
    /// picked files. Always `None` in the apps.
    #[doc(hidden)]
    pub import_gate: Option<Gate>,
    /// Tests only (`testing::hold_covers`): holds the library worker back from decoding covers.
    /// Always `None` in the apps.
    #[doc(hidden)]
    pub cover_gate: Option<Gate>,
    /// Tests only (`testing::cover_budget`): the decoded covers' memory budget in bytes, in
    /// place of the 64 MiB the apps use.
    #[doc(hidden)]
    pub cover_budget: Option<usize>,
    /// The commit this build was made from, shown small in the chrome: `Some` in dev builds
    /// ([`dev_stamp`]), `None` in release builds (#89).
    pub build_stamp: Option<&'static str>,
    /// The name AppKit saves the window's frame under (`NSWindow Frame <name>`), so the window
    /// reopens where and at the size it was left (#105). `Some` only in the macOS binary:
    /// headless tests and iOS leave it `None` and never reach AppKit.
    pub frame_autosave: Option<&'static str>,
    /// Where API keys are kept (ADR-0007): the keychain in the apps ([`keychain::store`]),
    /// `ook_core::secrets::Memory` or `testing::UnavailableStore` in tests. `None` means there's
    /// no store: Settings › AI says *Secret store unavailable*. Nothing reads it at launch.
    pub secrets: Option<Secrets>,
    /// Tests only (`testing::hold_secrets`): holds every store call back until released, so a
    /// test sees the AI section before the store answers. Always `None` in the apps.
    #[doc(hidden)]
    pub secrets_hold: Option<Gate>,
    /// Builds the provider a chat reply streams from, with its key from [`Services::secrets`]
    /// (#266): [`providers`] (`ook_ai::provider_for`) in the apps, `testing::with_replies`'
    /// scripted replies in tests. Only a reply's task calls it, off the UI thread.
    pub providers: Providers,
    /// Whether the app runs on iOS (iPhone, iPad): `cfg!(target_os = "ios")` in the apps, and a
    /// headless test's stand-in for the iOS host. iOS draws no focus ring (#351,
    /// [`theme::set_focus_rings`]).
    pub ios: bool,
    /// Makes the synthesizer Speak reads with (slice 16, decision 9), at the first Speak and
    /// never at launch: Rune's `Speech::new` in the apps ([`system_speech`]), `Speech::fake` in
    /// tests (`testing::with_speech`; a silent fake by default in test builds, so no test reaches
    /// the system's voice).
    pub speech: SpeechFactory,
    /// The audio session Speak plays in (decision 11, #389): activated just before a Speak and
    /// deactivated when the reading stops or ends, both on its worker (#410). `Some` only in
    /// `ook-ios` (`AVAudioSession`); `None` on the Mac and in tests, unless a test counts it
    /// (`testing::with_speech`).
    pub speech_session: Option<SerialSession>,
}

impl Services {
    /// The library in `data`, on the wall clock with UUID names: what the apps launch.
    pub fn library(data: Option<ook_core::Config>) -> Services {
        Services {
            publication: None,
            spine: None,
            data,
            clock: Arc::new(ook_core::clock::now_secs),
            names: ook_core::library::uuid_names(),
            neighbour_gate: None,
            opening_hold: None,
            raster_hold: None,
            // Held in test builds: a test opts in with `testing::counting`.
            #[cfg(feature = "testing")]
            count_hold: Some(Gate::closed()),
            #[cfg(not(feature = "testing"))]
            count_hold: None,
            count_between: None,
            import_gate: None,
            cover_gate: None,
            cover_budget: None,
            build_stamp: dev_stamp(),
            frame_autosave: None,
            secrets: None,
            secrets_hold: None,
            providers: providers(),
            ios: cfg!(target_os = "ios"),
            // A silent fake in test builds: a test drives one with `testing::with_speech`.
            #[cfg(feature = "testing")]
            speech: Arc::new(|| rune::Speech::fake(&rune::FakeSpeech::new())),
            #[cfg(not(feature = "testing"))]
            speech: speak::system(),
            speech_session: None,
        }
    }

    /// The EPUB at `path`, as a loose book, with no data folder (Close shows the library's "no
    /// folder" message). The macOS binary sets [`Services::data`] too.
    pub fn new(path: impl Into<PathBuf>) -> Services {
        Services {
            publication: Some(Source::Path(path.into())),
            ..Services::library(None)
        }
    }

    /// The EPUB whose zip is `bytes`, as a loose book: for tests of books built in memory.
    pub fn compiled_in(bytes: &'static [u8]) -> Services {
        Services {
            publication: Some(Source::CompiledIn(bytes)),
            ..Services::library(None)
        }
    }
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services")
            .field("publication", &self.publication)
            .field("spine", &self.spine)
            .field("data", &self.data)
            .field("neighbour_gate", &self.neighbour_gate)
            .field("opening_hold", &self.opening_hold)
            .field("raster_hold", &self.raster_hold)
            .field("count_hold", &self.count_hold)
            .field("count_between", &self.count_between)
            .field("import_gate", &self.import_gate)
            .field("cover_gate", &self.cover_gate)
            .field("cover_budget", &self.cover_budget)
            .field("build_stamp", &self.build_stamp)
            .field("frame_autosave", &self.frame_autosave)
            // Whether there's a store, never what it holds (ADR-0007).
            .field("secrets", &self.secrets.is_some())
            .field("secrets_hold", &self.secrets_hold)
            .field("ios", &self.ios)
            .finish_non_exhaustive()
    }
}

/// The short commit this build was made from, `-dirty` if the tree had changes, `unknown`
/// outside git (`build.rs`).
#[allow(clippy::disallowed_macros, reason = "a build-stamp value from build.rs, not a path")]
pub fn build_stamp() -> &'static str {
    env!("OOK_BUILD_STAMP")
}

/// [`build_stamp`] in a dev build (a debug build, or one made with `OOK_DEV_BUILD` set, as
/// `just walk` does), `None` in a release build, which stays clean.
pub fn dev_stamp() -> Option<&'static str> {
    is_dev_build().then(build_stamp)
}

/// Whether this is a dev build: a debug build, or one made with `OOK_DEV_BUILD` set (`just
/// walk`). The rule is `stamp_rules.rs`'s, applied by `build.rs`; it decides both the stamp and
/// the default data folder.
#[allow(clippy::disallowed_macros, reason = "a build-stamp value from build.rs, not a path")]
pub fn is_dev_build() -> bool {
    env!("OOK_DEV_BUILD_SHOWN") == "1"
}

/// This build's data folder (ADR-0006): `data_dir` (`--data-dir`) if given, else under `home`
/// (the apps pass `std::env::home_dir()`), in `com.dimaportenko.ook.dev` for a dev build so
/// testing never touches the real library, and `com.dimaportenko.ook` for a release build.
pub fn data_folder(data_dir: Option<PathBuf>, home: Option<&std::path::Path>) -> Option<ook_core::Config> {
    ook_core::Config::resolve(data_dir, home, is_dev_build())
}

/// Where the publication comes from. The layout worker opens it.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    /// A file (macOS, tests).
    Path(PathBuf),
    /// An EPUB's bytes in memory (tests).
    CompiledIn(&'static [u8]),
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Source::CompiledIn(bytes) => write!(f, "CompiledIn({} bytes)", bytes.len()),
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Path(path) => path.display().fmt(f),
            Source::CompiledIn(_) => f.write_str("the compiled-in book"),
        }
    }
}

/// The app's state. The **screen** is the book view while a book is open, else the library.
pub struct State {
    services: Services,
    /// The loose book to open at launch (`setup` takes it), if any.
    launch: Option<Opening>,
    /// The library screen's database and list.
    shelf: library::Shelf,
    /// The open book: `Some` is the book view.
    book: Option<Book>,
    /// Which library book is open, so its reading position is saved as it moves (#108). `None`
    /// for a loose book.
    reading: Option<library::Reading>,
    /// What the layout worker of a book opened later wakes the app with (`setup` gives it).
    wake: Option<Waker>,
    /// Whether the ToC popover is open (below the chrome).
    toc_open: bool,
    /// Whether the ToC's numbers were showing as of the last poll (#377): their appearing with the
    /// ToC open fades them in, and their going is at once.
    toc_numbers: bool,
    /// Whether the reading settings panel is open (below the chrome, #203). Never with the ToC.
    panel_open: bool,
    /// The chat panel and its chat (#266): open over the book, never with the ToC or the panel.
    chat: chat::Chat,
    /// The Settings screen (#206): `Some` while it's the screen, in place of the library. Never
    /// with a book open.
    settings_screen: Option<settings_screen::Screen>,
    /// Settings › AI's key row: its draft, its status and the store call in flight (#246).
    keys: ai_settings::Keys,
    /// Settings › AI's global prompt template editor (#248).
    template: prompt_template::Editor,
    /// The reading settings panel's editor for the open library book's template (#249): read as
    /// the panel opens.
    book_template: prompt_template::Editor,
    /// The software keyboard's overlap, as the view last read it (`Cx` has the reader, `Tx`
    /// doesn't), and as `poll` last acted on it: the panel's book template editor is revealed
    /// above it when it changes (#249).
    keyboard: std::cell::Cell<f32>,
    keyboard_seen: f32,
    /// The panel's Theme picker: whether its listbox is open.
    theme_select: SelectState,
    /// The panel's Font picker (#205): whether its listbox is open.
    font_select: SelectState,
    /// The reading settings (#203): read from the library's database as it opens (at launch,
    /// whenever there's a data folder), else the defaults, kept in memory; saved on each change.
    settings: ReadingSettings,
    /// The theme the screens are drawn in: the reader's, but for the book view's swap, which
    /// keeps the old one until the page on screen is drawn in the new one ([`Book::shown_theme`]).
    drawn: Theme,
    /// rune-kit's components in the `drawn` theme ([`theme::kit`]): built when it changes.
    kit: Kit,
    /// The kit for the reader's theme, built at the change and taken at the swap.
    next_kit: Option<(Theme, Kit)>,
    /// The theme the window's own chrome (the macOS titlebar, the iOS status bar) was last set
    /// for.
    window_theme: Option<Theme>,
    /// What page input means (ADR-0005).
    gesture: Arbiter,
    /// The page's rect in window points (the safe area's), as last laid out.
    page_rect: [f32; 4],
    /// The folio's button in window points, as last laid out (#362): a press there is off the page
    /// to the gesture arbiter.
    folio_rect: [f32; 4],
    /// The floating scrubber (#362): shown from the folio.
    scrubber: scrubber::Scrubber,
    /// Whether text on the page is selected, as the page last heard (#181): a mouse press clears
    /// Rune's selection before the page hears the press (see `step`).
    selection_heard: bool,
    /// Whether the page's edit menu may be up (#417): set as Rune builds one, and spent by the next
    /// press. Rune doesn't say when a menu closes, so it can be stale; a tap Rune then hands to the
    /// page as usual is no [`gesture::Input::Lift`].
    edit_menu: Cell<bool>,
    /// Where a pointer last went up, until `poll` reads it ([`gesture::Input::Lift`]).
    lifted: Rc<Cell<Option<[f32; 2]>>>,
    /// Speak's synthesizer, once made (slice 16).
    speaking: speak::Speaking,
    /// Tests only: counts the wakes of the app's own waker (`setup`'s), for `testing::app_wakes`.
    #[cfg(feature = "testing")]
    wakes: testing::WakeProbe,
    /// Whether the held tap's wake ([`HELD_TAP`]) is set (#217).
    held_wake: bool,
    /// The turns since the page on screen was last announced (#220): announced once they land.
    turned: Option<Turned>,
    /// The page an assistive turn, or a link VoiceOver followed (#218), landed on, while it keeps
    /// the keyboard focus (#220): the text layer the reading position is in (the first after a
    /// turn, a footnote's after a jump) is the native accessibility focus, where VoiceOver reads on
    /// (see `read_on`).
    read_on: Option<Spot>,
    /// The chapter on screen as the last poll saw it (`focus_follows`, #231).
    seen_chapter: Option<usize>,
    /// Whether the page on screen's paragraphs and headings carry the turn actions too, besides its
    /// document (#220). Always on in the apps; `testing::paragraph_turn_actions` turns it off for
    /// `just perf`'s with-and-without rows.
    paragraph_turns: bool,
    /// The page strip's motion (#135).
    strip: strip::Strip,
    /// Whether the system asks for reduced motion, as the view last read it (`Cx` has the reader,
    /// `Tx` doesn't): the strip lands turns at once then, as Rune would jump its spring, and the
    /// listboxes show and go at once (#327, [`panel::with_listbox`]).
    reduced_motion: std::cell::Cell<bool>,
    /// Whether the window's frame autosave is set up (`Services::frame_autosave`, macOS only).
    #[cfg(target_os = "macos")]
    framed: bool,
    /// Whether the library's heading faces are registered (`pills::register_heading_faces`).
    faces: bool,
}

impl State {
    fn new(mut services: Services) -> State {
        // No focus ring on iOS (#351), the first kit's included.
        theme::set_focus_rings(services.ios);
        let launch = services.publication.take().map(|source| Opening {
            source,
            spine: services.spine,
            position: None,
        });
        let mut s = State {
            services,
            launch,
            shelf: library::Shelf::Closed,
            book: None,
            reading: None,
            wake: None,
            toc_open: false,
            toc_numbers: false,
            panel_open: false,
            chat: chat::Chat::default(),
            settings_screen: None,
            keys: ai_settings::Keys::default(),
            template: prompt_template::Editor::default(),
            book_template: prompt_template::Editor::default(),
            keyboard: std::cell::Cell::new(0.0),
            keyboard_seen: 0.0,
            theme_select: SelectState::new(),
            font_select: SelectState::new(),
            settings: ReadingSettings::default(),
            drawn: Theme::default(),
            kit: theme::kit(Theme::default()),
            next_kit: None,
            window_theme: None,
            gesture: Arbiter::default(),
            page_rect: [0.0; 4],
            folio_rect: [0.0; 4],
            scrubber: scrubber::Scrubber::default(),
            selection_heard: false,
            edit_menu: Cell::new(false),
            lifted: Rc::default(),
            speaking: speak::Speaking::default(),
            #[cfg(feature = "testing")]
            wakes: testing::WakeProbe::default(),
            held_wake: false,
            turned: None,
            read_on: None,
            seen_chapter: None,
            paragraph_turns: true,
            strip: strip::Strip::default(),
            reduced_motion: std::cell::Cell::new(false),
            #[cfg(target_os = "macos")]
            framed: false,
            faces: false,
        };
        if s.launch.is_none() {
            library::show(&mut s);
        } else {
            // The loose book opens in the saved reading settings (#211's review).
            library::open_store(&mut s);
        }
        s
    }

    /// The open book: `Some` while the book view is the screen.
    pub fn book(&self) -> Option<&Book> {
        self.book.as_ref()
    }

    /// The library's books in the order the grid shows them (none while it isn't open).
    pub fn library_books(&self) -> &[ook_core::library::Book] {
        self.shelf.books()
    }

    /// The reading settings: the reader's latest choices.
    pub fn settings(&self) -> &ReadingSettings {
        &self.settings
    }

    /// The theme the screens are drawn in now (see `drawn`).
    pub fn theme(&self) -> Theme {
        self.drawn
    }

    /// rune-kit's components in [`State::theme`].
    pub(crate) fn kit(&self) -> &Kit {
        &self.kit
    }
}

/// The reading settings read as the library opens (#203), drawn at once: no book is open then,
/// so there's no page to wait for.
pub(crate) fn adopt_settings(s: &mut State, settings: ReadingSettings) {
    s.settings = settings;
    if s.drawn != settings.theme {
        s.drawn = settings.theme;
        s.kit = theme::kit(settings.theme);
    }
    s.next_kit = None;
}

/// The reader picked `theme` (#203): it's saved, the new kit is built, and the book (if one is
/// open) asks its worker for every mounted page again in it, with no layout. Until the page on
/// screen's new raster is in, the view keeps drawing the old theme (`follow_theme` swaps).
pub(crate) fn choose_theme(s: &mut State, theme: Theme, tx: &mut Tx) {
    if theme == s.settings.theme {
        return;
    }
    #[cfg(feature = "testing")]
    let release = std::time::Instant::now();
    s.settings.theme = theme;
    library::save_settings(s);
    #[cfg(feature = "testing")]
    let saved = std::time::Instant::now();
    // Back to the theme on screen before the swap: its kit is the one in use.
    s.next_kit = (theme != s.drawn).then(|| (theme, theme::kit(theme)));
    #[cfg(feature = "testing")]
    let kit = std::time::Instant::now();
    if let Some(book) = &mut s.book {
        book.set_theme(theme);
        #[cfg(feature = "testing")]
        book.mark_app_steps(theme, [release, saved, kit]);
    }
    tx.instant();
}

/// The reader stepped a typography setting to `typography` (#204): it's saved, and the book (if
/// one is open) lays its window out again under it, the page on screen staying until its chapter
/// is laid out, then landing on the reading position (`Book::set_typography`). A selection on
/// the page goes: its text moves (#201's overlap table). A step to what the reader already has
/// does nothing: two presses on + at 225 % in one frame (two clicks, two screen-reader presses)
/// both run against the panel drawn at 225 %, and the second asks for 250 % again (#212's review).
pub(crate) fn choose_typography(s: &mut State, typography: Typography, tx: &mut Tx) {
    if typography == s.settings.typography {
        return;
    }
    #[cfg(feature = "testing")]
    let release = std::time::Instant::now();
    s.settings.typography = typography;
    library::save_settings(s);
    #[cfg(feature = "testing")]
    let saved = std::time::Instant::now();
    // The pages under it re-paginate: the scrubber goes, and a drag on it with no jump (#362).
    scrubber::hide(s);
    if let Some(book) = &mut s.book {
        book.set_typography(typography);
        #[cfg(feature = "testing")]
        book.mark_typography_steps([release, saved]);
    }
    tx.clear_text_selection();
    tx.instant();
}

/// Draws the screens in the theme they should show now, once a frame from `poll`: the reader's,
/// or the book's while it waits for the swap. The kit follows (built at the change, or here),
/// and so does the window's own chrome: the macOS window's appearance (the titlebar and its
/// traffic lights, `NSWindow.appearance`) and the iOS status bar's content, light under Night.
/// True when the view has to run again.
///
/// **The window's chrome has no headless reach on macOS:** Rune ignores `set_color_scheme`
/// headless and keeps it crate-private; a real window under Night (`screencapture -l`) is the
/// check. The iOS status bar's style is readable headless (`Runtime::system_chrome`,
/// `chrome_follows_theme`, `library_follows_theme`); what UIKit does with it is the host's (`ReaderViewController`),
/// a check in the simulator and on the device.
fn follow_theme(s: &mut State, tx: &mut Tx) -> bool {
    let drawn = s.book.as_ref().map_or(s.settings.theme, Book::shown_theme);
    let changed = drawn != s.drawn;
    if changed {
        s.drawn = drawn;
        s.kit = match s.next_kit.take() {
            Some((theme, kit)) if theme == drawn => kit,
            _ => theme::kit(drawn),
        };
    }
    if s.window_theme != Some(drawn) {
        s.window_theme = Some(drawn);
        let (scheme, status_bar) = if drawn.is_dark() {
            (ColorScheme::Dark, StatusBarStyle::Light)
        } else {
            (ColorScheme::Light, StatusBarStyle::Dark)
        };
        tx.set_color_scheme(scheme);
        tx.set_system_chrome(SystemChrome::new().status_bar_style(status_bar));
    }
    changed
}

/// Opens a book as the screen: a new `Book`, the ToC closed and a fresh
/// gesture arbiter, however the last book was left (#102: the press that opened it is never a
/// page gesture, and what shows never depends on the last book). `Err` is a book that can't be
/// reached at all: the book view shows the message and the way back.
fn open(s: &mut State, opening: Result<Opening, String>, tx: &mut Tx) {
    let Some(wake) = s.wake.clone() else {
        // Only before `setup`: a scene or an embed that never ran it.
        log::error!("a book was opened before the app's setup gave it a waker");
        debug_assert!(false, "open before setup");
        return;
    };
    s.book = Some(match opening {
        Ok(opening) => Book::open_held(
            opening,
            s.settings,
            s.services.neighbour_gate.clone(),
            holds(&s.services),
            wake,
        ),
        Err(message) => Book::failed(message, s.settings.theme),
    });
    s.toc_open = false;
    scrubber::hide(s);
    panel::close(s, tx);
    chat::end(s, tx);
    // The old book's page took its selection with it.
    s.selection_heard = false;
    // A press held across Close and the reopen would otherwise end on the new book's page as
    // the old arbiter's tap (`press_held_across_close_and_reopen_does_nothing`).
    s.gesture = Arbiter::default();
    tx.instant();
}

/// The tests' holds on a book's worker, from the services (none in the apps).
fn holds(services: &Services) -> book::Holds {
    book::Holds {
        opening: services.opening_hold.clone(),
        rasters: services.raster_hold.clone(),
        count: services.count_hold.clone(),
        count_between: services.count_between.clone(),
    }
}

/// A named state `--snap --scene <name>` renders: a change to the initial state.
type Scene = (&'static str, fn(&mut State));

/// The scenes `--snap --scene <name>` renders (#21: every screen registers one). The book
/// scene is the app as it opens, its chrome always shown (#198), and book-toc is it with the ToC
/// open; book-panel with the reading settings panel open (#203), and book-sepia and book-night
/// (and book-toc-… and book-panel-…) under those themes (in memory: nothing is saved);
/// book-scrubber (-sepia, -night) with the scrubber shown (#362), and book-scrubber-drag (the
/// same) with its thumb dragged to the middle: the preview bubble (#364). The library
/// scenes show the library in
/// `--data-dir` (a loose book given too isn't opened): library as it is, library-empty with its
/// list emptied (on screen only).
const SCENES: &[Scene] = &[
    ("book", |_| {}),
    ("book-toc", |s| s.toc_open = true),
    ("book-panel", |s| s.panel_open = true),
    ("book-sepia", |s| adopt_settings(s, theme_only(Theme::Sepia))),
    ("book-night", |s| adopt_settings(s, theme_only(Theme::Night))),
    // The ToC and the panel's glass in the other two themes (#324).
    ("book-toc-sepia", |s| {
        s.toc_open = true;
        adopt_settings(s, theme_only(Theme::Sepia));
    }),
    ("book-toc-night", |s| {
        s.toc_open = true;
        adopt_settings(s, theme_only(Theme::Night));
    }),
    ("book-panel-sepia", |s| {
        s.panel_open = true;
        adopt_settings(s, theme_only(Theme::Sepia));
    }),
    ("book-panel-night", |s| {
        s.panel_open = true;
        adopt_settings(s, theme_only(Theme::Night));
    }),
    // The scrubber shown over the page (#362), in each theme.
    ("book-scrubber", |s| s.scrubber.shown = true),
    ("book-scrubber-sepia", |s| {
        s.scrubber.shown = true;
        adopt_settings(s, theme_only(Theme::Sepia));
    }),
    ("book-scrubber-night", |s| {
        s.scrubber.shown = true;
        adopt_settings(s, theme_only(Theme::Night));
    }),
    // The same with the thumb dragged to the middle: the preview bubble (#364).
    ("book-scrubber-drag", |s| scrubber::drag_scene(s, 0.5)),
    ("book-scrubber-drag-sepia", |s| {
        scrubber::drag_scene(s, 0.5);
        adopt_settings(s, theme_only(Theme::Sepia));
    }),
    ("book-scrubber-drag-night", |s| {
        scrubber::drag_scene(s, 0.5);
        adopt_settings(s, theme_only(Theme::Night));
    }),
    ("library", library::show),
    ("library-edit", |s| {
        library::show(s);
        library::edit_scene(s, false);
    }),
    ("library-delete", |s| {
        library::show(s);
        library::edit_scene(s, true);
    }),
    // The Settings screen (#206): as it opens (a narrow window shows the list of sections, a wide
    // one the Reader theme), then each section open.
    ("settings", |s| settings_screen::scene(s, None)),
    ("settings-reader-theme", |s| {
        settings_screen::scene(s, Some(settings_screen::Section::ReaderTheme))
    }),
    ("settings-ai", |s| {
        settings_screen::scene(s, Some(settings_screen::Section::Ai))
    }),
    ("settings-acknowledgements", |s| {
        settings_screen::scene(s, Some(settings_screen::Section::Acknowledgements))
    }),
    // A library book with the reading settings panel open on its This book group (#249).
    ("library-book-panel", library::book_panel_scene),
    ("library-book-panel-night", |s| {
        library::book_panel_scene(s);
        adopt_settings(s, theme_only(Theme::Night));
    }),
    ("library-night", |s| {
        library::show(s);
        adopt_settings(s, theme_only(Theme::Night));
    }),
    ("library-empty", |s| {
        library::show(s);
        if let library::Shelf::Open { books, .. } = &mut s.shelf {
            books.clear();
        }
    }),
];

/// The default reading settings under `theme`: a scene's.
fn theme_only(theme: Theme) -> ReadingSettings {
    ReadingSettings {
        theme,
        ..ReadingSettings::default()
    }
}

/// The whole app over `services`, ready to `run()`, embed, or run headless. It opens on the
/// library, or on the loose book the services name.
pub fn app(services: Services) -> App<State> {
    let spec = AppSpec {
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Ook", (900.0, 1100.0), || State::new(Services::library(None)), view)
    };
    // Rune `6069225` takes a finger away while the edit menu is up, and tells no element of its
    // lift; this hook still hears it, unhandled (`Input::Lift`, #417). Drop the hook, `Input::Lift`
    // and `Verdict::SelectWord` once Rune keeps that finger.
    let lifted: Rc<Cell<Option<[f32; 2]>>> = Rc::default();
    let heard = lifted.clone();
    App::new(spec)
        .on_window_pointer(move |ev| {
            if ev.kind() == rune::WindowPointerKind::Up && !ev.is_handled() {
                heard.set(Some(ev.pos()));
            }
        })
        // A press inside selected text drags a copy of it out by default (since Rune's
        // `2026-12-19-selectable-text-copy-drag`), so a drag there no longer selects anew. Rune has
        // only this switch, set once for the window, so on the Mac Ook's fields (the chat's, the
        // settings') lose it both ways: their text doesn't drag out, and text from another app
        // can't be dropped in.
        .text_drag_and_drop(false)
        .on_memory_warning(on_memory_warning)
        .on_visibility(on_visibility)
        .init(move || State {
            lifted,
            ..State::new(services)
        })
        // `--snap --settle` waits for the layout worker and the covers' decodes before capturing.
        .settle_ready(std::time::Duration::from_secs(10), |s: &State| {
            !s.book().is_some_and(Book::busy) && !s.shelf.decoding() && !s.keys.busy()
        })
}

/// The window went off screen or came back. On iOS that's leaving the app (Home, another app, the
/// lock), which stops a reading (slice 16, decision 6); the Mac's goes on with its window
/// minimised or covered.
///
/// Rune calls this inside `DidEnterBackground`, before the app is suspended. Not
/// `on_window_focus` or `App::on_focus`: those hear resign-active, which Control Center and a
/// banner send too (the reading goes on under them), and `El::on_window_focus` waits for the next
/// frame, which comes only on return.
///
/// Headless tests call it through `Runtime::set_live_visible`; that iOS sends it on the phone is
/// by hand (#391, iPhone step 6).
fn on_visibility(s: &mut State, visible: bool, tx: &mut Tx) {
    if !visible && s.services.ios {
        speak::stop(s);
    }
    tx.live_only();
}

/// Keeps the waker for the books opened later, and opens the loose book, if there's one, with
/// its layout worker, which wakes the app whenever it has pages.
fn setup(s: &mut State, wake: Waker) {
    #[cfg(feature = "testing")]
    let wake = s.wakes.wrap(wake);
    if let Some(opening) = s.launch.take() {
        s.book = Some(Book::open_held(
            opening,
            s.settings,
            s.services.neighbour_gate.clone(),
            holds(&s.services),
            wake.clone(),
        ));
    }
    s.keys.set_waker(wake.clone());
    s.chat.set_waker(wake.clone());
    s.wake = Some(wake);
}

/// What a memory warning runs (`RuneView` calls it on iOS, after trimming Rune's own caches;
/// nothing calls it elsewhere): the book view gives back its caches without changing what's on
/// screen. The mounted pages keep their rasters and nothing is laid out or drawn again. The
/// library drops its decoded covers but those on its screen, which with a book open is all of
/// them (#102); they're decoded again when the library shows. Returns whether the view should run
/// again: when the library shows and art was dropped, since the elements it built still
/// hold the dropped `Pixels` until it does (#126's review). Rune's retained tree is crate-private,
/// so no headless test sees that hold; the bytes freed are `covers::tests`' business. And when a
/// book's count was under way (#361): it stops, and the frame this asks for arms its restart.
pub fn on_memory_warning(s: &mut State, _tx: &mut Tx) -> bool {
    let mut recount = false;
    if let Some(book) = &mut s.book {
        book.trim_memory();
        // A count under way stops and starts again after its quiet second (#361): true asks for a
        // frame, whose poll arms that wait.
        recount = book.count_trimmed();
    }
    s.shelf.trim_covers() && s.book.is_none() || recount
}

/// The wake for the end of a resize's debounce.
const RESIZE_SETTLED: WakeKey = WakeKey::new(1);

/// The wake for the time a loading book has to open before "Opening…" shows (#130).
const OPENING_SLOW: WakeKey = WakeKey::new(3);

/// The wake for the start of the book's count (#360): a second after the page on screen is drawn
/// under a new layout key.
const COUNT_DUE: WakeKey = WakeKey::new(5);

/// How the ToC's numbers arrive (#374 §3, #377): when they appear with the ToC open, and the
/// count's landing is all this frame's poll brought, every cell fades in together on its own timed
/// opacity ([`TOC_NUMBER_FADE`]), and nothing else in the commit moves: the folio taking its total
/// in the same frame lands at once. When the poll brought anything else (a cached count coming
/// back with the relaid-out page's chapter, #376), or under Reduce Motion, they appear at once.
/// When they go (a new layout key) it's at once, never a fade out. A ToC opened over a counted
/// book has them in its first frame (a cell mounted at its opacity doesn't fade). Last in the
/// poll: `others` is whether anything before it changed the view besides the count.
///
/// A poll's commit has no input, and Rune lands every change of such an "unprompted" commit at
/// once, an element's `opacity_motion` included (Rune `6069225`: `runtime/frame/step.rs` sets
/// `Tx::unprompted` unless the commit asked for motion, and `runtime/commit/apply.rs` makes it
/// snap). So the commit asks for motion (`animated`) and gives its layout no curve
/// (`motion_curve(INSTANT)`): the cells' opacity runs on their own curve, and no layout springs
/// (`animated` alone sprang the folio). Asking for motion also stops the commit landing its mounts
/// and unmounts at once (`commit/apply.rs`: `cut = instant || tx.unprompted`), so a page mounted in
/// the same commit would fade in: hence only when nothing else came. Drop all of this once Rune
/// runs `opacity_motion` in an unprompted commit (anomalyco/rune#10810).
fn follow_toc_numbers(s: &mut State, others: bool, tx: &mut rune::Tx) -> bool {
    let shown = s.book.as_ref().is_some_and(Book::toc_numbers_shown);
    // With the ToC closed nothing of it is drawn, and its commit stays as the rest of the poll
    // made it: a closed-ToC landing stays unprompted, so it can't un-land a mount in it.
    if shown == std::mem::replace(&mut s.toc_numbers, shown) || !s.toc_open {
        return false;
    }
    if shown && !others && !s.reduced_motion.get() {
        tx.animated();
        tx.motion_curve(Anim::INSTANT);
    } else {
        tx.instant();
    }
    true
}

fn poll(s: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    // Once, in the first frame, before its layout: the library's heading is in Literata from its
    // first draw (`cold_launch_draws_the_heading_in_literata_from_frame_zero`).
    if !s.faces {
        s.faces = true;
        pills::register_heading_faces(tx);
    }
    // **No headless test can observe this.** A test could set `frame_autosave`, but there is no
    // NSWindow, so `remember_frame` never returns true there, and `rune-mac` has no seam to see
    // the call or its result (and #102 keeps headless tests off AppKit). Covered by hand: #105's
    // relaunch check (`defaults read com.dimaportenko.ook "NSWindow Frame ook-main"` before and
    // after) and #112's walk (step 23: a real title-bar drag, quit, relaunch).
    // The window doesn't exist during `setup`, so ask every poll until AppKit has one.
    #[cfg(target_os = "macos")]
    if !s.framed
        && let Some(name) = s.services.frame_autosave
    {
        s.framed = rune_mac::remember_frame(name);
    }
    let mut changed = s.book.as_mut().is_some_and(|book| {
        book.settle_resize(clock);
        book.poll()
    });
    // Whether this poll changed the view with more than the count's landing (#377).
    let mut others = s.book.as_ref().is_some_and(Book::took_in);
    if let Some(book) = s.book.as_mut() {
        match book.watch_opening(clock) {
            OpeningWatch::Nothing => {}
            OpeningWatch::Arm(due) => tx.wake_at_key(OPENING_SLOW, due),
            OpeningWatch::Show => {
                changed = true;
                others = true;
                // The screen is no longer blank; a screen reader can't see that.
                tx.announce("Opening…", LiveRegion::Polite);
            }
            OpeningWatch::Cancel => tx.cancel_wake(OPENING_SLOW),
        }
        // After the book's poll, which took in the raster that draws the page on screen. The
        // counter runs on its own thread: nothing is drawn until its count lands (one wake, one
        // view run, in `Book::poll`).
        match book.watch_count(clock) {
            CountWatch::Nothing => {}
            CountWatch::Arm(due) => tx.wake_at_key(COUNT_DUE, due),
            CountWatch::Cancel => tx.cancel_wake(COUNT_DUE),
        }
    }
    // The lift of a tap that closed the edit menu, which no handler hears (#417).
    if let Some(at) = s.lifted.take() {
        step(s, Input::Lift { at }, tx);
    }
    // Surfaces are exclusive (#318 §7): the ToC, Aa or Ask AI opening hides the scrubber (#362).
    // Before the held turn's tick, which a surface open drops either way.
    let others = (surface_open(s) && scrubber::hide(s)) || others;
    // Before the strip follows: a held turn that fires here slides in this frame.
    let others = follow_held(s, tx) || others;
    let others = follow_strip(s, tx) || others;
    // Before this frame's turn can set it: what the keyboard focus did since the last.
    let others = follow_read_on(s, tx) || others;
    // After the strip took in a turn that waited for its chapter.
    announce_turn(s, tx);
    // After the book's poll, which took in the raster that swaps the theme, if it came.
    let others = follow_theme(s, tx) || others;
    // Rune polls once a frame, after the frame's whole action queue and before the view commits,
    // so these see the frame's turns and ToC jumps as well as a landing that waited for its
    // chapter. A handler that drops the book in the same frame (Close) saves for itself.
    library::save_position(s);
    // The library worker's imports go on whichever screen shows.
    let others = library::poll(s) || others;
    // A keychain answer for Settings › AI, on whichever screen shows.
    let others = ai_settings::poll(s, tx) || others;
    // The prompt template's save once typing stops (#248).
    let others = prompt_template::poll(s, clock, tx) || others;
    // A streaming chat reply's pieces, at most every 1/30 s (#266).
    let others = chat::poll(s, clock, tx) || others;
    // Speak's events, and its audio session let go once a reading ends: the popup's Stop turns to
    // Play then (#407).
    let others = speak::poll(s) || others;
    // A click or a tap that opens a surface clears the selection, and the popup goes with it. Ask
    // AI's button, the keys and VoiceOver leave the selection, so the popup goes here (#407);
    // the view runs for the surface anyway.
    if surface_open(s) || s.scrubber.shown {
        speak::dismiss(s);
    }
    // Last: it asks for motion only when nothing above changed the view.
    let changed = follow_toc_numbers(s, others, tx) || others || changed;
    chat::refocus_after_press(s, tx);
    panel::reveal_above_keyboard(s, tx);
    focus_follows(s, tx);
    changed
}

/// Slides the strip after this frame's turns and the book's landings, or lands it (see
/// [`strip::Strip::follow`]). True when the view has to run again.
fn follow_strip(s: &mut State, tx: &mut Tx) -> bool {
    let scale = tx.scale();
    let (spot, size, landed_turn) = match &mut s.book {
        Some(book) => {
            let spot = book.spot();
            let width = spot.and_then(|at| book.page(at)).map(|page| page.width);
            (spot, width.map(|w| (w, scale)), book.take_landed_turn())
        }
        None => (None, None, false),
    };
    let reduced = s.reduced_motion.get();
    let moved = s.strip.follow(spot, size, landed_turn, reduced, tx);
    if moved {
        // The pages move in the strip element at once; only the strip's offset springs.
        tx.instant();
    }
    moved
}

/// How far the top of the folio sits above the page's bottom edge (the safe area's), inside the
/// page gutter.
pub(crate) const LABEL_RISE: f32 = 20.0;

/// Page turns from the keyboard: →, Space and PageDown forward; ←, Shift+Space and PageUp back.
/// The window gets them when nothing has focus, and the page previews them before its caret
/// (`caret_browsing`) can take them once Tab or VoiceOver has focused it (a press never does,
/// #84). Shift with an arrow or a Page key is left to the selection, which extends with it,
/// whether or not the page is focused. While the ToC is open they're the list's (#58): the
/// arbiter turns nothing. While the chat panel is open they're the panel's: the window takes none. On the library they're not page input (ADR-0005 rule 6 is the book
/// screen's): they go on to whatever has focus, and open, turn and swallow nothing.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.book.is_none() {
        return if s.settings_screen.is_some() {
            settings_screen::on_key(s, ev, tx)
        } else {
            library::on_key(s, ev)
        };
    }
    // The chat panel holds the keyboard (ADR-0005's #267 addendum): its keys aren't the page's.
    // With the focus on its messages' list, Space and Page Down are the list's to scroll, which
    // they can't be if the window takes them as turn keys on their way up (#282's review round 2).
    if s.chat.is_open() {
        return false;
    }
    // ⌥⌘G opens the scrubber with the focus on it (#359 decision 2, #363), from anywhere on the
    // book screen but a surface: the chat (above) and the ToC and Aa (their key layers) hold the
    // keys, and a text field's in them. ⌘G is left alone.
    if scrubber::is_go_to_page(ev) {
        scrubber::open_focused(s, tx);
        return true;
    }
    // Escape hides the scrubber (#362), and from its thumb focuses the folio (#363); mid-drag it's
    // the pointer's, which puts the thumb back.
    if ev.key == Key::Escape && scrubber::escape(s, tx) {
        return true;
    }
    let Some(delta) = turn_delta(ev) else { return false };
    // A turn key turns, and the scrubber is gone in the turn's first frame (#359 §4): it's no
    // surface to the turn, unless it has the focus (above).
    if scrubber::hide(s) {
        tx.instant();
    }
    step(s, Input::TurnKey(delta), tx);
    true
}

/// The page turn a key asks for, if it's a page-turn key: a page forward or back.
fn turn_delta(ev: &KeyEvent) -> Option<isize> {
    let m = &ev.mods;
    let plain = !(m.shift || m.cmd || m.alt || m.ctrl);
    let delta = match &ev.key {
        Key::Right | Key::PageDown if plain => 1,
        Key::Left | Key::PageUp if plain => -1,
        Key::Text(t) if t == " " && !(m.cmd || m.alt || m.ctrl) => {
            if m.shift {
                -1
            } else {
                1
            }
        }
        _ => return None,
    };
    Some(delta)
}

/// What the page looks like to the gesture arbiter now, but for what only an input's `Tx` can
/// read: `selection`, `strip_offset`, `now` and `double_press` are left unset (false, 0) here,
/// and [`step`] reads them. A window report ([`window_at`]) needs none of them.
fn scene(s: &State) -> gesture::Scene {
    let (at_start, at_end) = s.book.as_ref().map_or((false, false), Book::ends);
    gesture::Scene {
        page: s.page_rect,
        selection: false,
        menu: s.edit_menu.get(),
        // While the ToC is open its list's key layer hears the turn keys before the page and the
        // window do (`toc_key`), so for the ToC this is a backstop no headless test reaches; the
        // reading settings panel's key layer does the same (`panel::panel_key`). But with the
        // panel's Theme listbox open, the listbox (a modal of its own, outside the panel's layer)
        // passes →, ←, PageDown and PageUp on to the window: this is what keeps them from turning
        // then (`turn_keys_do_nothing_while_the_panel_is_open`, #211's review).
        // The scrubber is a surface too while it's shown (#362): its own presses and its scrim's
        // never reach the page, and it drops a held edge tap. A turn key hides it first (`on_key`).
        surface_holds_keys: surface_open(s) || s.scrubber.shown,
        folio: s.folio_rect,
        strip_offset: 0.0,
        now: 0.0,
        double_press: 0.0,
        at_start,
        at_end,
    }
}

/// The wake for an edge tap's held turn (#217): the end of Rune's double-press window.
const HELD_TAP: WakeKey = WakeKey::new(4);

/// Hands the gesture arbiter one input, does what it says, and returns what it said: for an input
/// that fired a held turn first ([`Verdict::Fire`]), that, so no caller takes the handler for one
/// that changed nothing (`live_only`), which would keep the turn's view from running.
fn step(s: &mut State, input: Input, tx: &mut Tx) -> Verdict {
    arbitrate(s, input, false, tx)
}

/// [`step`], after a held turn fired for this input (`fired`) or not.
fn arbitrate(s: &mut State, input: Input, fired: bool, tx: &mut Tx) -> Verdict {
    // Rune clears the selection on a mouse press and starts a new one there (a word, on a double
    // click; whatever a move batched into the frame drags out) before the page's press observer
    // runs, so for a mouse's `Down` the selection is the one the page last heard of
    // (`selection_heard`), never Rune's. A finger's press clears nothing until it lifts.
    let mouse_down = matches!(
        input,
        Input::Down {
            pointer: Pointer::Mouse,
            ..
        }
    );
    let scene = gesture::Scene {
        // Read at `Down` for rule 4 (a), every tap's (#217) and the link row's (#181), and rule
        // 5's veto (#137). After a long press Rune's menu and handles take the next press
        // themselves, but with no menu up (a selection made by caret browsing, #23, or one left
        // after the menu went) Rune hands the finger to the strip and this is the only veto:
        // `selection_without_menu_vetoes_swipe`.
        selection: if mouse_down {
            s.selection_heard
        } else {
            tx.text_selection().is_some()
        },
        strip_offset: s.strip.offset(tx.clock()),
        // The frame's clock, not Rune's own when it dispatched the press (`now_clock`, the wall
        // clock on a host): they differ by up to a frame, so within about a frame of the window's
        // end the arbiter and Rune can count a press differently (#226's review; by hand).
        now: tx.clock(),
        // Rune's double-press interval, the one its selectable text counts a double press by
        // (#217): the system's on macOS (`NSEvent.doubleClickInterval`), 0.5 s on iOS and
        // headless (`Tx::double_click_interval`, anomalyco/rune#6859).
        double_press: tx.double_click_interval(),
        ..scene(s)
    };
    let verdict = s.gesture.step(input, &scene);
    match verdict {
        Verdict::Nothing => {}
        // An assistive turn moves the focus to the new page too (#220), once it lands.
        Verdict::Turn(delta) => turn(s, delta, matches!(input, Input::A11yTurn(_)), tx),
        // A tap with text selected (rule 4 (a)): it clears it and does nothing else.
        Verdict::ClearSelection => tx.clear_text_selection(),
        // The word a double tap is on, when Rune didn't count its first tap (#417).
        Verdict::SelectWord([x, y]) => {
            let [left, top, ..] = s.page_rect;
            if let Some(book) = &s.book
                && let Some(spot) = book.spot()
                && let Some((k, word)) = book.word_at([x - left, y - top])
            {
                tx.select_text(format!("text-{}-{k}", page_id(spot, spot)), word);
            }
        }
        // An edge tap's turn waits for Rune's double-press window (#217): a wake, never a frame.
        Verdict::WakeAt(due) => {
            tx.wake_at_key(HELD_TAP, due);
            s.held_wake = true;
        }
        // The held turn goes first; then this input means what it means after it.
        Verdict::Fire { turn: pages, land } => {
            if land {
                s.strip.land_next();
            }
            turn(s, pages, false, tx);
            arbitrate(s, input, true, tx);
        }
        // A link VoiceOver followed is announced and focused where it lands, as an assistive turn
        // is (#230's review).
        Verdict::FollowLink(at) => follow_link(s, at, matches!(input, Input::Activate { .. }), tx),
        Verdict::Declined => {}
        // A finger drags the strip: only its live offset moves, so the view doesn't run again,
        // unless the drag fired a held turn, whose pages move.
        Verdict::Strip { offset } => {
            s.strip.drag_to(offset);
            if !fired {
                tx.live_only();
            }
        }
        Verdict::Settle { turn: pages, velocity } => {
            let moved = s.strip.release(velocity, s.reduced_motion.get(), tx);
            if pages != 0 {
                // The turn rebases the released spring in this frame's `poll`, at its speed.
                turn(s, pages, false, tx);
            } else if moved {
                tx.instant();
            } else {
                tx.live_only();
            }
        }
    }
    verdict
}

/// Cancels the held tap's wake once no turn is held (it fired, or a double tap, a surface or Close
/// dropped it), so nothing wakes the view for it. From `poll`, which runs in every frame with input
/// after its handlers.
fn unwake_held(s: &mut State, tx: &mut Tx) {
    if s.held_wake && !s.gesture.holding() {
        tx.cancel_wake(HELD_TAP);
        s.held_wake = false;
    }
}

/// Once a poll while a turn is held (#217): the wake at its deadline fires it, and a surface
/// opened over the page since drops it. Nothing draws meanwhile: the view polls only for input
/// and for the wake. True when it turned: the view runs again, for the page on screen.
fn follow_held(s: &mut State, tx: &mut Tx) -> bool {
    let turned = s.gesture.holding() && matches!(step(s, Input::Tick { t: tx.clock() }, tx), Verdict::Turn(_));
    unwake_held(s, tx);
    turned
}

/// The page strip's drag (#137): Rune gives it a finger that leaves the touch slop mostly
/// sideways, even one that went down on the page's text (`claims_drag_axis`). Its moves, its
/// release and its cancel go to the arbiter; the sequence's start is the window's press
/// (`on_pointer_down`), so its `Down` (at the press point, a frame or more late) is nothing new.
fn on_strip_drag(s: &mut State, d: &mut rune::Drag, tx: &mut Tx) {
    let at = d.window_point();
    // The event's own time (Rune's `Drag::time`): a finger's on its touch clock, a mouse's on the
    // window clock. Moves that piled up between frames keep their spacing for the release's
    // velocity (#137); only differences within the one sequence are read.
    let t = d.time();
    let input = match d.phase {
        rune::Phase::Down => {
            tx.live_only();
            return;
        }
        rune::Phase::Move => Input::Drag { at, t },
        rune::Phase::Up if d.cancelled() => Input::Cancel,
        rune::Phase::Up => Input::Up { at, t: Some(t) },
    };
    step(s, input, tx);
}

/// The selection on the page changed (Rune hears it once a frame, after that frame's presses): what
/// a mouse's `Down` reads, as its press has cleared Rune's own by then (see [`step`]).
fn on_selection_change(s: &mut State, change: &rune::SelectionChange, tx: &mut Tx) {
    s.selection_heard = change.selection().is_some();
    // A passage being read stops when its selection goes or changes (slice 16, decision 4), and the
    // popup goes (#407). Picking Speak keeps the selection, so its own reading goes on.
    // The popup's view reads the selection's boxes, so Rune runs it again as they change: nothing to
    // ask for here.
    speak::dismiss(s);
    tx.live_only();
}

/// Rune counted a click or tap on link region `id` of the page at `spot` (#181): the sequence's
/// release; or VoiceOver activated the link (#218). Only the primary button follows a link, as
/// only it turns a page: Rune calls this for a middle click too (and gives an assistive
/// activation the primary button).
///
/// What pressed it: a click or a tap has a point (`Tx::press_point`, in `on_link` since
/// anomalyco/rune#6859), so it's a tap ([`Input::Link`]); a press with none came from no pointer:
/// assistive technology ([`Input::Activate`], not a tap), as [`image_link_pressed`] reads it.
fn on_link(s: &mut State, spot: Spot, block: usize, id: &str, tx: &mut Tx) {
    if tx.button() != PointerButton::Primary {
        return;
    }
    let Ok(region) = id.parse::<usize>() else { return };
    let region = LinkAt {
        spot,
        region,
        element: Element::Text { spot, block },
    };
    let input = match tx.press_point() {
        Some(_) => Input::Link { region },
        None => Input::Activate { region },
    };
    step(s, input, tx);
}

/// Rune ran the press on the image link over link region `region` of the page at `spot` (#184):
/// a click or tap's release, at its point, as the link row hears it ([`Input::Link`]); or, with
/// no point, VoiceOver's activation of it (#218, [`Input::Activate`]).
fn image_link_pressed(s: &mut State, spot: Spot, region: usize, tx: &mut Tx) {
    let region = LinkAt {
        spot,
        region,
        element: Element::Image { spot, region },
    };
    let input = match tx.press_point() {
        Some(_) => Input::Link { region },
        None => Input::Activate { region },
    };
    step(s, input, tx);
}

/// Follows a link (#181): a place in the book is a jump, as a ToC entry's; anything else goes to
/// the platform, which opens `http`, `https` and `mailto` (Safari, Mail) and refuses the rest.
/// A jump VoiceOver asked for (`assistive`, #218) is announced once it lands and takes the focus
/// there, as an assistive turn does ([`announce_turn`]): to the text it landed on (a footnote's),
/// so the reader hears where the link went (spec story 22, footnotes by ear).
fn follow_link(s: &mut State, at: LinkAt, assistive: bool, tx: &mut Tx) {
    let Some(book) = &mut s.book else { return };
    let from = book.spot();
    match book.follow_link(at.spot, at.region) {
        Followed::Jumped => {
            s.gesture.page_moved();
            if assistive && let Some(from) = from {
                let turned = s.turned.get_or_insert(Turned {
                    from,
                    assistive: false,
                    jumped: false,
                });
                (turned.assistive, turned.jumped) = (true, true);
            }
            tx.instant();
        }
        Followed::Open(href) => {
            if let Err(e) = tx.open_url(&href) {
                log::warn!("link {href:?} not opened: {e}");
            }
        }
        Followed::Nothing => {}
    }
}

/// A pointer went down anywhere in the window, starting a sequence (Rune ignores a button or
/// finger that joins one under way). A press on a surface starts one too, but the arbiter never
/// hears its release. Any other button's release never reaches the page's press, and its press is
/// no sequence: a right-click opens Rune's selection menu (`Input::OtherButton`).
fn on_pointer_down(s: &mut State, button: PointerButton, p: rune::PointerEvent, tx: &mut Tx) {
    if button != PointerButton::Primary {
        step(s, Input::OtherButton, tx);
        return;
    }
    let pointer = if p.touch() { Pointer::Touch } else { Pointer::Mouse };
    let at = [p.window_x, p.window_y];
    step(s, Input::Down { at, pointer }, tx);
    s.edit_menu.set(false);
}

/// The pointer moved over the window (the arbiter ignores a move with no sequence under way).
fn on_pointer_move(s: &mut State, p: rune::PointerEvent, tx: &mut Tx) {
    let at = [p.window_x, p.window_y];
    // A move that asks for nothing doesn't run the view again: every move of the mouse lands here.
    if step(s, Input::Move { at }, tx) == Verdict::Nothing {
        tx.live_only();
    }
}

/// Rune counted a press on the page: it runs on the release over the page, at the release point.
/// A keyboard or assistive-technology press has no point and isn't a tap. Rune gives a press no
/// event time, and a tap needs none.
fn on_page_press(s: &mut State, tx: &mut Tx) {
    if let Some(p) = tx.press_point() {
        let at = [p.window_x, p.window_y];
        step(s, Input::Up { at, t: None }, tx);
    }
}

/// The window's content is now at `origin` on screen (its top-left, in global points), as the
/// stage's `on_screen_layout` reports it: the arbiter's `WindowAt`, which cancels a sequence the
/// window moved during (#78).
///
/// **Ordering risk** (from #78/PR #81, still open): the report arrives as an `on_screen_layout`
/// action in the same frame queue as the page's press. Rune moves the latest screen-layout report
/// to the end of that queue (at `2e4cf2c`), so a release queued before the final move report
/// (winit's last `Moved` batched after the mouse-up, or AppKit reporting the move only when its
/// drag loop ends) is arbitrated before the move arrives, and the click goes through. A real
/// window moved from code can't reproduce that; a by-hand trackpad drag is the check. Closing it
/// needs the window's position at the release from Rune: the upstream issue drafted in PR #100
/// (not yet posted) asks for the window's screen origin on the press's event. Once Rune gives it,
/// `Up` carries the origin at the release and this report-ordering race goes.
fn window_at(s: &mut State, origin: [f32; 2]) {
    let scene = scene(s);
    let verdict = s.gesture.step(Input::WindowAt(origin), &scene);
    debug_assert_eq!(verdict, Verdict::Nothing, "a window report asks for nothing");
}

/// A page turn. It's accepted at once: the reading position commits (and saves, in this frame's
/// `poll`), and the pages remount around the new one at once. Then the strip slides it in
/// (`follow_strip`, #135). Whatever asked for it (a tap, a key, the wheel, a swipe, VoiceOver),
/// it clears the selection first (#217, decision 3 on #216): a selection stays on the page in
/// front of the reader, never on one that slid away. Once it lands (at once, or when its chapter
/// is laid out) [`announce_turn`] says where the reader is; an `assistive` one (#220) also moves
/// the focus there.
fn turn(s: &mut State, delta: isize, assistive: bool, tx: &mut Tx) {
    let Some(book) = &mut s.book else { return };
    let from = book.spot();
    let moved = book.turn(delta);
    if let Some(from) = from
        && (moved || book.awaits_landing())
    {
        let turned = s.turned.get_or_insert(Turned {
            from,
            assistive,
            jumped: false,
        });
        turned.assistive |= assistive;
    }
    if moved {
        tx.clear_text_selection();
        s.strip.turned(delta);
        tx.instant();
    }
}

/// Turns since the page on screen was last announced (#220), and jumps VoiceOver followed (#218):
/// the page they left, whether any was assistive (a VoiceOver action, a turn button, a link), and
/// whether VoiceOver followed a link among them.
#[derive(Clone, Copy, Debug)]
struct Turned {
    from: Spot,
    assistive: bool,
    jumped: bool,
}

/// Once this frame's turns have landed (a turn into a chapter not laid out yet lands later), says
/// where the reader is (#220, decision 6 on #216): "Page n of m", or with the chapter's label
/// first when the turns crossed into another chapter, as page numbers restart in each. Politely:
/// it waits for what the screen reader is saying. After an assistive turn, or a link VoiceOver
/// followed into the book (#218), the page on screen's document takes the keyboard focus and the
/// text it landed on the screen reader's ([`read_on`]: the first layer after a turn),
/// so VoiceOver reads on from the new page and not from the one that slid away (now hidden from
/// it); a turn by key, tap or wheel moves focus only as [`focus_follows`] does. Not while a
/// surface is open (the ToC, the panel: it holds the keys, ADR-0005 rule 6): an assistive turn
/// into a chapter not laid out yet that lands after the ToC opened leaves the focus in the ToC
/// (#229's review). Turns that came back to the page they left (into a chapter not laid out yet,
/// and back by key before it landed) say nothing: nothing moved. With the book closed (Close)
/// there's nothing left to say.
fn announce_turn(s: &mut State, tx: &mut Tx) {
    let Some(turned) = s.turned else { return };
    let Some(book) = &s.book else {
        s.turned = None;
        return;
    };
    if book.awaits_landing() {
        return;
    }
    s.turned = None;
    let Some(spot) = book.spot() else { return };
    // Turns that came back to the page they left say nothing and move nothing. A link VoiceOver
    // followed to a note on the same page says nothing either (the page didn't change), but the
    // screen reader still goes to the note (#230's review round 2).
    let moved = spot != turned.from;
    if !moved && !turned.jumped {
        return;
    }
    if moved {
        let page = page_words(spot.page, book.pages().len(), book.book_page());
        let words = match book.chapter_label() {
            Some(chapter) if spot.spine_index != turned.from.spine_index => format!("{chapter}, page {page}"),
            _ => format!("Page {page}"),
        };
        tx.announce(words, LiveRegion::Polite);
    }
    if turned.assistive && !surface_open(s) {
        tx.focus(page_key(spot, spot), false);
        // Focus entering the page puts Rune's caret-browsing caret at its start, which blinks at
        // 2 Hz in a focused window for as long as it's there (#84). A turn that lands at once
        // clears the selection in the same frame (`turn`), which takes that caret too; one that
        // waited for its chapter, or a jump, didn't, and kept the app drawing at rest (#230's
        // review: `not_animating_after_assistive_landing`).
        tx.clear_text_selection();
        s.read_on = Some(spot);
    }
}

/// Whether a surface over the page holds the keys: the ToC, the reading settings panel or the chat
/// panel.
fn surface_open(s: &State) -> bool {
    s.toc_open || s.panel_open || s.chat.is_open()
}

/// Lets go of [`State::read_on`] once its page no longer holds the keyboard focus (the reader
/// tabbed away, the ToC took it, a turn moved it on with `focus_follows`), or is no longer the
/// page on screen: the mark pins the native accessibility focus, which otherwise follows the
/// keyboard's. (The view marks only the page on screen, and none under a surface.) Page keys
/// repeat across chapters (each chapter's first page is `page-0`), so the key alone doesn't say
/// it's the same page: a jump to another chapter and back (a link VoiceOver followed, #218, and
/// the way back) would find the focus on that chapter's `page-0` again and pin the screen
/// reader's focus there, though the last move wasn't assistive (#229's re-review). True when it
/// let go: the view has to run again to drop the mark (since Rune `c329937` a `tx.instant()` from
/// `poll` alone no longer runs it, #265).
fn follow_read_on(s: &mut State, tx: &mut Tx) -> bool {
    let Some(at) = s.read_on else { return false };
    let here = s.book.as_ref().and_then(Book::spot);
    if tx.focused() != Some(page_key(at, at).as_str()) || here != Some(at) {
        s.read_on = None;
        return true;
    }
    false
}

/// A "Next page" (1) or "Previous page" (-1) from VoiceOver (#220): a page's action or a turn
/// button's press, as the arbiter's [`Input::A11yTurn`].
fn assistive_turn(s: &mut State, delta: isize, tx: &mut Tx) {
    step(s, Input::A11yTurn(delta), tx);
}

/// A wheel or trackpad delta over the page strip (macOS): the arbiter's row 6. Returns whether the
/// page takes it: a phased horizontal swipe (its coast too, so the coast stays ours) and a
/// sideways wheel do; a vertical one doesn't, and neither does a touch screen's two-finger pan
/// (`touch`: the finger swipe is the strip's `on_drag`, #137).
///
/// **No headless test reaches AppKit's own phase and momentum sequence**: tests send synthetic
/// events through `Runtime::wheel_event` that follow Rune's contract (`Began`, `Moved`, `Ended`
/// with `cancelled` when the system took the gesture, then `momentum` events; a mouse wheel's
/// `Moved` alone). What AppKit really sends is the walk's trackpad step (#140).
fn on_wheel(s: &mut State, ev: WheelEvent, tx: &mut Tx) -> bool {
    if ev.touch {
        return false;
    }
    let verdict = step(s, wheel_input(&ev, tx), tx);
    // An event that asks for nothing doesn't run the view.
    if matches!(verdict, Verdict::Nothing | Verdict::Declined) {
        tx.live_only();
    }
    verdict != Verdict::Declined
}

/// A wheel a surface over the page took (the scrubber's scrim, #362), told to the arbiter, which
/// answers nothing under a surface but keeps the roll it was part of (rule 6).
pub(crate) fn wheel_under_surface(s: &mut State, ev: &WheelEvent, tx: &mut Tx) {
    if !ev.touch {
        step(s, wheel_input(ev, tx), tx);
    }
}

/// The arbiter's input for a wheel event.
fn wheel_input(ev: &WheelEvent, tx: &Tx) -> Input {
    let phase = match ev.phase {
        GesturePhase::Began => Phase::Began,
        GesturePhase::Moved => Phase::Moved,
        GesturePhase::Ended if ev.cancelled => Phase::Cancelled,
        GesturePhase::Ended => Phase::Ended,
    };
    Input::Wheel {
        dx: ev.dx,
        dy: ev.dy,
        phase,
        momentum: ev.momentum,
        // The event's own time on the window clock: Rune stamps every event it dispatches that
        // came without one, so the clock here is a backstop no event reaches.
        t: ev.time.unwrap_or_else(|| tx.clock()),
    }
}

/// If a page holds focus and isn't the page on screen any more, the page on screen takes it
/// (#86): only that page is focusable, and a turn across a chapter boundary renames the page
/// that held focus, which leaves nothing focused. Keys and VoiceOver stay on the page the reader
/// sees.
///
/// A move into another chapter takes it too, though the keys are the same (#231; ADR-0005's
/// addendum has why): asked for in the frame of the move, before Rune's rescue at commit.
fn focus_follows(s: &mut State, tx: &mut Tx) {
    let current = s.book.as_ref().and_then(Book::spot);
    let chapter = current.map(|c| c.spine_index);
    let before = s.seen_chapter;
    s.seen_chapter = chapter;
    let changed = before != chapter;
    // Most polls have nothing focused: check that before building the page's key.
    if !tx.focused().is_some_and(is_page_key) {
        return;
    }
    let Some(current) = current else { return };
    let here = page_key(current, current);
    if changed || tx.focused() != Some(here.as_str()) {
        let ring = tx.focus_visible();
        tx.focus(here, ring);
    }
}

/// The book view: the paper fills the whole view, and the chrome and the page sit inside the safe
/// area (#63), clear of the status bar, the Dynamic Island or notch, the home indicator and, in
/// landscape, the sensor housing. On macOS the insets are 0. The chrome is a row at the top of the
/// safe area, below [`top_band`] (the macOS titlebar band or full-screen menu bar), and the page
/// fills the rest, below it (#198): nothing of the page is drawn under the chrome, and the chrome
/// comes before the page in the accessibility order. With no book open the screen is the library.
fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Every screen's colours come from Increase Contrast's role table while it's on (#327).
    theme::set_increased_contrast(cx.system_increased_contrast());
    // No focus ring on iOS; on the Mac, the accent's, once the keys move focus (#351).
    theme::set_focus_rings(s.services.ios);
    theme::default_focus_ring(cx, s.drawn);
    // `poll` runs before the view, so a change of the setting reaches the strip a frame late:
    // the turn of that frame slides (or lands) as the old setting said. Rune's own reader is
    // `Cx`'s; `Tx` has none (gap 3 in #135).
    s.reduced_motion.set(cx.is_reduced_motion());
    let Some(book) = &s.book else {
        return if s.settings_screen.is_some() {
            settings_screen::view(s, cx)
        } else {
            library::view(s, cx)
        };
    };
    let theme = s.theme();
    let [top, right, bottom, left] = cx.safe_area();
    let band = top_band(cx);
    let window = cx.window_size().0;
    let bar = BAR_HEIGHT;
    // The page's viewport, the safe area below the chrome: its size is what the chapter is laid
    // out at, so a change of insets (a rotation, the status bar appearing, the titlebar band
    // coming or going) is a resize. It clips, so the mounted neighbours either side never show in
    // the inset strips, and nothing of the page shows under the chrome.
    let safe = el()
        .pin(Some(left), Some(top + band + bar), Some(right), Some(bottom))
        .clip_soft(0.0)
        // Under the chrome in paint (not in layout, focus or reading order): the chrome's group
        // fills its 44 pt band, so a focus ring 3 pt out from a button and the group's soft
        // shadow reach past the band's bottom, over the page's top margin, and are never cut off
        // by the page (#318 §3: "no clipped ring"). The overlays (the ToC, Aa, the chat) come
        // later in the tree and paint over both.
        .paint_order(-1)
        .on_layout_tx(|s: &mut State, [x, y, width, height], tx| {
            // A resize or a rotation hides the scrubber, and a drag on it goes with no jump (#362).
            // Not the first layout: the page had no size to change from.
            let resized = s.page_rect[2] > 0.0 && [s.page_rect[2], s.page_rect[3]] != [width, height];
            if resized && scrubber::hide(s) {
                tx.instant();
            }
            s.page_rect = [x, y, width, height];
            let scale = tx.scale();
            if let Some(book) = &mut s.book
                && let Some(due) = book.resize(Viewport { width, height }, scale, tx.clock())
            {
                tx.wake_at_key(RESIZE_SETTLED, due);
            }
        });
    let stage = el()
        .key("book")
        .w_full()
        .h_full()
        .fill(theme::paper(theme))
        .clip_soft(0.0)
        // The stage fills the window, so its screen rect's top-left is the window's (#78). It's
        // reported again whenever the window moves. `click_that_moved_the_window_does_nothing`
        // moves the headless window with `Runtime::set_window_origin`, so it goes through here.
        .on_screen_layout(|s: &mut State, [x, y, _, _]| window_at(s, [x, y]))
        // The gesture arbiter's pointer sequence: passive, so the press still goes to whatever is
        // under it, and the moves reach the stage during a selection drag too. The release is the
        // page's `on_background_press`.
        .on_any_press(on_pointer_down)
        // The selection as the link row's mouse `Down` reads it (#181). On the stage, not the
        // pages: a page's key changes across chapters, and a page that unmounts holding the
        // selection would never report it gone (#189's review).
        .on_selection_change(on_selection_change)
        .on_pointer_move_local(on_pointer_move);
    // What overlays the view (the ToC popover and its outside-press scrim), over everything.
    let mut layer = Vec::new();
    // Shown whatever the book's status, so the page's viewport is the same size while it opens
    // as once it's open, and Close is there from the start. The ToC's list fits the page's
    // height, the viewport's as last laid out until a page is.
    let page_height = book
        .spot()
        .and_then(|at| book.page(at))
        .map_or(s.page_rect[3], |page| page.height);
    // The iPhone's software keyboard, for the panel's book template editor (#249): rune-kit fits
    // the panel's list above it, and `poll` reveals the focused editor in what's left. Read only
    // while the panel is open, so the keyboard re-runs no other view.
    s.keyboard.set(if s.panel_open { cx.keyboard_inset() } else { 0.0 });
    let reduced = cx.system_reduced_transparency();
    let chrome = chrome_el(
        s,
        book,
        [left, top + band, right],
        (window, page_height),
        reduced,
        &mut layer,
    );
    // The chat panel over everything else (#266).
    chat::panel(s, cx, &mut layer);
    // The chrome first: a screen reader reads it before the page.
    let stage = stage.child(chrome);
    let safe = match book.status() {
        // A blank page until the book takes a moment, then "Opening…" (#130).
        Status::Loading if book.slow_to_open() => safe.child(
            col().w_full().h_full().center().child(
                text("Opening…")
                    .key("opening")
                    .font(TextStyle::new(15.0, 400.0))
                    .color(theme::folio(theme)),
            ),
        ),
        Status::Loading => safe,
        // Wraps: a full path is wider than a phone. The way back is under it: a book that
        // fails never traps the reader (#102).
        Status::Failed(e) => safe.child(
            col()
                .w_full()
                .h_full()
                .center()
                .px(24.0)
                .gap(16.0)
                .child(text(e.clone()).color(theme::ink(theme)).wrap().shrink())
                .child(library::back_button(s.kit())),
        ),
        Status::Ready => {
            let (Some(current), Some(page)) = (book.spot(), book.spot().and_then(|s| book.page(s))) else {
                return stage.child(safe).children(layer);
            };
            // The mounted pages side by side along the strip, the current one over the viewport
            // once the strip is at rest. The strip element moves on its live offset (#135): a
            // turn never runs the view again to move it.
            let mounted = book.mounted();
            let here = mounted.iter().position(|&s| s == current).unwrap_or_default();
            // The turns VoiceOver is offered (#220): none past the book's ends.
            let (at_start, at_end) = book.ends();
            // While a surface holds the keys they'd turn nothing (rule 6), so they aren't offered:
            // VoiceOver swiping through the ToC never lands on a dead "Next page" (#229's review).
            // Nor while the scrubber is shown: it's the way to move then (#359 §6).
            let surface = surface_open(s) || s.scrubber.shown;
            let turns = Turns {
                back: !at_start && !surface,
                forward: !at_end && !surface,
                paragraphs: s.paragraph_turns,
                // The text it landed on: a footnote's after a link VoiceOver followed, else the
                // page's first.
                read_on: (s.read_on == Some(current) && !surface).then(|| book.position_layer(current).unwrap_or(0)),
            };
            let base = s.strip.base();
            // Unkeyed: a keyed element is a group to accessibility, and the strip is
            // presentational. It's always the safe area's first child.
            let mut strip = el()
                .absolute(0.0, 0.0)
                .size(page.width, page.height)
                .live_offset(s.strip.binding())
                // A finger leaving the touch slop sideways is the strip's, wherever on the page
                // it went down (#137). Rune never claims a mouse press on selectable text, or one
                // whose selection drag is active (a margin press, #47). Where it does claim (a
                // page with no text), the arbiter ignores a mouse `Drag` (rule 3).
                .on_drag(on_strip_drag)
                .claims_drag_axis(true)
                .on_wheel(on_wheel);
            for (k, &spot) in mounted.iter().enumerate() {
                let dx = base + (k as f32 - here as f32) * page.width;
                strip = strip.child(page_el(book, current, spot, dx, theme, turns));
            }
            // The turn buttons over the edge zones (#220), "Previous page" before the page's text
            // and "Next page" after it (decision 5 on #216): swiping on through a page ends on Next
            // page. They take no presses, so a tap or a swipe under them is the page's.
            let edge = page.width * gesture::EDGE_ZONE;
            let mut safe = safe;
            if turns.back {
                safe = safe.child(turn_button(TurnButton::Previous, [0.0, edge, page.height]));
            }
            let safe = safe.child(strip);
            let safe = if turns.forward {
                safe.child(turn_button(TurnButton::Next, [page.width - edge, edge, page.height]))
            } else {
                safe
            };
            // The scrubber floats over the page, over its turn buttons and its text (#362): the
            // page's viewport is the same whether it's shown or not. Its scrim is here; its group
            // comes after the folio, so Tab goes the folio, then the slider (#363).
            let (scrim, over) = match scrubber::scrubber_els(s, book, current, [page.width, page.height], reduced) {
                Some((scrim, over)) => (Some(scrim), over),
                None => (None, Vec::new()),
            };
            let safe = safe.children(scrim);
            // The folio, the scrubber's button, over the page's bottom gutter and reaching into
            // the safe area below it: after the page, so it's over the scrim, and before the
            // overlays, so their scrims are over it.
            let words = folio(current.page, book.pages().len(), book.book_page());
            let label = folio_label(current.page, book.pages().len(), book.book_page(), s.scrubber.shown);
            let page_at = [left, top + band + bar, page.width, page.height];
            return stage
                .child(safe)
                .child(scrubber::folio_el(s, words, label, page_at, bottom, theme))
                .child(scrubber::in_page(over, page_at))
                .children(speak_popup::popup(s, cx, page_at, reduced))
                .children(layer);
        }
    };
    stage.child(safe).children(layer)
}

/// The chrome's height. The page sits below it, so the page is this much shorter than the safe
/// area below [`top_band`] (#198).
///
/// The group is a button tall plus its inset either side (#339): the study's `header` has 5 pt of
/// padding inside a 1 pt rim, so every control sits 6 pt from the glass's edge, and the group is
/// 56 pt tall (12 more than the 44 pt it was), in every window: the study's 1 pt padding in a short
/// one would leave a focus ring's 3 pt gap and 2 pt stroke past the glass. The page is 12 pt
/// shorter for it, below the group and its own 24 pt top gutter (`typeset::PAGE_GUTTER`), as the
/// study's stage sits below its header.
const BAR_HEIGHT: f32 = CHROME_BUTTON + 2.0 * CHROME_INSET;
/// The group's glass rim and its padding round the controls inside it (#339): the study's `.glass`
/// border (1) and `header { padding: 5px }`.
const CHROME_INSET: f32 = 6.0;
/// A chrome button's side (#318 §3: round icon controls are 44 square). The group's round ends
/// are concentric with Close and the last button, [`CHROME_INSET`] out from them.
pub(crate) const CHROME_BUTTON: f32 = 44.0;
/// The gap between the chrome's controls (#318 §3, §5: 8 between related controls, tightened to
/// 3 on a compact width).
const CHROME_GAP: f32 = 8.0;
const CHROME_GAP_COMPACT: f32 = 3.0;
/// Narrower than this the chrome is compact (the study's `640px`): 3 pt gaps and a 14 pt label.
const CHROME_COMPACT: f32 = 640.0;
/// The chrome's group: this share of the band's width, centred, capped (#318 §5).
const CHROME_SHARE: f32 = 0.94;
const CHROME_MAX: f32 = 1050.0;
/// A chrome button (Close, Aa, the ToC): rune-kit's ghost icon button, 44 pt square, round.
pub(crate) fn chrome_button(_s: &State, icon: &'static Icon, label: &str) -> IconButton {
    IconButton::new(icon)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::ExtraLarge)
        .side(CHROME_BUTTON)
        .label(label)
}

/// A popover of the chrome's (the ToC, Aa), `width` wide, `gap` below its `trigger` at its
/// trailing end: rune-kit's (its scrim, focus return and fit to the window) with its own surface
/// cleared, so the child it's given (`theme::popover_glass`) is the surface the reader sees.
pub(crate) fn glass_popover(key: &str, trigger: El, width: f32, gap: f32) -> Popover {
    Popover::new(key)
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .gutter(gap)
        .padding(0.0)
        .width(width)
        .surface_fill(rune::Color::TRANSPARENT)
        .shadows(Vec::new())
}

/// AppKit's titlebar height with no toolbar: the band at the top of the macOS window where the
/// traffic lights sit and from which AppKit drags the window (#78, #80).
const TITLEBAR_BAND: f32 = 28.0;

/// How far from the top of the view the screens' top rows start, so no control sits under the
/// macOS window's own: the titlebar band while the traffic lights are drawn over the content
/// (`Cx::titlebar_inset` > 0), or the full-screen menu bar while it's revealed; 0 on iOS. Rune
/// reports the traffic lights' width but not the band's height (at `abfa9db`), so the band is
/// AppKit's standard one: `header_and_chrome_sit_below_the_titlebar_band` pins the placement,
/// and only AppKit's real height stays a by-hand check (#112: a real title-bar drag over the
/// library's header, and a click on the chrome's Close).
fn top_band(cx: &Cx<State>) -> f32 {
    let band = if cx.titlebar_inset() > 0.0 { TITLEBAR_BAND } else { 0.0 };
    band.max(cx.full_screen_top_inset())
}

/// The ToC button's glyph: a list.
static TOC_ICON: Icon = Icon {
    name: "ook-toc",
    view: 16.0,
    body: r#"<path d="M5.5 4.5H13.5M5.5 8H13.5M5.5 11.5H13.5M2.5 4.5H3M2.5 8H3M2.5 11.5H3" stroke="currentColor"/>"#,
};

/// Close book: back to the library (#106). The `Book` goes, and its arbiter with it. The reading
/// settings panel closes first, saving its book template edit: a pointer can't reach Close past
/// the panel's scrim, but VoiceOver can (#262's review). Closing the book ends its chat, and stops
/// its reply (#266; no input reaches Close past the chat panel, a modal:
/// `closing_the_book_ends_the_chat` presses it through `testing::close_book`).
pub(crate) fn close_book(s: &mut State, tx: &mut Tx) {
    scrubber::hide(s);
    // No folio on the library: its button's rect would cut a press out of the next book's page
    // until that book's folio is laid out (`Scene::folio`).
    s.folio_rect = [0.0; 4];
    panel::close(s, tx);
    chat::end(s, tx);
    // A passage being read stops with its book (decision 5). The page's selection going stops it
    // too (`on_selection_change`); this doesn't wait on Rune telling the stage as it unmounts.
    speak::closed(s);
    library::show(s);
    tx.instant();
}

/// The chrome (#65), always shown (#198): a row above the page, its top-left `left`, `top` from
/// the view's (the safe area's top below [`top_band`]: clear of the macOS traffic lights) and
/// `right` short of the view's right edge, on the paper: close (leading), the chapter label (one
/// line, centred on the bar, cut short to fit between the side slots), the ToC button (none when the book has no ToC) and Ask AI (trailing,
/// #266: it opens the chat panel, [`chat`]). A dev
/// build's `stamp` (#89) sits small and muted under the label, out of the row's flow. The bar
/// takes presses between its controls, so a near miss of a button never turns the page. The "Aa"
/// button opens the reading settings panel (#203) and the ToC button the ToC popover (#66), each
/// into `layer`, below it, its list fitting the page's `page_height` (the page sits right below
/// the chrome and reaches the safe area's bottom). Opening either closes the other.
fn chrome_el(
    s: &State,
    book: &Book,
    [left, top, right]: [f32; 3],
    (window_width, page_height): (f32, f32),
    reduced: bool,
    layer: &mut Vec<El>,
) -> El {
    let bar = BAR_HEIGHT;
    let (theme, kit) = (s.theme(), s.kit());
    let (stamp, toc_open) = (s.services.build_stamp, s.toc_open);
    let button = |icon: &'static Icon, label: &str| chrome_button(s, icon, label);
    let close = button(&rune_kit::glyphs::CLOSE, "Close book")
        // Back to the library (#106): the `Book` goes, and its arbiter with it. The panel closes
        // first, saving its book template edit: a pointer can't reach Close past the panel's
        // scrim, but VoiceOver can (#262's review).
        .on_press(close_book)
        .build(kit)
        .radius(CHROME_BUTTON / 2.0)
        .key("chrome-close");
    // The group's geometry (#318 §5), from the band's width alone: no text is measured.
    let band = (window_width - left - right).max(0.0);
    let compact = band < CHROME_COMPACT;
    let gap = if compact { CHROME_GAP_COMPACT } else { CHROME_GAP };
    let group = (band * CHROME_SHARE).min(CHROME_MAX);
    let has_toc = !book.toc().is_empty();
    // Aa, the ToC when there is one, and Ask AI: three 44 pt buttons (two without a ToC), all
    // alike (#339), so the trailing slot's width is known without measuring text.
    let buttons = if has_toc { 3.0 } else { 2.0 };
    let trailing_width = buttons * CHROME_BUTTON + (buttons - 1.0) * gap;
    let label = text(book.chapter_label().unwrap_or_default())
        .key("chapter-label")
        .font(TextStyle::new(if compact { 14.0 } else { 15.0 }, 600.0))
        .color(theme::ink(theme))
        .truncate()
        .align(Align::Center);
    // Two side slots that share the room the label leaves (grow 1 from nothing), each at least its
    // buttons' width: while the label fits between two slots of the wider one's width it's centred
    // on the bar exactly (#283); a longer one pushes the slot with less in it down to its buttons
    // and fills the room between them (#287), and only then is cut short.
    let mut trailing = Vec::new();
    // Trailing, just before the ToC button (decision 2 on #201).
    trailing.push(panel::settings_el(
        s,
        page_height - 2.0 * TOC_GAP,
        window_width,
        reduced,
        layer,
    ));
    if has_toc {
        let current = book.toc_entry();
        let trigger = button(&TOC_ICON, "Table of contents")
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.toc_open = !s.toc_open;
                // Never both: one surface is in charge of the keys and the taps.
                if s.toc_open {
                    panel::close(s, tx);
                }
                tx.instant();
                if s.toc_open
                    && let Some(i) = current
                {
                    // The current entry is in view, and has the keyboard, as the list opens.
                    tx.scroll_into_view(entry_key(i));
                    tx.focus(entry_key(i), false);
                }
            })
            .build(kit)
            .radius(CHROME_BUTTON / 2.0)
            .key("chrome-toc");
        // Up to 340 wide, and inside a narrower window with the popover's 8 pt either side.
        let width = TOC_WIDTH.min(window_width - 2.0 * TOC_GAP);
        let mut popover = glass_popover("toc", trigger, width, TOC_GAP)
            .open(toc_open)
            .label("Table of contents")
            // A press outside (the scrim) closes it. Escape doesn't reach this: see `toc_key`.
            .on_close_tx(|s: &mut State, tx: &mut Tx| {
                s.toc_open = false;
                tx.instant();
            });
        if toc_open {
            // The list's height is capped to the page's, which starts at the bar's bottom: a gap
            // below the bar and one above the page's bottom.
            let max_height = page_height - 2.0 * TOC_GAP;
            popover = popover.child(
                theme::popover_glass(
                    col()
                        .key("toc-glass")
                        .role("none")
                        .w_full()
                        .max_h(max_height)
                        .min_h(0.0)
                        .shrink()
                        .padding(TOC_PAD),
                    theme,
                    reduced,
                )
                // The list is given the glass's whole height: the column's `shrink` takes the
                // padding off it (`a_scrolling_toc_or_aa_list_is_the_glass_less_its_padding…`).
                .child(toc_list(
                    book.toc(),
                    book.toc_pages().as_deref(),
                    current,
                    max_height,
                    theme,
                )),
            );
        }
        let popover = popover.build(kit, layer);
        trailing.push(popover);
    }
    // Last, trailing (#266, ook-reader's chat button's place).
    trailing.push(chat::ask_ai_button(s));
    // `grow` shares the room from nothing (a flex basis of 0), and a slot never gets narrower than
    // its buttons (its automatic minimum).
    let slot = || row().grow(1.0).shrink_by(0.0).h_full().gap(gap).items_center();
    // The group (#318 §5): the flat composite of glass (decision 5: the band is over paper alone,
    // so no blur runs in a page-turn frame), its ends round on Close and the last button.
    let inset = CHROME_INSET;
    let mut group = theme::glass(
        row()
            .key("chrome-group")
            .role("none")
            .w(group)
            .h_full()
            .radius(bar / 2.0)
            // Rune draws the rim inside the box and lays out no space for it, so the padding is
            // the rim's too: every control is `inset` from the glass's edge.
            .padding(inset)
            .gap(gap)
            .items_center(),
        theme,
        theme::Layer::Control,
        theme::Backdrop::Uniform,
        reduced,
    )
    .child(slot().child(close))
    .child(label);
    if let Some(stamp) = stamp {
        // Pinned across the label's room, along the bottom: out of the row's flow, so its width
        // moves nothing, and clear of every button.
        let (lead, trail) = (inset + CHROME_BUTTON + gap + 4.0, inset + trailing_width + gap + 4.0);
        group = group.child(
            text(stamp)
                .key("build-stamp")
                // A dev build's commit is for the eye, not the header's reading (#220's audit).
                .a11y_hidden()
                .font(TextStyle::new(10.0, 400.0))
                .color(theme::folio(theme))
                .align(Align::Center)
                .truncate()
                .pin(Some(lead), None, Some(trail), Some(2.0)),
        );
    }
    let group = group.child(slot().justify_end().children(trailing));
    row()
        .key("chrome")
        .role("toolbar")
        // Below the macOS traffic lights: Close sat under the red one (#121's review).
        .pin(Some(left), Some(top), Some(right), None)
        .h(bar)
        .justify_center()
        .items_center()
        .fill(theme::paper(theme))
        // The whole band takes presses, the paper beside the group and the glass between its
        // controls too (#318 §5, ADR-0005 rule 1): it's above the page, not over it (#198), so a
        // press on it never reaches the page's handlers
        // (`presses_in_the_chrome_s_gaps_turn_and_open_nothing`).
        .child(group)
}

/// How far the ToC sits below its button, and above the bottom of the page.
const TOC_GAP: f32 = 8.0;
/// The ToC's width (#318 §5: up to 340).
const TOC_WIDTH: f32 = 340.0;
/// The ToC's padding round its rows (#339): the current row's tint, and every row's wash, sit this
/// far from the glass's rim, and with a row's own 12 pt lead the text sits 24 in, the study's
/// `dialog` padding. (The study has no ToC: this is its nearest surface.)
const TOC_PAD: f32 = 12.0;
/// A ToC row's least height: a comfortable touch target (Apple's 44 pt).
const TOC_ROW: f32 = 44.0;
/// A ToC row's leading inset, and how far each level of the ToC is indented past it (#318 §5).
const TOC_LEAD: f32 = 12.0;
const TOC_INDENT: f32 = 16.0;
/// The deepest level indented: deeper entries line up with it, so a deep ToC keeps its text in a
/// 340 pt popover (#318 §5: "cap indentation before it obscures text").
const TOC_DEPTH_CAP: usize = 4;

/// The room between a ToC title's text and its page number (#374 §4).
const TOC_NUMBER_GAP: f32 = 12.0;
/// A ToC page number's size (#374 §4): the title's.
const TOC_NUMBER_SIZE: f32 = 15.0;
/// The advance of one tabular figure at [`TOC_NUMBER_SIZE`] in the UI face (9.73 pt), rounded up (read
/// in `the_toc_shows_no_numbers_until_counted`).
const TOC_DIGIT: f32 = 10.0;
/// The ToC's numbers' fade in (#374 §3: about 0.2 s, the ToC's own show is the reference).
const TOC_NUMBER_FADE: Curve = Curve::tween(0.2, Easing::ENTER);
/// How many figures the number column always holds (#374 §3, the user's answer 1): every book
/// under 10,000 pages keeps its rows still when the count lands.
const TOC_NUMBER_DIGITS: usize = 4;

/// The ToC's number column's width for `numbers` (#374 §3): four tabular figures, fixed for the
/// book from the ToC's first frame, so a title's wrap never changes when the numbers arrive. A
/// book whose last number has five figures widens it once, when its count lands.
fn toc_number_width(numbers: Option<&[Option<usize>]>) -> f32 {
    let widest = numbers
        .into_iter()
        .flatten()
        .flatten()
        .max()
        .map_or(0, |n| n.to_string().len());
    TOC_DIGIT * widest.max(TOC_NUMBER_DIGITS) as f32
}

/// A ToC row's leading inset at `depth`: 12, and 16 more a level, to [`TOC_DEPTH_CAP`].
fn toc_inset(depth: usize) -> f32 {
    TOC_LEAD + TOC_INDENT * depth.min(TOC_DEPTH_CAP) as f32
}

/// The key of ToC entry `i`'s row.
fn entry_key(i: usize) -> String {
    format!("toc-{i}")
}

/// ToC entry `i`'s page number, or its blank cell: quiet, regular, tabular figures, fading in on
/// its own curve as it appears ([`follow_toc_numbers`]).
fn toc_number(i: usize, number: Option<usize>, theme: Theme) -> El {
    text(number.map_or_else(String::new, |n| n.to_string()))
        .key(format!("toc-{i}-page"))
        .font(TextStyle::new(TOC_NUMBER_SIZE, 400.0))
        .font_features([(*b"tnum", 1)])
        .color(theme::roles(theme).quiet_on_toc)
        .opacity(if number.is_some() { 1.0 } else { 0.0 })
        .opacity_motion(TOC_NUMBER_FADE)
}

/// The ToC's entries as a list scrolling inside `max_height`, indented by depth, the current one
/// marked. Picking one closes the ToC and jumps to it. Up and Down move between the entries,
/// Return picks one, and the other page-turn keys stay in the list.
///
/// Each row ends in its entry's book-wide page (#375), from `numbers` (`Book::toc_pages`, behind
/// the folio's gate): a fixed column, blank until the book is counted under the layout on screen.
fn toc_list(
    entries: &[TocEntry],
    numbers: Option<&[Option<usize>]>,
    current: Option<usize>,
    max_height: f32,
    theme: Theme,
) -> El {
    let number_width = toc_number_width(numbers);
    let rows = entries.iter().enumerate().map(|(i, entry)| {
        let number = numbers.and_then(|n| n.get(i).copied().flatten());
        let target = entry.target.clone();
        let mut row = row()
            .key(entry_key(i))
            .role("button")
            .label(entry.label.clone())
            .focusable(true)
            .w_full()
            .min_h(TOC_ROW)
            .items_center()
            .pl(toc_inset(entry.depth))
            .pr(12.0)
            // The same 12 pt above and below the text of every row, so a wrapped entry's lines
            // have as much round them as a single line's (#339): 44 for one line, 64 for two.
            .py(12.0)
            .radius(18.0)
            // A wash over the row (6 % ink, translucent): the current row keeps its tint under it.
            .hover(panel::capsule_washes(theme)[0])
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.toc_open = false;
                tx.instant();
                if let Some(book) = &mut s.book {
                    book.jump(target.spine_index, target.fragment.as_deref());
                }
            })
            .child(
                // The title and its number side by side, both from the pair's top, so the number
                // sits on the title's first line (#374 §4): both 15 pt, so their tops and
                // baselines meet. The pair is centred in the row as the title alone was.
                row()
                    .grow(1.0)
                    .shrink()
                    .gap(TOC_NUMBER_GAP)
                    .child(
                        text(entry.label.clone())
                            .key(format!("toc-{i}-label"))
                            .a11y_hidden()
                            .font(TextStyle::new(15.0, if Some(i) == current { 600.0 } else { 400.0 }))
                            // The current entry in the accent's ink on its tint (#318 §2, §5):
                            // weight, tint and colour, apart from the hover's plain wash.
                            .color(if Some(i) == current {
                                theme::accent_ink(theme)
                            } else {
                                theme::ink(theme)
                            })
                            .wrap()
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(
                        // The page a tap lands on (#374 §4), right-aligned at the row's padding, in
                        // a column that never shrinks (Rune's elements don't unless asked: the
                        // title alone takes `shrink`); one line, quiet, regular, tabular figures,
                        // no thousands separator. Hidden from accessibility: VoiceOver reads the
                        // row's label, the title alone (decision 4).
                        row()
                            .key(format!("toc-{i}-number"))
                            .a11y_hidden()
                            .w(number_width)
                            .justify_end()
                            .child(toc_number(i, number, theme)),
                    ),
            );
        if Some(i) == current {
            row = row
                .current(Current::Location)
                .fill(theme::toc_current(theme))
                // Increase Contrast's ink edge round the tint (#327).
                .border(1.0, theme::roles(theme).strong_edge);
        }
        row
    });
    let list = col()
        .key("toc-list")
        .role("list")
        .focus_group()
        .w_full()
        .gap(2.0)
        .children(rows)
        // With focus on a row, the preview sees each key before the row does (Space would
        // press it); with focus elsewhere, the key layer hears keys before anything else.
        .on_key_preview(toc_key)
        .key_layer(toc_key);
    popover::fit_scroll(list).max_h(max_height)
}

/// A key while the ToC is open: page-turn keys stay in the list and do nothing there (they never
/// turn the page under it, and Space doesn't pick), and Escape closes it. Up, Down and Return
/// go on to the rows.
fn toc_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Escape is closed here, not by rune-kit's popover Escape (`Kit::popover_escape`): with
    // focus on a row the list is Rune's active key layer, and Rune offers Escape only to the
    // `on_escape` handlers inside that layer; the popover's sits on its content, outside it.
    // With no row focused (the cover has no current entry), the key layer hears it first.
    if ev.key == Key::Escape {
        s.toc_open = false;
        tx.instant();
        return true;
    }
    turn_delta(ev).is_some()
}

/// What names the page at `spot` in its keys while `current` is on screen: its index in the
/// chapter for the current chapter's pages, the spine index too for a neighbour's.
fn page_id(current: Spot, spot: Spot) -> String {
    if spot.spine_index == current.spine_index {
        spot.page.to_string()
    } else {
        format!("{}-{}", spot.spine_index, spot.page)
    }
}

/// The key of the page at `spot` while `current` is on screen.
fn page_key(current: Spot, spot: Spot) -> String {
    format!("page-{}", page_id(current, spot))
}

/// Whether `key` is a page's (`page-3`, `page-2-28`), not another element's (`page-label`).
fn is_page_key(key: &str) -> bool {
    key.strip_prefix("page-").is_some_and(|id| {
        !id.is_empty()
            && id
                .split('-')
                .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The page at `spot` (#23), `dx` from the viewport's left edge: its raster, hidden from
/// accessibility, under one text layer per block, all one selection. The current page is the
/// document a screen reader reads; the other mounted pages are hidden from it.
///
/// The current chapter's pages keep slice 1's keys (`page-{i}`, `text-{i}-{k}`); a neighbour's
/// carry its spine index too (`page-{spine}-{i}`).
fn page_el(book: &Book, current: Spot, spot: Spot, dx: f32, theme: Theme, turns: Turns) -> El {
    let Some(page) = book.page(spot) else { return el() };
    let id = page_id(current, spot);
    let mut raster = el().absolute(0.0, 0.0).size(page.width, page.height).a11y_hidden();
    if let Some(pixels) = book.pixels(spot) {
        raster = raster.pixels(pixels);
        #[cfg(feature = "testing")]
        if spot == current {
            book.drew_page();
            book.drew_page_in(theme);
        }
    }
    let mut el = el()
        .key(page_key(current, spot))
        .absolute(dx, 0.0)
        .size(page.width, page.height)
        .selection_group(true)
        // Copy, Look Up and Search Web (#179), for every text layer on the page. Not
        // `on_secondary_press`, which would replace Rune's menu, and on the iPhone the long
        // press's word pick and edit menu too (`selection_menu_offers_copy`).
        .selection_menu(selection_menu::build, selection_menu::pick)
        .caret_browsing(true)
        // Edge clicks land on the page, which sits over the stage. Taking a press would make
        // the page unfocusable, so it's made focusable again: Tab, VoiceOver (which sets the
        // selection through caret browsing, #23) and `Tx::focus` reach its caret. But
        // `keyboard_focus_only` means a press never does (#84): a focused page blinks its caret
        // at 2 Hz for as long as it holds focus, so a centre tap kept the app drawing at rest.
        // Selection doesn't need focus. Only the page on screen is focusable: the hidden
        // neighbours came first in the Tab order (#86).
        .on_background_press(on_page_press)
        .focusable(spot == current)
        .keyboard_focus_only()
        .on_key_preview(on_key)
        .child(raster);
    el = if spot == current {
        let document = el.role("document").label(format!(
            "Page {}",
            page_words(spot.page, book.pages().len(), book.book_page())
        ));
        turns.on(document)
    } else {
        el.a11y_hidden()
    };
    let Some(layers) = book.layers(spot) else { return el };
    let mut images = layers.images.iter().enumerate().peekable();
    for (k, block) in layers.texts.iter().enumerate() {
        // The images before this layer in document order (#184).
        while let Some((n, image)) = images.next_if(|(_, i)| i.before <= k) {
            el = el.child(image_el(book, image, &format!("image-{id}-{n}"), spot));
        }
        let [x, y, w, h] = block.rect;
        let mut layer = positioned_text(&block.text)
            .key(format!("text-{id}-{k}"))
            .absolute(x, y)
            .size(w, h)
            // Rune's default, white at 20%, only fades the ink on light paper.
            .selection_color(theme::selection(theme));
        // The selection menu is the page's (`selection_menu` above). No `on_secondary_press`
        // here: it would win over that menu and replace it.
        for wrap in &block.soft_breaks {
            layer = layer.uncopied(wrap.clone());
        }
        layer = match block.heading {
            Some(level) => layer.role("heading").level(level),
            None => layer.role("paragraph"),
        };
        if turns.paragraphs {
            // The hidden neighbours' too: they're out of the tree, and the view runs again for
            // whichever one a turn brings on screen.
            layer = turns.on(layer);
        }
        if spot == current && turns.read_on == Some(k) {
            // Where VoiceOver reads on after an assistive turn (#220, #229's review). On iOS the
            // document is no accessibility element (Rune's bridge flattens it into its
            // paragraphs), so Rune's layout-changed notice would name no element to move to for
            // the document's keyboard focus: this marks the native focus target without moving
            // Rune's keyboard focus, which stays on the document. On the Mac VoiceOver starts on
            // the page's first text, not on the document's label, which the announcement says.
            layer = layer.a11y_focused();
        }
        if !block.links.is_empty() {
            // Rune's link spans hit-test the links' glyphs (#181); the arbiter decides (ADR-0005).
            // Not Tab stops (`focusable(false)` before `link`): Space stays a turn key, and a
            // press never focuses the layer (#84). No link menu on a long press or right click
            // (#17): a long press selects, as anywhere on the page.
            //
            // The pressed tint shows under a mouse and under a finger since Rune `4007e61`
            // (anomalyco/rune#6463, `pressed_link_shows_tint` and its touch half).
            layer = layer.focusable(false).link_menu(false);
            for (range, region) in &block.links {
                layer = layer.link(
                    Link::new(range.clone(), region.to_string())
                        .pressed(LinkPaint::new().bg(theme::link_pressed(theme))),
                );
            }
            layer = layer.on_link(move |s: &mut State, id: &str, tx: &mut Tx| on_link(s, spot, k, id, tx));
        }
        el = el.child(layer);
    }
    for (n, image) in images {
        el = el.child(image_el(book, image, &format!("image-{id}-{n}"), spot));
    }
    el
}

/// The turns VoiceOver is offered on the page on screen (#220): back and forward, each left out at
/// the book's end it can't turn past, and whether the page's paragraphs and headings carry them as
/// well as its document.
#[derive(Clone, Copy, Debug)]
struct Turns {
    back: bool,
    forward: bool,
    paragraphs: bool,
    /// The page on screen is where an assistive turn or jump landed ([`State::read_on`]): this text
    /// layer is the native accessibility focus.
    read_on: Option<usize>,
}

impl Turns {
    /// `el` with the "Next page" and "Previous page" actions it's offered (VoiceOver's Actions
    /// rotor on macOS, custom actions on iOS). On the document for the Mac; on each paragraph and
    /// heading as well, because iOS's VoiceOver never lands on the document: Rune's iOS bridge
    /// flattens it into its paragraphs and drops its actions with it (the spike, #23; and the
    /// simulator walk at `4007e61`, #220). An action adds no Tab stop and takes no press.
    fn on(self, mut el: El) -> El {
        if self.forward {
            el = el.a11y_action("next-page", "Next page", |s: &mut State, tx: &mut Tx| {
                assistive_turn(s, 1, tx)
            });
        }
        if self.back {
            el = el.a11y_action("previous-page", "Previous page", |s: &mut State, tx: &mut Tx| {
                assistive_turn(s, -1, tx)
            });
        }
        el
    }
}

/// A turn button (#220).
#[derive(Clone, Copy, Debug)]
enum TurnButton {
    Previous,
    Next,
}

/// A **turn button**: an accessibility-only button over an edge zone (`x`, `width` and `height` in
/// the page's viewport), "Previous page" or "Next page", that VoiceOver activates to turn. It has
/// no press handler, so Rune passes a finger or a click on it to the page under it, and the
/// arbiter decides that as any edge tap or swipe (`turn_buttons_do_not_take_taps`). Its activation
/// (VoiceOver's Click, which `a11y_actions` advertises without making it pressable) goes to the
/// wrapper's `on_a11y_action`: Rune hands a delegated action to an ancestor's handler only.
fn turn_button(which: TurnButton, [x, width, height]: [f32; 3]) -> El {
    let (key, zone, label, delta) = match which {
        TurnButton::Previous => ("turn-previous", "turn-previous-zone", "Previous page", -1),
        TurnButton::Next => ("turn-next", "turn-next-zone", "Next page", 1),
    };
    // Keyed: a surface opening takes the buttons away, and the strip after them keeps its
    // identity (Rune's "unkeyed sibling shift").
    el().key(zone)
        // No node of its own: the button inside is what VoiceOver reads.
        .role("none")
        .absolute(x, 0.0)
        .size(width, height)
        .on_a11y_action(move |s: &mut State, _: &str, action, tx: &mut Tx| {
            let press = action == rune::a11y::Action::Click;
            if press {
                assistive_turn(s, delta, tx);
            }
            press
        })
        .child(
            el().key(key)
                .role("button")
                .label(label)
                .w_full()
                .h_full()
                .a11y_actions(&[rune::a11y::Action::Click]),
        )
}

/// An image a screen reader reads, `role("image")` labelled with its `alt`, or an image link
/// (#184): `role("link")`, labelled with the `alt` or, with none, by where it goes
/// ([`Book::link_label`]: a web site's host, an email address, a chapter's title), with the hand
/// over it, whose press is the link row's as a text link's is, and VoiceOver's activation an
/// [`Input::Activate`] (#218). It takes the press through `on_background_press`, which is
/// `focusable(false)`: never a Tab stop, so Space stays a turn key and a press never focuses it
/// (#84); links aren't Tab stops until slice 9. (At Rune `f178aae` a plain `on_press` would be no
/// Tab stop either, since Ook doesn't turn on `Cx::web_focus`; `on_background_press` keeps it so
/// if that changes. `image_link_is_not_a_tab_stop` catches a focusable one.) Rune runs the press
/// on any release over it, so a mouse drag across it releases there too: the arbiter's link row
/// hears that sequence as no longer a tap. A finger held for the long press follows nothing (the
/// empty, touch-only `on_long_press`, below); a click held as long follows. No pressed tint: Rune
/// has no pressed look for a bare element, and the arbiter's sequence state isn't in the view.
fn image_el(book: &Book, image: &ImageLayer, key: &str, spot: Spot) -> El {
    let [x, y, w, h] = image.rect;
    let mut el = el().key(key).absolute(x, y).size(w, h);
    let label = (image.alt.clone()).or_else(|| image.link.and_then(|region| book.link_label(spot, region)));
    if let Some(label) = label {
        el = el.label(label);
    }
    match image.link {
        Some(region) => el
            .role("link")
            .cursor(Cursor::Pointer)
            .on_background_press(move |s: &mut State, tx: &mut Tx| image_link_pressed(s, spot, region, tx))
            // Rule 3: a finger held for the long press is no tap. There's no text here for Rune's
            // long press to select, so it's this element's: having a handler is what makes Rune
            // skip the press on the release. A finger's only (anomalyco/rune#6618): a mouse click
            // held as long is still a click and follows, as on a text link
            // (`held_click_on_image_link_follows`).
            .on_long_press(|_: &mut State, _, _: &mut Tx| {})
            .long_press_pointer_kinds([PointerKind::Touch]),
        None => el.role("image"),
    }
}

#[cfg(test)]
#[path = "../stamp_rules.rs"]
mod stamp_rules;

#[cfg(test)]
mod tests {
    use super::*;

    /// A deep ToC's indent stops at its fourth level (#318 §5: "cap indentation before it
    /// obscures text"), 76 pt in of a 340 pt popover; the levels the fixtures have (0 and 1) are
    /// measured on screen in `chrome_and_controls::toc_rows_…`.
    #[test]
    fn a_deep_tocs_indent_is_capped() {
        assert_eq!([0, 1, 4, 5, 9].map(toc_inset), [12.0, 28.0, 76.0, 76.0, 76.0]);
    }

    /// "Opening…" is announced to a screen reader once, when it comes up (not before 300 ms, not
    /// again while the wait goes on). Rune's headless runtime has no reader for announcements, so
    /// this calls `poll` with a `Tx` of its own.
    #[test]
    fn opening_is_announced_once_when_it_shows() {
        let mut s = State::new(testing::hold_opening(testing::services()));
        setup(&mut s, Arc::new(|| {}));
        let announced = |s: &mut State, clock: f64| {
            let mut tx = Tx::at(clock);
            poll(s, clock, &mut tx);
            tx.requested()
                .announcements()
                .map(|(text, how)| (text.to_string(), how))
                .collect::<Vec<_>>()
        };
        assert!(announced(&mut s, 0.0).is_empty(), "announced before the wait began");
        assert!(announced(&mut s, 0.29).is_empty(), "announced before 300 ms");
        assert_eq!(announced(&mut s, 0.31), [("Opening…".to_string(), LiveRegion::Polite)]);
        assert!(announced(&mut s, 5.0).is_empty(), "announced again");
        s.services.opening_hold.as_ref().unwrap().open();
    }

    /// The stamp is `<hex commit>[-dirty]` whenever the build was made in a git checkout, and
    /// `unknown` only without git (`OOK_GIT` is 0).
    #[test]
    #[allow(clippy::disallowed_macros, reason = "a build-stamp flag from build.rs, not a path")]
    fn the_build_stamp_is_a_commit_when_built_in_git() {
        let stamp = build_stamp();
        if env!("OOK_GIT") == "0" {
            assert_eq!(stamp, "unknown");
            return;
        }
        let commit = stamp.strip_suffix("-dirty").unwrap_or(stamp);
        let hex = commit.len() >= 7 && commit.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        assert!(hex, "{stamp:?}");
    }

    /// The apps get the stamp from `Services::new`, in debug builds and in builds made with
    /// `OOK_DEV_BUILD` (`just walk`); a plain release build gets none.
    #[test]
    #[allow(clippy::disallowed_macros, reason = "a build-stamp flag, not a path")]
    fn services_carry_the_stamp_in_dev_builds_only() {
        let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
        let dev = stamp_rules::is_dev_build(Some(profile), option_env!("OOK_DEV_BUILD"));
        let expected = dev.then(build_stamp);
        assert_eq!(Services::new("book.epub").build_stamp, expected);
        assert_eq!(Services::compiled_in(&[]).build_stamp, expected);
    }

    /// The user's decision on #102: the data folder follows the stamp's dev rule (debug and
    /// `just walk` builds get `com.dimaportenko.ook.dev`, a release build the real folder).
    /// `--data-dir` winning is `ook-core`'s `config` test.
    #[test]
    #[allow(clippy::disallowed_macros, reason = "a build-stamp flag, not a path")]
    fn the_data_folder_follows_the_stamps_dev_rule() {
        let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
        let dev = stamp_rules::is_dev_build(Some(profile), option_env!("OOK_DEV_BUILD"));
        let expected = if dev {
            ook_core::config::DEV_APP_ID
        } else {
            ook_core::config::APP_ID
        };
        let home = std::path::Path::new("/Users/reader");

        let config = data_folder(None, Some(home)).expect("a home folder gives a default");
        assert_eq!(config.app_dir, home.join("Library/Application Support").join(expected));
    }
}
