//! The corpus sweep (#14, #31): every content document of every book in the corpus parses,
//! cascades with the book's own stylesheets (#156) and lays out at two viewports without a panic, and the text-anchor invariants hold.
//! Each book gets its own engine with the book's embedded fonts registered, as the book view
//! does at open (#183): the sweep prints each book's fonts, which loaded and which didn't and
//! why. Its **missing glyphs** at the first viewport (#185), per code point, are held to a
//! committed baseline, `missing-glyphs.txt`, as a ratchet: `corpus_missing_glyphs_within_baseline`.
//! Each layout's first and last page are drawn, and every page with an image (#182), its images
//! decoded from the book: the slowest such page is printed.
//! Each document is parsed and cascaded once and laid out at both viewports from its kept,
//! settings-free blocks (#204), and a restyle at 125 % is checked against a fresh layout. The
//! kept blocks' memory is measured per document (the bytes dropping them frees), and each book's
//! largest window of three (what the book view's worker keeps) is printed.
//! Ignored: `just corpus` downloads the books into `./corpus` (gitignored) and runs it in
//! release. `OOK_CORPUS` points it at another directory.

use crate::support;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use ook_core::{FontFamily, Publication, Theme, Typography};
use ook_layout::{
    BookEngine, BookFonts, Chapter, ContentDocument, FontLoad, LayoutError, LayoutKey, ParseError, RasterContext,
    ReaderEngine, ResourceResolver, StylesheetCache, Viewport, count_pages, decode_image_filling, raster,
};
use support::{MAC_CELL, PHONE_CELL, invariants};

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

/// Missing glyphs: how many placeholders each code point draws.
type Missing = BTreeMap<char, usize>;

/// The font choices that set the book in one bundled face (#205).
const CHOSEN_FACES: [FontFamily; 4] = [
    FontFamily::OldStyle,
    FontFamily::Modern,
    FontFamily::Sans,
    FontFamily::Humanist,
];

/// One book's sweep.
struct BookReport {
    name: String,
    documents: usize,
    /// Spine documents with nothing to lay out (no `<body>`: an SVG page), and why.
    skipped: Vec<String>,
    failures: Vec<String>,
    time: Duration,
    /// The pages drawn that have images, and the slowest of them: its time and where it is.
    image_pages: usize,
    slowest_image_page: Option<(Duration, String)>,
    /// Its embedded fonts' sources: how each went (#183).
    fonts: Vec<FontLoad>,
    /// Its missing glyphs at the first viewport (the second lays out the same chars): how many
    /// placeholders each code point draws.
    missing: Missing,
    /// Its missing glyphs at the first viewport under each chosen face (#205), in
    /// [`CHOSEN_FACES`]' order: a report, not a baseline.
    face_missing: [Missing; 4],
    /// Each spine document's kept, settings-free blocks, in bytes (0 for one that didn't lay out).
    kept: Vec<usize>,
}

impl BookReport {
    /// The most the book view's worker keeps at once (#204): three neighbouring documents' blocks,
    /// in bytes, and the spine index of the window's middle.
    fn largest_window(&self) -> (usize, usize) {
        (0..self.kept.len())
            .map(|i| {
                (
                    self.kept[i.saturating_sub(1)..(i + 2).min(self.kept.len())]
                        .iter()
                        .sum(),
                    i,
                )
            })
            .max()
            .unwrap_or_default()
    }
}

/// The bytes dropping `value` frees on this thread.
fn weigh<T>(value: T) -> usize {
    let before = support::alloc::live();
    drop(value);
    (before - support::alloc::live()).max(0) as usize
}

/// The sweep, once for the tests that read it, which `just corpus` runs side by side: each book's
/// report, by name, and how long it took on how many threads.
fn sweep() -> &'static (Vec<BookReport>, Duration, usize) {
    static SWEEP: OnceLock<(Vec<BookReport>, Duration, usize)> = OnceLock::new();
    SWEEP.get_or_init(sweep_corpus)
}

fn sweep_corpus() -> (Vec<BookReport>, Duration, usize) {
    let books = corpus_books();
    let quiet = quiet_panics();
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(book) = books.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let report = sweep_book(book);
                    reports.lock().unwrap().push(report);
                }
            });
        }
    });
    let elapsed = start.elapsed();
    panic::set_hook(quiet);

    let mut reports = reports.into_inner().unwrap();
    reports.sort_by(|a, b| a.name.cmp(&b.name));
    (reports, elapsed, workers)
}

