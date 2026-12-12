//! A book's whole first open, timed (#180's first-open budget, #182): from `Book::open` to the
//! first frame that draws the landed page with its pixels, through a headless runtime in an
//! iPhone-sized window (390 × 844 pt at 3×, portrait insets), with every step's instant from the
//! `testing` hook (`Book::first_open_timings`). The rows are ignored: `just perf` runs them in
//! release and they print their numbers, the worker's own work and the waits between its steps
//! apart; they gate nothing. One fast test pins the hook itself.
//!
//! Each row opens the book from a library, by a tap on its cover, three times in fresh runtimes:
//! pg1661 at spine 3 (a stored position at its start), an illustrated page of `pgimg-1342` (a
//! stored position at the illustration's own `path:0`), `pgimg-1342` freshly imported (no
//! stored position: it opens on its cover), and `idpf-wasteland-otf-obf` freshly imported (its
//! three IDPF-obfuscated OpenType faces register at open, #183). Two more open under non-default
//! settings (#205, #201's budget): pg1661 at spine 3 and Eliot's `poetry.xhtml`, under Night,
//! Humanist (Fira Sans) and 150 %. `pgimg-1342`, the wasteland and Eliot are the corpus's
//! (`just corpus` downloads them); without them those rows print that they're skipped.

use std::time::{Duration, Instant};

use ook_core::{FontFamily, Position, Publication, ReadingSettings, TextAnchor, Theme, Typography};
use ook_layout::{BookEngine, ContentDocument, ReaderEngine, StylesheetCache, Viewport};
use ook_ui::FirstOpen;
use ook_ui::testing::{self, TestLibrary, settle};
use rune::TouchPhase;

const PHONE: (f32, f32) = (390.0, 844.0);
const PORTRAIT_INSETS: [f32; 4] = [59.0, 0.0, 34.0, 0.0];
const RUNS: usize = 3;

/// Opens `bytes` from a fresh library saved with `settings`, at `stored` if any, by a tap on its
/// cover, and returns the first open's steps once the landed page is on screen.
fn first_open_under(bytes: &[u8], stored: Option<&Position>, settings: &ReadingSettings) -> FirstOpen {
    let library = TestLibrary::new();
    library.library().save_settings(settings).expect("the settings save");
    let id = library.seed("book", bytes);
    if let Some(position) = stored {
        library
            .library()
            .save_position(id, position, 5)
            .expect("the position saves");
    }
    let mut rt = testing::headless(library.services(), PHONE, 3.0);
    rt.set_safe_area(PORTRAIT_INSETS);
    rt.set_titlebar_inset(0.0);
    settle(&mut rt);
    let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).expect("the cover is on screen");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.frame(0.05);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    settle(&mut rt);
    let book = rt.state.book().expect("the book opened");
    if let Some(position) = stored {
        assert_eq!(book.position(), Some(position), "it didn't land on the stored position");
    }
    book.first_open_timings()
}

