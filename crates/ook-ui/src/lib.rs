//! The Rune app: every screen of the reader, built by [`app`] from the [`Services`] a platform
//! shell hands it (#10). `apps/macos` runs it in a window; `apps/ios/ook-ios` hands it to Rune's
//! `RuneView` (ADR-0004). Tests run it headless with [`testing`]'s services.
//!
//! The book view is one page strip across chapters (#12): the current chapter and its
//! neighbours are laid out on a worker thread and shown as `Pixels` under one selectable text
//! layer per block, turned by key, edge click and edge tap across chapter boundaries, with an
//! "N of M" label for the current chapter. The current page is the accessible document (#23). A
//! resize lays the chapters out again once it pauses, on the page holding the reading position.
//! A memory warning (iOS) gives back the layout worker's glyph cache and keeps the mounted pages.
//! On iOS the page sits inside the safe area, with the paper filling the view to its edges.
//! A tap or click in the centre toggles the chrome: a bar over the top of the page with a close
//! button, the chapter label and a ToC button.

use std::path::PathBuf;

use ook_core::Spot;
use ook_core::page_label;
use ook_layout::Viewport;
use rune::{
    Align, App, AppSpec, Cx, El, Icon, Key, KeyEvent, TextStyle, Tx, WakeKey, Waker, el, oklch, positioned_text, row,
    text,
};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, PaletteSeed};

mod book;
pub mod testing;

pub use book::{Book, Status};

/// What the app is given by its platform shell. Later slices add one field each (the library,
/// the platform services, the AI provider).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Services {
    /// The publication to open.
    pub publication: Source,
    /// The spine index to open, or `None` for the first content document with text.
    pub spine: Option<usize>,
    /// Tests only ([`testing::gated_services`]): holds the layout worker back from neighbour
    /// chapters. Always `None` in the apps.
    #[doc(hidden)]
    pub neighbour_gate: Option<testing::Gate>,
}

impl Services {
    /// The EPUB at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Services {
        Services {
            publication: Source::Path(path.into()),
            spine: None,
            neighbour_gate: None,
        }
    }

    /// The EPUB whose zip is `bytes`, compiled into the app (the iPhone app's `dev-fixture`
    /// until the library, slice 4).
    pub fn compiled_in(bytes: &'static [u8]) -> Services {
        Services {
            publication: Source::CompiledIn(bytes),
            spine: None,
            neighbour_gate: None,
        }
    }
}

/// Where the publication comes from. The layout worker opens it.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    /// A file (macOS, tests).
    Path(PathBuf),
    /// An EPUB's bytes compiled into the app.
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

/// The app's state.
pub struct State {
    services: Option<Services>,
    book: Option<Book>,
    /// Whether the chrome is shown. The book opens with it hidden (#58).
    chrome_shown: bool,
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
/// scene is the app as it opens; book-chrome is it with the chrome shown.
const SCENES: &[Scene] = &[("book", |_| {}), ("book-chrome", |s| s.chrome_shown = true)];

/// The whole app over `services`, ready to `run()`, embed, or run headless. Without services
/// (no book to open) it shows "No book".
pub fn app(services: impl Into<Option<Services>>) -> App<State> {
    let services = services.into();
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
                chrome_shown: false,
            },
            view,
        )
    };
    App::new(spec)
        .on_memory_warning(on_memory_warning)
        .init(move || State {
            services,
            book: None,
            chrome_shown: false,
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

/// What a memory warning runs (`RuneView` calls it on iOS, after trimming Rune's own caches;
/// nothing calls it elsewhere): the book view gives back its caches without changing what's on
/// screen. The mounted pages keep their rasters and nothing is laid out or drawn again. Returns
/// false: nothing the view reads changed.
pub fn on_memory_warning(s: &mut State, _tx: &mut Tx) -> bool {
    if let Some(book) = &s.book {
        book.trim_memory();
    }
    false
}

/// The wake for the end of a resize's debounce.
const RESIZE_SETTLED: WakeKey = WakeKey::new(1);

fn poll(s: &mut State, clock: f64, _tx: &mut rune::Tx) -> bool {
    s.book.as_mut().is_some_and(|book| {
        book.settle_resize(clock);
        book.poll()
    })
}

/// The Day theme's page colours (ook-reader's `#ffffff` paper, `#121212` ink).
fn paper() -> rune::Color {
    oklch(1.0, 0.0, 0.0)
}
fn ink() -> rune::Color {
    oklch(0.18, 0.0, 0.0)
}
/// The selection highlight: the theme's (Day until the settings slice).
fn selection() -> rune::Color {
    let ([r, g, b], alpha) = ook_core::Theme::Day.selection();
    let c = |v: u8| rune::color::srgb_decode(v as f32 / 255.0);
    rune::Color {
        r: c(r),
        g: c(g),
        b: c(b),
        a: alpha,
    }
}
/// The "N of M" label's colour: quieter than the text.
fn folio() -> rune::Color {
    oklch(0.55, 0.0, 0.0)
}

/// How far the top of the "N of M" label sits above the page's bottom edge (the safe area's),
/// inside the page gutter.
const LABEL_RISE: f32 = 20.0;

/// The share of the page's width (the safe area's) at either edge where a click turns the page
/// (ook-reader's turn zones). The centre toggles the chrome.
const EDGE_ZONE: f32 = 0.2;

/// Page turns from the keyboard: →, Space and PageDown forward; ←, Shift+Space and PageUp back.
/// The window gets them when nothing has focus, and the page previews them before its caret
/// (`caret_browsing`) can take them once a click has focused it. Shift with an arrow or a Page
/// key is left to the caret, which extends the selection with it.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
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
        _ => return false,
    };
    turn(s, delta, tx);
    true
}