#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_every_document_lays_out_and_keeps_its_anchors() {
    let (reports, elapsed, workers) = sweep();
    let (mut documents, mut skipped, mut failures) = (0, 0, 0);
    let (mut image_pages, mut slowest): (usize, Option<(Duration, String)>) = (0, None);
    let (mut with_fonts, mut fonts_loaded, mut fonts_failed) = (0, 0, 0);
    let mut largest: Option<(usize, String)> = None;
    for r in reports {
        let (window, middle) = r.largest_window();
        if largest.as_ref().is_none_or(|(w, _)| window > *w) {
            largest = Some((
                window,
                format!("{} spine {}–{}", r.name, middle.saturating_sub(1), middle + 1),
            ));
        }
        eprintln!(
            "{:<62} {:>4} docs {:>3} skipped {:>3} failed  {:>6.2} s  {:>5} missing glyphs",
            r.name,
            r.documents,
            r.skipped.len(),
            r.failures.len(),
            r.time.as_secs_f64(),
            r.missing.values().sum::<usize>(),
        );
        eprintln!(
            "    kept     {:.2} MB at most (spine {}–{}), {:.2} MB the largest document",
            window as f64 / 1e6,
            middle.saturating_sub(1),
            middle + 1,
            r.kept.iter().max().copied().unwrap_or_default() as f64 / 1e6,
        );
        if !r.fonts.is_empty() {
            with_fonts += 1;
            let loaded: Vec<&FontLoad> = r.fonts.iter().filter(|f| f.error.is_none()).collect();
            fonts_loaded += loaded.len();
            let families: std::collections::BTreeSet<&str> = loaded.iter().map(|f| f.family.as_str()).collect();
            eprintln!(
                "    fonts    {} loaded ({})",
                loaded.len(),
                families.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
        for f in r.fonts.iter().filter(|f| f.error.is_some()) {
            fonts_failed += 1;
            eprintln!(
                "    font     {} for {:?}: {}",
                f.source,
                f.family,
                f.error.as_deref().unwrap_or_default()
            );
        }
        for s in &r.skipped {
            eprintln!("    skipped  {s}");
        }
        for f in &r.failures {
            eprintln!("    FAILED   {f}");
        }
        documents += r.documents;
        skipped += r.skipped.len();
        failures += r.failures.len();
        image_pages += r.image_pages;
        if let Some((time, at)) = &r.slowest_image_page
            && slowest.as_ref().is_none_or(|(t, _)| time > t)
        {
            slowest = Some((*time, format!("{} {at}", r.name)));
        }
    }
    if let Some((time, at)) = &slowest {
        eprintln!(
            "pages with images drawn at 2×: {image_pages}, the slowest {:.1} ms: {at}",
            time.as_secs_f64() * 1e3
        );
    }
    if let Some((bytes, at)) = &largest {
        eprintln!(
            "corpus kept blocks (#204): the largest window of three is {:.2} MB: {at}",
            *bytes as f64 / 1e6
        );
    }
    eprintln!(
        "corpus fonts: {with_fonts} books with embedded fonts, {fonts_loaded} sources loaded, {fonts_failed} skipped"
    );
    eprintln!(
        "corpus: {} books, {documents} content documents ({skipped} skipped) at {} viewports in {:.1} s on {workers} threads: {failures} failures",
        reports.len(),
        VIEWPORTS.len(),
        elapsed.as_secs_f64()
    );
    assert_eq!(failures, 0, "the corpus sweep found failures (listed above)");
}

/// The committed baseline of the corpus's missing glyphs (#185): a line per book and code point,
/// with how many placeholders the book draws for it at the sweep's first viewport.
const MISSING_GLYPHS: &str = "crates/ook-layout/tests/layout/missing-glyphs.txt";

/// The corpus's missing glyphs never grow (#185), a ratchet: a count that rises, or a book or
/// code point new to the baseline, fails; one that falls passes and asks for a re-bless, so the
/// baseline only ever comes down. A book the corpus doesn't have (a failed download) is left
/// out of the comparison and kept in the baseline. `OOK_BLESS=1` rewrites it from the sweep.
#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_missing_glyphs_within_baseline() {
    let (reports, _, _) = sweep();
    // A failed document drops its counts, so they'd read as a fall: say so instead.
    let failed: usize = reports.iter().map(|r| r.failures.len()).sum();
    assert_eq!(
        failed, 0,
        "the sweep failed ({failed} failures, see corpus_every_document_lays_out_and_keeps_its_anchors): \
         the missing-glyph ratchet was not evaluated"
    );
    let path = ook_testkit::workspace_root().join(MISSING_GLYPHS);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let baseline = parse_baseline(&text);
    let swept: BTreeMap<&str, &BTreeMap<char, usize>> = reports.iter().map(|r| (r.name.as_str(), &r.missing)).collect();

    let (mut rose, mut fell) = (Vec::new(), Vec::new());
    for (book, missing) in &swept {
        let before = baseline.get(*book);
        for (c, &n) in missing.iter() {
            let was = before.and_then(|b| b.get(c)).copied().unwrap_or(0);
            if n > was {
                rose.push(format!("{book} {} {was} → {n}", code_point(*c)));
            }
        }
        for (c, &was) in before.into_iter().flatten() {
            let n = missing.get(c).copied().unwrap_or(0);
            if n < was {
                fell.push(format!("{book} {} {was} → {n}", code_point(*c)));
            }
        }
    }
    for book in baseline.keys().filter(|b| !swept.contains_key(b.as_str())) {
        eprintln!("missing glyphs: {book} isn't in the corpus: its baseline is kept, unchecked");
    }
    let books = swept.values().filter(|m| !m.is_empty()).count();
    let total: usize = swept.values().flat_map(|m| m.values()).sum();
    let points: usize = swept.values().map(|m| m.len()).sum();
    eprintln!(
        "missing glyphs: {total} placeholders for {points} code points in {books} of {} books",
        swept.len()
    );
    for (book, missing) in swept.iter().filter(|(_, m)| !m.is_empty()) {
        let points: Vec<String> = missing
            .iter()
            .map(|(c, n)| format!("{} ×{n}", code_point(*c)))
            .collect();
        eprintln!("    {book:<62} {}", points.join(", "));
    }

    if ook_testkit::Mode::from_env() == ook_testkit::Mode::Bless {
        let mut blessed: BTreeMap<String, BTreeMap<char, usize>> = baseline;
        for (book, missing) in &swept {
            blessed.insert((*book).to_owned(), (*missing).clone());
        }
        std::fs::write(&path, write_baseline(&blessed)).expect("the baseline writes");
        eprintln!("missing glyphs: blessed {}", path.display());
        return;
    }
    for f in &fell {
        eprintln!("    fewer    {f}");
    }
    if !fell.is_empty() {
        eprintln!(
            "fewer missing glyphs: re-bless ({} counts fell; `OOK_BLESS=1 just corpus`)",
            fell.len()
        );
    }
    for r in &rose {
        eprintln!("    MORE     {r}");
    }
    assert!(
        rose.is_empty(),
        "{} missing-glyph counts rose over {MISSING_GLYPHS} (listed above)",
        rose.len()
    );
}