/// Prints one run: the whole span, then each step from `Book::open`, then the worker's work and
/// the waits apart.
fn report(row: &str, run: usize, t: &FirstOpen) {
    let open = t.open.expect("Book::open");
    let at = |step: Option<Instant>| step.map(|s| s.duration_since(open));
    let ms = |d: Option<Duration>| d.map_or_else(|| "—".to_owned(), |d| format!("{:.1}", d.as_secs_f64() * 1e3));
    let span = |from: Option<Instant>, to: Option<Instant>| Some(to?.duration_since(from?));
    let total = at(t.frame);
    let budget = match total {
        Some(d) if d < Duration::from_millis(300) => "under",
        Some(_) => "OVER",
        None => "?",
    };
    let steps = [
        ("publication opened", t.publication_opened),
        ("fonts registered", t.fonts_registered),
        ("Opened taken in", t.opened_taken),
        ("Job::Layout received", t.layout_received),
        ("paginate done", t.paginated),
        ("Laid sent", t.laid_sent),
        ("landed (Opening… clears)", t.landed),
        ("Job::Raster received", t.raster_received),
        ("raster done", t.rastered),
        ("Drawn taken in", t.drawn_taken),
        ("frame with its pixels", t.frame),
    ];
    let timeline: Vec<String> = steps.iter().map(|(name, s)| format!("{name} {}", ms(at(*s)))).collect();
    // The worker's own work: opening (the engine's bundled fonts and the publication), the
    // book's embedded fonts, paginate, the text layers, the raster with its images. The rest is
    // waiting: for the view's next job, for the next frame. The embedded fonts register while
    // the view takes `Opened` in, so their span overlaps that wait.
    let work = [
        ("open", span(t.open, t.publication_opened)),
        ("fonts", span(t.publication_opened, t.fonts_registered)),
        ("paginate", span(t.layout_received, t.paginated)),
        ("texts", span(t.paginated, t.laid_sent)),
        ("raster", span(t.raster_received, t.rastered)),
    ];
    let worked: Duration = work.iter().filter_map(|(_, d)| *d).sum();
    let waits = total.map(|total| total.saturating_sub(worked));
    let work: Vec<String> = work.iter().map(|(name, d)| format!("{name} {}", ms(*d))).collect();
    eprintln!(
        "first_open_{row} run {run}: {} ms ({budget} the 300 ms budget); Opening… clears at {} ms\n  \
         steps (ms from Book::open): {}\n  worker: {} (sum {}); waits {}",
        ms(total),
        ms(at(t.landed)),
        timeline.join(" · "),
        work.join(" · "),
        ms(Some(worked)),
        ms(waits),
    );
}

fn row(name: &str, bytes: &[u8], stored: Option<&Position>) {
    row_under(name, bytes, stored, &ReadingSettings::default());
}

fn row_under(name: &str, bytes: &[u8], stored: Option<&Position>, settings: &ReadingSettings) {
    for run in 1..=RUNS {
        report(name, run, &first_open_under(bytes, stored, settings));
    }
}

/// Night, Humanist (Fira Sans) at 150 %: #201's "first open under non-default settings".
fn night_humanist_150() -> ReadingSettings {
    ReadingSettings {
        theme: Theme::Night,
        typography: Typography {
            font_family: FontFamily::Humanist,
            font_size: 150,
            ..Typography::default()
        },
    }
}

/// The hook the rows read (#182): every step of a first open is recorded, and the steps that
/// cause one another come in order, on the worker and on the view. Not a timing: it runs in
/// `cargo test`.
#[test]
fn first_open_records_every_step_in_order() {
    let services = ook_ui::Services {
        spine: Some(3),
        ..testing::services()
    };
    let mut rt = testing::headless(services, PHONE, 3.0);
    settle(&mut rt);
    let t = rt.state.book().expect("a book").first_open_timings();
    let steps = [
        ("open", t.open),
        ("publication_opened", t.publication_opened),
        ("fonts_registered", t.fonts_registered),
        ("opened_taken", t.opened_taken),
        ("layout_received", t.layout_received),
        ("paginated", t.paginated),
        ("laid_sent", t.laid_sent),
        ("landed", t.landed),
        ("raster_received", t.raster_received),
        ("rastered", t.rastered),
        ("drawn_taken", t.drawn_taken),
        ("frame", t.frame),
    ];
    for (name, step) in &steps {
        assert!(step.is_some(), "{name} wasn't recorded: {t:?}");
    }
    let at = |name: &str| steps.iter().find(|(n, _)| *n == name).and_then(|(_, s)| *s).unwrap();
    for chain in [
        &["open", "publication_opened", "opened_taken"][..],
        &["publication_opened", "fonts_registered", "layout_received"],
        &["layout_received", "paginated", "laid_sent", "landed"],
        &["raster_received", "rastered", "drawn_taken", "frame"],
        &["landed", "frame"],
    ] {
        for pair in chain.windows(2) {
            assert!(at(pair[0]) <= at(pair[1]), "{} after {}: {t:?}", pair[0], pair[1]);
        }
    }
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_pg1661_spine_3() {
    let bytes = std::fs::read(ook_testkit::fixture("pg1661.epub")).expect("the fixture");
    let stored = Position {
        spine_index: 3,
        anchor: TextAnchor::default(),
    };
    row("pg1661_spine_3", &bytes, Some(&stored));
}

/// `pgimg-1342` from the corpus, or `None` (with a message) when it isn't downloaded.
fn pgimg_1342() -> Option<Vec<u8>> {
    corpus_book("pgimg-1342")
}

/// The corpus's `name`.epub, or `None` (with a message) when it isn't downloaded.
fn corpus_book(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("OOK_CORPUS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ook_testkit::workspace_root().join("corpus"));
    let path = dir.join(format!("{name}.epub"));
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            eprintln!(
                "first_open {name}: skipped, no {} ({e}): run `just corpus`",
                path.display()
            );
            None
        }
    }
}