/// A click in an edge zone turns the page that way; a click in the centre shows or hides the
/// chrome, at once (fades are motion, slice 5).
fn on_page_press(s: &mut State, tx: &mut Tx) {
    let Some(p) = tx.press_point() else { return };
    let delta = if p.x < p.w * EDGE_ZONE {
        -1
    } else if p.x > p.w * (1.0 - EDGE_ZONE) {
        1
    } else {
        s.chrome_shown = !s.chrome_shown;
        tx.instant();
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

/// The book view: the paper fills the whole view, and the page sits inside the safe area (#63),
/// clear of the status bar, the Dynamic Island or notch, the home indicator and, in landscape,
/// the sensor housing. On macOS the insets are 0 and the page fills the view.
fn view(s: &State, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    // The page's viewport: its size is what the chapter is laid out at, so a change of insets
    // (a rotation, the status bar appearing) is a resize. It clips, so the mounted neighbours
    // either side never show in the inset strips.
    let safe = el()
        .pin(Some(left), Some(top), Some(right), Some(bottom))
        .clip_soft(0.0)
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            if let Some(book) = &mut s.book
                && let Some(due) = book.resize(Viewport { width, height }, scale, tx.clock())
            {
                tx.wake_at_key(RESIZE_SETTLED, due);
            }
        });
    let stage = el().key("book").w_full().h_full().fill(paper()).clip_soft(0.0);
    let Some(book) = &s.book else {
        return stage.child(safe.center().child(text("No book").color(ink())));
    };
    let safe = match book.status() {
        Status::Loading => safe,
        Status::Failed(e) => safe.center().child(text(e.clone()).color(ink())),
        Status::Ready => {
            let (Some(current), Some(page)) = (book.spot(), book.spot().and_then(|s| book.page(s))) else {
                return stage.child(safe);
            };
            let mut safe = safe;
            // The mounted pages side by side along the strip, the current one over the viewport.
            // A turn snaps (slice 5 animates it).
            let mounted = book.mounted();
            let here = mounted.iter().position(|&s| s == current).unwrap_or_default();
            for (k, &spot) in mounted.iter().enumerate() {
                let dx = (k as f32 - here as f32) * page.width;
                safe = safe.child(page_el(book, current, spot, dx));
            }
            if s.chrome_shown {
                safe = safe.child(chrome_el(book));
            }
            safe.child(
                text(page_label(current.page, book.pages().len()))
                    .key("page-label")
                    // The page's document label says it already.
                    .a11y_hidden()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(folio())
                    .absolute(0.0, page.height - LABEL_RISE)
                    .w(page.width)
                    .align(Align::Center),
            )
        }
    };
    stage.child(safe)
}

/// The chrome bar's height. It sits over the top of the page, which keeps its size.
const BAR_HEIGHT: f32 = 44.0;