/// The missing glyphs under each chosen face (#205), against Publisher's: one sweep, not a
/// baseline. A chosen face leads every stack, so a char only it lacks still comes from the
/// book's fonts, Literata or Plex Mono, but a cluster (a letter and its combining mark) can
/// shape differently. Prints each book and code point whose count rises under a face, and each
/// face's totals; fails only on a sweep failure.
#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_missing_glyphs_per_face() {
    let (reports, _, _) = sweep();
    let publisher: usize = reports.iter().flat_map(|r| r.missing.values()).sum();
    eprintln!("missing glyphs per face (#205), against Publisher's {publisher} placeholders:");
    for (k, choice) in CHOSEN_FACES.iter().enumerate() {
        let total: usize = reports.iter().flat_map(|r| r.face_missing[k].values()).sum();
        let mut rose = Vec::new();
        for r in reports {
            for (c, &n) in &r.face_missing[k] {
                let was = r.missing.get(c).copied().unwrap_or(0);
                if n > was {
                    rose.push(format!("{} {} {was} → {n}", r.name, code_point(*c)));
                }
            }
        }
        let books: std::collections::BTreeSet<&str> = rose.iter().map(|r| r.split(' ').next().unwrap()).collect();
        eprintln!(
            "  {choice:?}: {total} placeholders; {} code points rose in {} books",
            rose.len(),
            books.len()
        );
        for r in &rose {
            eprintln!("    MORE     {r}");
        }
    }
    let failed: usize = reports.iter().map(|r| r.failures.len()).sum();
    assert_eq!(
        failed, 0,
        "the sweep failed: see corpus_every_document_lays_out_and_keeps_its_anchors"
    );
}

/// `U+21A9`.
fn code_point(c: char) -> String {
    format!("U+{:04X}", u32::from(c))
}

/// The baseline's counts, by book then code point. Lines are `book<TAB>U+XXXX<TAB>count`; `#`
/// starts a comment.
fn parse_baseline(text: &str) -> BTreeMap<String, BTreeMap<char, usize>> {
    let mut baseline: BTreeMap<String, BTreeMap<char, usize>> = BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let parsed = (|| {
            let mut fields = line.split('\t');
            let (book, point, count) = (fields.next()?, fields.next()?, fields.next()?);
            let c = char::from_u32(u32::from_str_radix(point.strip_prefix("U+")?, 16).ok()?)?;
            Some((book, c, count.parse::<usize>().ok()?))
        })();
        let (book, c, count) = parsed.unwrap_or_else(|| panic!("{MISSING_GLYPHS}: can't read {line:?}"));
        baseline.entry(book.to_owned()).or_default().insert(c, count);
    }
    baseline
}