/// The first illustration in `pgimg-1342`'s text, past its front matter (spine 5 on): the stored
/// position at its own `path:0`, as the illustration's page reopens (ADR-0003).
fn illustration(bytes: &[u8]) -> Position {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("pgimg-1342.epub");
    std::fs::write(&path, bytes).expect("the copy");
    let book = StylesheetCache::new(Publication::open(&path).expect("pgimg-1342 opens"));
    let mut engine = ReaderEngine::new();
    let viewport = Viewport {
        width: PHONE.0,
        height: PHONE.1 - PORTRAIT_INSETS[0] - PORTRAIT_INSETS[2],
    };
    for (i, href) in book.spine().iter().enumerate().skip(5) {
        let bytes = book.content_document(i).unwrap_or_default();
        let document = ContentDocument { href, bytes: &bytes };
        let Ok(chapter) = engine.paginate(document, &book, &Typography::default(), viewport) else {
            continue;
        };
        let found = chapter.pages().iter().flat_map(|p| &p.images).find(|im| im.block);
        if let Some(image) = found {
            return Position {
                spine_index: i,
                anchor: TextAnchor {
                    path: image.path.to_vec(),
                    offset: 0,
                },
            };
        }
    }
    panic!("pgimg-1342 has no illustration past its front matter");
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_pgimg_1342_illustration() {
    let Some(bytes) = pgimg_1342() else { return };
    let stored = illustration(&bytes);
    eprintln!(
        "first_open_pgimg_1342_illustration: stored at spine {} {}",
        stored.spine_index, stored.anchor
    );
    row("pgimg_1342_illustration", &bytes, Some(&stored));
}

/// Freshly imported, no stored position: it opens on its cover (#182).
#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_pgimg_1342_fresh() {
    let Some(bytes) = pgimg_1342() else { return };
    row("pgimg_1342_fresh", &bytes, None);
}

/// The Waste Land, freshly imported: its first spine document is the poem, set in the book's
/// own Old Standard, three IDPF-obfuscated OpenType faces registered at open (#183).
#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_wasteland_otf_obf() {
    let Some(bytes) = corpus_book("idpf-wasteland-otf-obf") else {
        return;
    };
    row("wasteland_otf_obf", &bytes, None);
}

/// pg1661 at spine 3 under Night, Humanist, 150 % (#205): the first layout sets Fira Sans.
#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_pg1661_spine_3_humanist_150() {
    let bytes = std::fs::read(ook_testkit::fixture("pg1661.epub")).expect("the fixture");
    let stored = Position {
        spine_index: 3,
        anchor: TextAnchor::default(),
    };
    row_under(
        "pg1661_spine_3_humanist_150",
        &bytes,
        Some(&stored),
        &night_humanist_150(),
    );
}

/// Eliot's `poetry.xhtml`, the corpus's longest document, under Night, Humanist, 150 % (#205).
#[test]
#[ignore = "timing: run with `just perf`"]
fn first_open_eliot_poetry_humanist_150() {
    let Some(bytes) = corpus_book("se-t-s-eliot-poetry") else {
        return;
    };
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("eliot.epub");
    std::fs::write(&path, &bytes).expect("the copy");
    let book = Publication::open(&path).expect("Eliot opens");
    let spine_index = (book.spine().iter())
        .position(|href| href.ends_with("poetry.xhtml"))
        .expect("Eliot has poetry.xhtml");
    let stored = Position {
        spine_index,
        anchor: TextAnchor::default(),
    };
    row_under(
        "eliot_poetry_humanist_150",
        &bytes,
        Some(&stored),
        &night_humanist_150(),
    );
}
