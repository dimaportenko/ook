//! The corpus sweep (#14, #31): every content document of every book in the corpus parses,
//! cascades and lays out at two viewports without a panic, and the text-anchor invariants hold.
//! Ignored: `just corpus` downloads the books into `./corpus` (gitignored) and runs it in
//! release. `OOK_CORPUS` points it at another directory.

mod support;

use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ook_core::{Publication, ReadingSettings, Theme};
use ook_layout::{
    BookEngine, Chapter, ContentDocument, LayoutError, NoResources, ParseError, RasterContext, ReaderEngine, Viewport,
    raster,
};
use support::invariants;

/// A phone held upright and a laptop window: the narrowest and widest pages the reader shows.
const VIEWPORTS: [Viewport; 2] = [
    Viewport {
        width: 390.0,
        height: 844.0,
    },
    Viewport {
        width: 1280.0,
        height: 800.0,
    },
];

/// One book's sweep.
struct BookReport {
    name: String,
    documents: usize,
    /// Spine documents with nothing to lay out (no `<body>`: an SVG page), and why.
    skipped: Vec<String>,
    failures: Vec<String>,
    time: Duration,
}

#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_every_document_lays_out_and_keeps_its_anchors() {
    let dir = std::env::var_os("OOK_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus"));
    let mut books: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("no corpus at {}: {e} (run `just corpus`)", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "epub"))
        .collect();
    books.sort();
    assert!(!books.is_empty(), "no EPUBs in {}", dir.display());

    let quiet = quiet_panics();
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut engine = ReaderEngine::new();
                while let Some(book) = books.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let report = sweep_book(book, &mut engine);
                    reports.lock().unwrap().push(report);
                }
            });
        }
    });
    let elapsed = start.elapsed();
    panic::set_hook(quiet);

    let mut reports = reports.into_inner().unwrap();
    reports.sort_by(|a, b| a.name.cmp(&b.name));
    let (mut documents, mut skipped, mut failures) = (0, 0, 0);
    for r in &reports {
        eprintln!(
            "{:<62} {:>4} docs {:>3} skipped {:>3} failed  {:>6.2} s",
            r.name,
            r.documents,
            r.skipped.len(),
            r.failures.len(),
            r.time.as_secs_f64()
        );
        for s in &r.skipped {
            eprintln!("    skipped  {s}");
        }
        for f in &r.failures {
            eprintln!("    FAILED   {f}");
        }
        documents += r.documents;
        skipped += r.skipped.len();
        failures += r.failures.len();
    }
    eprintln!(
        "corpus: {} books, {documents} content documents ({skipped} skipped) at {} viewports in {:.1} s on {workers} threads: {failures} failures",
        reports.len(),
        VIEWPORTS.len(),
        elapsed.as_secs_f64()
    );
    assert_eq!(failures, 0, "the corpus sweep found failures (listed above)");
}

fn sweep_book(path: &Path, engine: &mut ReaderEngine) -> BookReport {
    let start = Instant::now();
    let mut report = BookReport {
        name: path.file_stem().unwrap().to_string_lossy().into_owned(),
        documents: 0,
        skipped: Vec::new(),
        failures: Vec::new(),
        time: Duration::ZERO,
    };
    match Publication::open(path) {
        Err(e) => report.failures.push(format!("open: {e}")),
        Ok(publication) => {
            for (i, href) in publication.spine().iter().enumerate() {
                report.documents += 1;
                let Some(bytes) = publication.content_document(i) else {
                    report.failures.push(format!("spine {i} {href}: unreadable"));
                    continue;
                };
                let document = ContentDocument { href, bytes: &bytes };
                match catch(|| sweep_document(document, engine)) {
                    Ok(Ok(())) => {}
                    Ok(Err(Outcome::Skipped(why))) => report.skipped.push(format!("spine {i} {href}: {why}")),
                    Ok(Err(Outcome::Failed(why))) => report.failures.push(format!("spine {i} {href}: {why}")),
                    Err(panic) => {
                        report.failures.push(format!("spine {i} {href}: PANIC {panic}"));
                        // A panic can leave the engine's caches half-updated.
                        *engine = ReaderEngine::new();
                    }
                }
            }
        }
    }
    report.time = start.elapsed();
    report
}

enum Outcome {
    Skipped(String),
    Failed(String),
}

/// Lays `document` out at every viewport and checks the invariants on each layout and across
/// each pair, then rasterizes each layout's first and last page.
fn sweep_document(document: ContentDocument<'_>, engine: &mut ReaderEngine) -> Result<(), Outcome> {
    let settings = ReadingSettings::default();
    let blocks = engine.blocks(document, &settings).map_err(layout_error)?;
    let chapters: Vec<Chapter> = VIEWPORTS
        .iter()
        .map(|&viewport| engine.paginate(document, &NoResources, &settings, viewport))
        .collect::<Result<_, _>>()
        .map_err(layout_error)?;

    let failed = |viewport: &Viewport, invariant: &str, why: String| {
        Outcome::Failed(format!("{invariant} at {}×{}: {why}", viewport.width, viewport.height))
    };
    let mut cx = RasterContext::new();
    for (chapter, viewport) in chapters.iter().zip(&VIEWPORTS) {
        invariants::page_of_anchor_of_is_identity(chapter)
            .map_err(|why| failed(viewport, "page_of_anchor_of_is_identity", why))?;
        invariants::pages_tile_the_chapter(chapter, &blocks)
            .map_err(|why| failed(viewport, "pages_tile_the_chapter", why))?;
        invariants::anchor_serialization_round_trips(chapter)
            .map_err(|why| failed(viewport, "anchor_serialization_round_trips", why))?;
        for (other, to) in chapters.iter().zip(&VIEWPORTS).filter(|(_, to)| *to != viewport) {
            invariants::anchor_survives_relayout(chapter, other).map_err(|why| {
                failed(
                    viewport,
                    "anchor_survives_relayout",
                    format!("to {}×{}: {why}", to.width, to.height),
                )
            })?;
        }
        let pages = chapter.pages();
        for page in [pages.first(), pages.last()].into_iter().flatten() {
            raster(page, 2.0, Theme::Day, &mut cx);
        }
    }
    Ok(())
}

fn layout_error(e: LayoutError) -> Outcome {
    match e {
        LayoutError::Parse(ParseError::NoBody) => Outcome::Skipped("no <body>".into()),
        e => Outcome::Failed(e.to_string()),
    }
}

thread_local! {
    /// The last panic on this thread: its message and where it happened.
    static LAST_PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Replaces the panic hook with one that records the panic for [`catch`] instead of printing
/// it, and returns the old hook.
fn quiet_panics() -> Box<dyn Fn(&panic::PanicHookInfo<'_>) + Sync + Send + 'static> {
    let old = panic::take_hook();
    panic::set_hook(Box::new(|info| LAST_PANIC.set(info.to_string())));
    old
}

fn catch<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).map_err(|_| LAST_PANIC.take().replace('\n', " "))
}