fn write_baseline(baseline: &BTreeMap<String, BTreeMap<char, usize>>) -> String {
    let mut out = String::from(
        "# The corpus's missing glyphs (#185): for each book and each code point no face has, how many\n\
         # placeholders the book draws for it at `just corpus`'s first viewport (390 × 844 pt). A ratchet:\n\
         # `corpus_missing_glyphs_within_baseline` fails when a count rises or a line is new. Written by\n\
         # `OOK_BLESS=1 just corpus`; don't edit by hand.\n\
         # book\tcode point\tcount\n",
    );
    for (book, missing) in baseline {
        for (c, n) in missing {
            out.push_str(&format!("{book}\t{}\t{n}\n", code_point(*c)));
        }
    }
    out
}

/// The corpus's EPUBs, sorted: `./corpus`, or `OOK_CORPUS`.
fn corpus_books() -> Vec<PathBuf> {
    let dir = std::env::var_os("OOK_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| ook_testkit::workspace_root().join("corpus"));
    let mut books: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("no corpus at {}: {e} (run `just corpus`)", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "epub"))
        .collect();
    books.sort();
    assert!(!books.is_empty(), "no EPUBs in {}", dir.display());
    books
}

/// Every corpus book's cover decodes to fill a 2× and a 3× cover cell, or errors, and never panics
/// (#104). An error is reported, not failed: a book may ship a cover the reader can't read, and
/// the library shows the placeholder for it.
#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_covers_decode() {
    let books = corpus_books();
    let quiet = quiet_panics();
    let start = Instant::now();
    let (mut decoded, mut coverless, mut errors, mut panics) = (0, 0, 0, 0);
    let mut slowest = 0f64;
    let mut memory: [Vec<support::alloc::Use>; 2] = [Vec::new(), Vec::new()];
    let mut drifts: Vec<Drift> = Vec::new();
    for book in &books {
        let name = book.file_stem().unwrap().to_string_lossy();
        let Ok(publication) = Publication::open(book) else {
            eprintln!("{name:<62} doesn't open");
            continue;
        };
        let Some(cover) = publication.metadata().cover else {
            coverless += 1;
            eprintln!("{name:<62} no cover");
            continue;
        };
        // The library's cells (#110, #323): a Mac's default window at 2× and an iPhone in
        // portrait at 3×, each cover decoded to fill its cell. Each decode's peak and its large
        // allocations (#197) are read with this binary's counting allocator.
        for (cell, target) in [MAC_CELL, PHONE_CELL].into_iter().enumerate() {
            let t = Instant::now();
            let decode =
                || support::alloc::measure(|| decode_image_filling(&cover.bytes, Some(&cover.media_type), target));
            match catch(decode) {
                Ok((Ok(raster), used)) => {
                    decoded += 1;
                    slowest = slowest.max(t.elapsed().as_secs_f64() * 1e3);
                    memory[cell].push(used);
                    let fits = raster.width <= target.width && raster.height <= target.height;
                    let ms = t.elapsed().as_secs_f64() * 1e3;
                    let drift = whole_jpeg_drift(&cover.bytes, &raster, target);
                    if let Some(d) = drift {
                        drifts.push(d);
                    }
                    eprintln!(
                        "{name:<62} {:<14} {:>5} KB → {}×{} in {ms:.1} ms, peak {:.1} MB, large {:.1} MB{}{}",
                        cover.media_type,
                        cover.bytes.len() / 1024,
                        raster.width,
                        raster.height,
                        mb(used.peak),
                        mb(used.large),
                        drift.map_or(String::new(), |d| format!(
                            ", against whole: max {} mean {:.2}, {:.2} % over 2",
                            d.max,
                            d.mean,
                            d.over_2 * 100.0
                        )),
                        if fits { "" } else { "  OVERSIZE: larger than the box" },
                    );
                    if !fits {
                        panics += 1;
                    }
                }
                Ok((Err(e), _)) => {
                    errors += 1;
                    eprintln!("{name:<62} {:<14} error: {e}", cover.media_type);
                }
                Err(panic) => {
                    panics += 1;
                    eprintln!("{name:<62} {:<14} PANIC {panic}", cover.media_type);
                }
            }
        }
    }
    for (cell, target) in [MAC_CELL, PHONE_CELL].into_iter().enumerate() {
        let used = &memory[cell];
        let peaks: Vec<usize> = used.iter().map(|u| u.peak).collect();
        eprintln!(
            "corpus covers at {}×{}: peak per decode mean {:.1} MB, max {:.1} MB; large allocations {:.1} MB in all, {:.1} MB a decode",
            target.width,
            target.height,
            mb(peaks.iter().sum::<usize>()) / peaks.len().max(1) as f64,
            mb(peaks.iter().copied().max().unwrap_or(0)),
            mb(used.iter().map(|u| u.large).sum()),
            mb(used.iter().map(|u| u.large).sum::<usize>()) / used.len().max(1) as f64,
        );
    }
    let mean_drift = drifts.iter().map(|d| d.mean).sum::<f64>() / drifts.len().max(1) as f64;
    let worst_drift = drifts.iter().map(|d| d.mean).fold(0.0, f64::max);
    if !drifts.is_empty() {
        eprintln!(
            "corpus covers against a whole decode ({} JPEG decodes): max {}, mean {:.2} (worst {:.2}), {:.2} % of channels over 2 (worst {:.2} %)",
            drifts.len(),
            drifts.iter().map(|d| d.max).max().unwrap_or(0),
            drifts.iter().map(|d| d.mean).sum::<f64>() / drifts.len() as f64,
            drifts.iter().map(|d| d.mean).fold(0.0, f64::max),
            drifts.iter().map(|d| d.over_2).sum::<f64>() / drifts.len() as f64 * 100.0,
            drifts.iter().map(|d| d.over_2).fold(0.0, f64::max) * 100.0,
        );
    }
    panic::set_hook(quiet);
    eprintln!(
        "corpus covers: {} books, {coverless} without a cover, {decoded} decodes, {errors} errors, {panics} panics or oversize, the slowest {slowest:.1} ms, in {:.1} s",
        books.len(),
        start.elapsed().as_secs_f64()
    );
    assert_eq!(
        panics, 0,
        "a cover panicked or came out larger than its box (listed above)"
    );
    // A JPEG cover decoded at a reduced scale (#197) stays within resampling noise of the whole
    // decode: on the corpus at #197, 1.13 levels a colour channel on average, the worst cover
    // (pg-16's cloth weave at the Mac's cell) 6.98, none of it visible side by side at 3× zoom.
    // A crop sampled half a pixel off read 4.03 and 18.7.
    assert!(
        mean_drift <= 2.0 && worst_drift <= 10.0,
        "covers drifted from a whole decode: mean {mean_drift:.2}, worst {worst_drift:.2} (listed above)"
    );
}