/// The ToC button's glyph: a list.
static TOC_ICON: Icon = Icon {
    name: "ook-toc",
    view: 16.0,
    body: r#"<path d="M5.5 4.5H13.5M5.5 8H13.5M5.5 11.5H13.5M2.5 4.5H3M2.5 8H3M2.5 11.5H3" stroke="currentColor"/>"#,
};

/// The chrome's components' colours: the Day theme's paper and ink until the settings slice
/// builds the kit from the theme (#18).
fn kit() -> Kit {
    Kit::from_palette(PaletteSeed {
        bg: paper(),
        fg: ink(),
        accent: ink(),
    })
}

/// The chrome (#65): a bar over the top of the page, its full width, on the paper: close
/// (leading), the chapter label (one line, cut short to fit) and the ToC button (trailing; none
/// when the book has no ToC). The bar takes presses between its controls, so a near miss of a
/// button never turns the page.
fn chrome_el(book: &Book) -> El {
    let kit = kit();
    let button = |icon: &'static Icon, label: &str| {
        IconButton::new(icon)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::ExtraLarge)
            .label(label)
    };
    let close = button(&rune_kit::glyphs::CLOSE, "Close book")
        // Until the library (slice 4), closing the book quits, on iOS too.
        .on_press_tx(|_: &mut State, tx: &mut Tx| tx.quit())
        .build(&kit)
        .key("chrome-close");
    let label = text(book.chapter_label().unwrap_or_default())
        .key("chapter-label")
        .font(TextStyle::new(15.0, 600.0))
        .color(ink())
        .truncate()
        .grow(1.0)
        .align(Align::Center);
    let mut bar = row()
        .key("chrome")
        .role("toolbar")
        .absolute(0.0, 0.0)
        .w_full()
        .h(BAR_HEIGHT)
        .px(4.0)
        .gap(4.0)
        .items_center()
        .fill(paper())
        // Rune passes a press through an element without a handler to the page under it.
        .on_background_press(|_: &mut State| {})
        .child(close)
        .child(label);
    if !book.toc().is_empty() {
        // The popover comes with #66: until then the button shows, disabled.
        bar = bar.child(
            button(&TOC_ICON, "Table of contents")
                .disabled(true)
                .build(&kit)
                .key("chrome-toc"),
        );
    }
    bar
}

/// The page at `spot` (#23), `dx` from the viewport's left edge: its raster, hidden from
/// accessibility, under one text layer per block, all one selection. The current page is the
/// document a screen reader reads; the other mounted pages are hidden from it.
///
/// The current chapter's pages keep slice 1's keys (`page-{i}`, `text-{i}-{k}`); a neighbour's
/// carry its spine index too (`page-{spine}-{i}`).
fn page_el(book: &Book, current: Spot, spot: Spot, dx: f32) -> El {
    let Some(page) = book.page(spot) else { return el() };
    let id = if spot.spine_index == current.spine_index {
        spot.page.to_string()
    } else {
        format!("{}-{}", spot.spine_index, spot.page)
    };
    let mut raster = el().absolute(0.0, 0.0).size(page.width, page.height).a11y_hidden();
    if let Some(pixels) = book.pixels(spot) {
        raster = raster.pixels(pixels);
    }
    let mut el = el()
        .key(format!("page-{id}"))
        .absolute(dx, 0.0)
        .size(page.width, page.height)
        .selection_group(true)
        .caret_browsing(true)
        // Edge clicks land on the page, which sits over the stage. Taking a press would make
        // the page unfocusable, and caret browsing needs focus (VoiceOver sets the selection
        // through it, #23), so focus is asked for back.
        .on_background_press_tx(on_page_press)
        .focusable(true)
        .on_key_preview(on_key)
        .child(raster);
    el = if spot == current {
        el.role("document")
            .label(format!("Page {} of {}", spot.page + 1, book.pages().len()))
    } else {
        el.a11y_hidden()
    };
    for (k, block) in book.texts(spot).iter().enumerate() {
        let [x, y, w, h] = block.rect;
        let mut layer = positioned_text(&block.text)
            .key(format!("text-{id}-{k}"))
            .absolute(x, y)
            .size(w, h)
            // Rune's default, white at 20%, only fades the ink on light paper.
            .selection_color(selection());
        for wrap in &block.soft_breaks {
            layer = layer.uncopied(wrap.clone());
        }
        layer = match block.heading {
            Some(level) => layer.role("heading").level(level),
            None => layer.role("paragraph"),
        };
        el = el.child(layer);
    }
    el
}