/// How far a cover decoded at a reduced scale (#197) is from the same cover decoded whole, per
/// colour channel: the largest difference, the mean, and the share over 2.
#[derive(Clone, Copy)]
struct Drift {
    max: u8,
    mean: f64,
    over_2: f64,
}

/// For a JPEG cover, how far `raster` is from the whole image's decode put through the same fill:
/// the JPEG decoded at full size (upright) and handed over as a lossless PNG, which is shrunk from
/// its full size. What's left is the reduced IDCT's doing. `None` for any other format.
fn whole_jpeg_drift(bytes: &[u8], raster: &ook_layout::Raster, target: ook_layout::ImageBox) -> Option<Drift> {
    use image::ImageDecoder;
    if image::guess_format(bytes).ok()? != image::ImageFormat::Jpeg {
        return None;
    }
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut whole = image::DynamicImage::from_decoder(decoder).ok()?;
    whole.apply_orientation(orientation);
    let mut png = std::io::Cursor::new(Vec::new());
    whole.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let reference = decode_image_filling(png.get_ref(), None, target).ok()?;
    if (reference.width, reference.height) != (raster.width, raster.height) {
        return Some(Drift {
            max: 255,
            mean: 255.0,
            over_2: 1.0,
        });
    }
    // The colour channels: a JPEG's alpha is always opaque.
    let diffs: Vec<u8> = reference
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(raster.rgba.as_chunks::<4>().0)
        .flat_map(|(a, b)| (0..3).map(move |i| a[i].abs_diff(b[i])))
        .collect();
    Some(Drift {
        max: diffs.iter().copied().max().unwrap_or(0),
        mean: diffs.iter().map(|&d| f64::from(d)).sum::<f64>() / diffs.len() as f64,
        over_2: diffs.iter().filter(|&&d| d > 2).count() as f64 / diffs.len() as f64,
    })
}

/// `bytes` in MiB, as #186's probes print them.
fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1 << 20) as f64
}

/// An engine made for `book`, its fonts registered (#183), and how each source went.
fn book_engine(book: &StylesheetCache<Publication>) -> (ReaderEngine, Vec<FontLoad>) {
    let mut engine = ReaderEngine::new();
    let loads = engine.register_book_fonts(&BookFonts::of(book), book);
    (engine, loads)
}

fn sweep_book(path: &Path) -> BookReport {
    let start = Instant::now();
    let mut report = BookReport {
        name: path.file_stem().unwrap().to_string_lossy().into_owned(),
        documents: 0,
        skipped: Vec::new(),
        failures: Vec::new(),
        time: Duration::ZERO,
        image_pages: 0,
        slowest_image_page: None,
        fonts: Vec::new(),
        missing: BTreeMap::new(),
        face_missing: Default::default(),
        kept: Vec::new(),
    };
    match Publication::open(path) {
        Err(e) => report.failures.push(format!("open: {e}")),
        Ok(publication) => {
            // As the book view has it: each stylesheet read once per book.
            let publication = StylesheetCache::new(publication);
            // One engine per book, as the book view has it: a book's fonts never reach another's.
            let mut engine = match catch(|| book_engine(&publication)) {
                Ok((engine, loads)) => {
                    report.fonts = loads;
                    engine
                }
                Err(panic) => {
                    report.failures.push(format!("fonts: PANIC {panic}"));
                    return report;
                }
            };
            for (i, href) in publication.spine().iter().enumerate() {
                report.documents += 1;
                report.kept.push(0);
                let Some(bytes) = publication.content_document(i) else {
                    report.failures.push(format!("spine {i} {href}: unreadable"));
                    continue;
                };
                let document = ContentDocument { href, bytes: &bytes };
                match catch(|| sweep_document(document, &publication, &mut engine)) {
                    Ok(Ok((drawn, missing, face_missing, kept))) => {
                        report.kept[i] = kept;
                        for (c, n) in missing {
                            *report.missing.entry(c).or_default() += n;
                        }
                        for (into, missing) in report.face_missing.iter_mut().zip(face_missing) {
                            for (c, n) in missing {
                                *into.entry(c).or_default() += n;
                            }
                        }
                        report.image_pages += drawn.len();
                        for (time, page) in drawn {
                            if report.slowest_image_page.as_ref().is_none_or(|(t, _)| time > *t) {
                                report.slowest_image_page = Some((time, format!("spine {i} {href} {page}")));
                            }
                        }
                    }
                    Ok(Err(Outcome::Skipped(why))) => report.skipped.push(format!("spine {i} {href}: {why}")),
                    Ok(Err(Outcome::Failed(why))) => report.failures.push(format!("spine {i} {href}: {why}")),
                    Err(panic) => {
                        report.failures.push(format!("spine {i} {href}: PANIC {panic}"));
                        // A panic can leave the engine's caches half-updated.
                        engine = book_engine(&publication).0;
                    }
                }
            }
        }
    }
    report.time = start.elapsed();
    report
}

/// What a document's sweep gives: how long each page drawn with images took and which it was,
/// its missing glyphs, under Publisher and under each chosen face, and the bytes of its kept
/// blocks.
type Swept = (Vec<(Duration, String)>, Missing, [Missing; 4], usize);

enum Outcome {
    Skipped(String),
    Failed(String),
}

/// Lays `document` out at every viewport and checks the invariants on each layout and across
/// each pair, then rasterizes each layout's first and last page and every page with an image:
/// returns how long each of those took, and which page it was; and the first layout's missing
/// glyphs; and the bytes of its kept blocks. A `.notdef` (glyph 0) drawn at either is a failure:
/// a missing glyph draws the placeholder. Both layouts are restyles of one parse and cascade
/// (#204). Then it's restyled at the first viewport under each chosen face (#205), for their
/// missing glyphs (a `.notdef` there fails too), and last at 125 % under Publisher, which must
/// equal a fresh layout: a restyle across a font change and a size change.
fn sweep_document(
    document: ContentDocument<'_>,
    resources: &dyn ResourceResolver,
    engine: &mut ReaderEngine,
) -> Result<Swept, Outcome> {
    let settings = Typography::default();
    let blocks = engine.blocks(document, resources, &settings).map_err(layout_error)?;
    let mut styled = engine.style(document, resources).map_err(layout_error)?;
    let chapters: Vec<Chapter> = VIEWPORTS
        .iter()
        .map(|&viewport| engine.restyle(&mut styled, &settings, viewport))
        .collect();
    let mut face_missing: [Missing; 4] = Default::default();
    for (choice, missing) in CHOSEN_FACES.iter().zip(&mut face_missing) {
        let under = Typography {
            font_family: *choice,
            ..settings
        };
        let chapter = engine.restyle(&mut styled, &under, VIEWPORTS[0]);
        if let Some(i) = (chapter.pages().iter()).position(|p| p.runs.iter().flat_map(|r| &r.glyphs).any(|g| g.id == 0))
        {
            return Err(Outcome::Failed(format!(
                "draws no `.notdef` under {choice:?}: page {} does",
                i + 1
            )));
        }
        *missing = chapter.missing_glyphs();
    }
    let larger = Typography {
        font_size: 125,
        ..settings
    };
    let restyled = engine.restyle(&mut styled, &larger, VIEWPORTS[0]);
    let fresh = engine
        .paginate(document, resources, &larger, VIEWPORTS[0])
        .map_err(layout_error)?;
    if format!("{:?}", restyled.pages()) != format!("{:?}", fresh.pages()) {
        return Err(Outcome::Failed(format!(
            "restyled_layout_equals_fresh_layout at 125 %: {} pages restyled, {} fresh, or a page differs",
            restyled.pages().len(),
            fresh.pages().len()
        )));
    }

    let failed = |viewport: &Viewport, invariant: &str, why: String| {
        Outcome::Failed(format!("{invariant} at {}×{}: {why}", viewport.width, viewport.height))
    };
    let mut cx = RasterContext::new();
    let mut drawn = Vec::new();
    for (chapter, viewport) in chapters.iter().zip(&VIEWPORTS) {
        invariants::page_of_anchor_of_is_identity(chapter)
            .map_err(|why| failed(viewport, "page_of_anchor_of_is_identity", why))?;
        invariants::pages_tile_the_chapter(chapter, &blocks)
            .map_err(|why| failed(viewport, "pages_tile_the_chapter", why))?;
        invariants::heading_levels_are_the_blocks(chapter, &blocks)
            .map_err(|why| failed(viewport, "heading_levels_are_the_blocks", why))?;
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
        if let Some(i) = pages
            .iter()
            .position(|p| p.runs.iter().flat_map(|r| &r.glyphs).any(|g| g.id == 0))
        {
            return Err(failed(viewport, "draws no `.notdef`", format!("page {} does", i + 1)));
        }
        let last = pages.len() - 1;
        for (i, page) in pages.iter().enumerate() {
            let images = !page.images.is_empty();
            if !(images || i == 0 || i == last) {
                continue;
            }
            let t = Instant::now();
            raster(page, 2.0, Theme::Day, &mut cx, resources);
            if images {
                let at = format!("page {} at {}×{}", i + 1, viewport.width, viewport.height);
                drawn.push((t.elapsed(), format!("{at} ({} images)", page.images.len())));
            }
        }
    }
    let missing = chapters[0].missing_glyphs();
    // The chapters share the kept index: weighed once they're gone.
    drop((chapters, restyled));
    Ok((drawn, missing, face_missing, weigh(styled)))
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

/// Every corpus book is counted as the book counter counts it (#361, ADR-0008) at the two
/// viewports, without a panic: each book's time and pages are printed, with the slowest book and
/// the slowest chapter named at the end, to read against #359 §1 (the corpus's 69 books took
/// 21.4 s on an M1 Pro under load; flag a book over twice its reading there).
#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_count_every_book() {
    let books = corpus_books();
    let quiet = quiet_panics();
    let (mut total, mut pages_total) = (Duration::ZERO, 0u64);
    let mut slowest_book = (Duration::ZERO, String::new());
    let mut slowest_chapter = (Duration::ZERO, String::new());
    let mut panics = Vec::new();
    for book in &books {
        let name = book.file_stem().unwrap().to_string_lossy().into_owned();
        if Publication::open(book).is_err() {
            eprintln!("{name:<62} doesn't open");
            continue;
        }
        for viewport in VIEWPORTS {
            // A fresh cache per viewport, as each count in the app has: a kept one would read
            // each stylesheet once for both.
            let publication = StylesheetCache::new(Publication::open(book).expect("it opened above"));
            let key = LayoutKey {
                typography: Typography::default(),
                viewport,
                scale: 2.0,
                font_set: 0,
            };
            // Each chapter's time: from the question before it to the question before the next.
            let mut chapter_times: Vec<Duration> = Vec::new();
            let mut last = Instant::now();
            let start = last;
            let toc = toc_targets(&publication);
            let counted = catch(|| {
                let mut engine = ReaderEngine::new();
                engine.register_book_fonts(&BookFonts::of(&publication), &publication);
                last = Instant::now();
                let counts = count_pages(&mut engine, &publication, &key, &toc, |_| {
                    chapter_times.push(last.elapsed());
                    last = Instant::now();
                    true
                });
                chapter_times.push(last.elapsed());
                // The first entry is the time before the first chapter (nothing).
                counts
            });
            let took = start.elapsed();
            match counted {
                Ok(Some(counts)) => {
                    let pages: u32 = counts.pages.iter().sum();
                    total += took;
                    pages_total += u64::from(pages);
                    eprintln!(
                        "{name:<62} {}×{}: {pages:>5} pages, {:>4} ToC entries, in {:>7.1} ms",
                        viewport.width,
                        viewport.height,
                        toc.len(),
                        took.as_secs_f64() * 1e3
                    );
                    if took > slowest_book.0 {
                        slowest_book = (took, format!("{name} at {}×{}", viewport.width, viewport.height));
                    }
                    // Entry i + 1 is chapter i's time.
                    if let Some((i, &t)) = chapter_times[1..].iter().enumerate().max_by_key(|(_, t)| **t)
                        && t > slowest_chapter.0
                    {
                        let href = publication.spine().get(i).cloned().unwrap_or_default();
                        slowest_chapter = (t, format!("{name} {href} at {}×{}", viewport.width, viewport.height));
                    }
                }
                Ok(None) => unreachable!("nothing cancels the count"),
                Err(panic) => {
                    eprintln!("{name:<62} {}×{}: PANICKED: {panic}", viewport.width, viewport.height);
                    panics.push(name.clone());
                }
            }
        }
    }
    panic::set_hook(quiet);
    eprintln!(
        "counted {} books at two viewports: {pages_total} pages in {:.1} s; slowest book {} ({:.2} s); slowest chapter {} ({:.0} ms)",
        books.len(),
        total.as_secs_f64(),
        slowest_book.1,
        slowest_book.0.as_secs_f64(),
        slowest_chapter.1,
        slowest_chapter.0.as_secs_f64() * 1e3
    );
    assert!(panics.is_empty(), "counting panicked on: {panics:?}");
}

/// The counter's count is the pages the book view's worker lays out, for every corpus book and
/// both viewports (#361): the evidence the debug cross-check's `debug_assert!` relies on. The
/// worker's way is each chapter styled once, restyled under the other viewport first (a resize)
/// and then under the key, in an engine of its own with the book's fonts. Prints each book that
/// disagrees, chapter by chapter, and fails on any.
///
/// Every ToC entry's counted page (`Count::toc`) is checked against where its jump lands too
/// (#376): `Chapter::target_page` on the worker's chapter, the same chapter the page counts come
/// from.
#[test]
#[ignore = "corpus sweep: run with `just corpus`"]
fn corpus_count_matches_the_worker() {
    let books = corpus_books();
    let quiet = quiet_panics();
    let key = |viewport| LayoutKey {
        typography: Typography::default(),
        viewport,
        scale: 2.0,
        font_set: 0,
    };
    let (mut disagreements, mut entries) = (0, 0);
    for book in &books {
        let name = book.file_stem().unwrap().to_string_lossy().into_owned();
        if Publication::open(book).is_err() {
            continue;
        }
        for (at, viewport) in VIEWPORTS.into_iter().enumerate() {
            let (key, before) = (key(viewport), key(VIEWPORTS[1 - at]));
            let counted = catch(|| {
                let publication = StylesheetCache::new(Publication::open(book).unwrap());
                let mut engine = ReaderEngine::new();
                engine.register_book_fonts(&BookFonts::of(&publication), &publication);
                let toc = toc_targets(&publication);
                let counted = count_pages(&mut engine, &publication, &key, &toc, |_| true).expect("not cancelled");
                let (counts, toc_counts) = (counted.pages, counted.toc);
                let mut worker = ReaderEngine::new();
                worker.register_book_fonts(&BookFonts::of(&publication), &publication);
                // Each spine item's pages, and the page the worker's chapter jumps to for every ToC
                // entry naming it (`Chapter::target_page`, the navigator's own rule, #374 §1).
                let mut laid_toc = vec![0u32; toc.len()];
                let laid: Vec<u32> = (0..publication.spine().len())
                    .map(|i| {
                        let bytes = publication.content_document(i).unwrap_or_default();
                        let document = ContentDocument {
                            href: &publication.spine()[i],
                            bytes: &bytes,
                        };
                        let mut styled = worker.style_or_failed(document, &publication);
                        worker.restyle(&mut styled, &before.typography, before.viewport);
                        let chapter = worker.restyle(&mut styled, &key.typography, key.viewport);
                        for (page, target) in laid_toc.iter_mut().zip(&toc) {
                            if target.spine_index == i {
                                *page = chapter.target_page(target.fragment.as_deref()) as u32;
                            }
                        }
                        chapter.pages().len() as u32
                    })
                    .collect();
                (counts, laid, toc_counts, laid_toc)
            });
            match counted {
                Ok((counts, laid, toc_counts, laid_toc)) if counts == laid && toc_counts == laid_toc => {
                    entries += toc_counts.len();
                }
                Ok((counts, laid, toc_counts, laid_toc)) => {
                    disagreements += 1;
                    let mut chapters: Vec<_> = (0..counts.len())
                        .filter(|&i| counts[i] != laid[i])
                        .map(|i| format!("spine {i}: counted {} laid {}", counts[i], laid[i]))
                        .collect();
                    chapters.extend(
                        (0..toc_counts.len().max(laid_toc.len()))
                            .filter(|&i| toc_counts.get(i) != laid_toc.get(i))
                            .map(|i| {
                                format!(
                                    "ToC entry {i}: counted page {:?} jump lands on {:?}",
                                    toc_counts.get(i),
                                    laid_toc.get(i)
                                )
                            }),
                    );
                    eprintln!(
                        "{name} at {}×{}: {}",
                        viewport.width,
                        viewport.height,
                        chapters.join("; ")
                    );
                }
                Err(panic) => {
                    disagreements += 1;
                    eprintln!("{name} at {}×{}: PANICKED: {panic}", viewport.width, viewport.height);
                }
            }
        }
    }
    panic::set_hook(quiet);
    eprintln!(
        "counted and laid out {} books at two viewports, {entries} ToC entries' pages checked: {disagreements} disagreements",
        books.len()
    );
    assert_eq!(disagreements, 0, "the counter and the worker disagree");
}

/// The ToC's targets, in entry order: what the book view gives its counter (#375).
fn toc_targets(publication: &Publication) -> Vec<ook_core::LinkTarget> {
    publication.toc().iter().map(|e| e.target.clone()).collect()
}
