//! Timings (#21 Q3): ignored, run in release by `just perf`. They print their numbers.

use crate::support;

use std::time::{Duration, Instant};

use ook_core::{Publication, Theme, Typography};
use ook_layout::{
    BookEngine, BookFonts, ContentDocument, LayoutKey, NoResources, RasterContext, ReaderEngine, StylesheetCache,
    Viewport, count_pages, decode_image_filling, raster,
};
use support::{MAC_CELL, PHONE_CELL, VIEWPORT, doc, fixture};

#[test]
#[ignore = "timing: run with `just perf`"]
fn layout_red_headed_league_under_200ms() {
    let bytes = fixture("red-headed-league.xhtml");
    let t = Instant::now();
    let mut engine = ReaderEngine::new();
    let fonts = t.elapsed();

    // The first layout warms parley's caches; report it and the steady state.
    let mut times = Vec::new();
    let mut chapter = None;
    for _ in 0..5 {
        let t = Instant::now();
        chapter = Some(
            engine
                .paginate(doc(&bytes), &NoResources, &Typography::default(), VIEWPORT)
                .unwrap(),
        );
        times.push(t.elapsed());
    }

    let pages = chapter.expect("laid out").pages().to_vec();
    let mut cx = RasterContext::new();
    let raster_ms: Vec<f64> = pages
        .iter()
        .map(|p| {
            let t = Instant::now();
            raster(p, 2.0, Theme::Day, &mut cx, &NoResources);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let per_page: Vec<String> = raster_ms.iter().map(|ms| format!("{ms:.1}")).collect();

    // Timings gate nothing (shared machines are noisy); the budget is read off the output.
    let budget = if times[0].as_millis() < 200 { "under" } else { "OVER" };
    eprintln!(
        "red-headed league: {} pages · fonts {fonts:?} · layout first {:?} ({budget} the 200 ms budget), then {:?}\n\
         raster per page @2x (ms): {}",
        pages.len(),
        times[0],
        &times[1..],
        per_page.join(" "),
    );
}

/// The Time Machine's longest chapter (`chapter-5.xhtml`, 37 KB) under Standard Ebooks' own
/// stylesheets (#155's budget: under 200 ms on the M1 Pro): `paginate` (parse, author cascade,
/// typeset, paginate), the publication's sheets read once as the book view reads them.
#[test]
#[ignore = "timing: run with `just perf`"]
fn layout_time_machine_longest_chapter() {
    let d = support::BookDocument::open("se-the-time-machine.epub", "epub/text/chapter-5.xhtml");
    let (href, bytes) = (d.href.clone(), d.bytes.clone());
    let book = StylesheetCache::new(d.book);
    let document = ContentDocument {
        href: &href,
        bytes: &bytes,
    };
    let mut engine = ReaderEngine::new();
    let mut times = Vec::new();
    let mut pages = 0;
    for _ in 0..5 {
        let t = Instant::now();
        let chapter = engine
            .paginate(document, &book, &Typography::default(), VIEWPORT)
            .unwrap();
        times.push(t.elapsed());
        pages = chapter.pages().len();
    }
    let budget = if times[0].as_millis() < 200 { "under" } else { "OVER" };
    eprintln!(
        "time machine chapter 5: {pages} pages · layout first {:?} ({budget} the 200 ms budget), then {:?}",
        times[0],
        &times[1..],
    );
}

/// One font-size step (100 → 125 %, then back) restyling the spine document `href` of the EPUB
/// at `path` from its kept blocks (#204, ADR-0002), against a fresh layout (parse, cascade,
/// typeset, paginate) under the same settings and against `style` alone (parse and cascade):
/// medians of 21 interleaved runs, the restyle's sub-spans (apply, typeset, paginate), and what
/// it saves. (#212's review measured it this way.)
fn restyle_row(name: &str, path: std::path::PathBuf, href: &str) {
    let book = StylesheetCache::new(Publication::open(&path).unwrap());
    let index = (book.spine().iter())
        .position(|h| h == href)
        .expect("the href is in the spine");
    let bytes = book.content_document(index).unwrap();
    let document = ContentDocument { href, bytes: &bytes };
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(&book), &book);
    // Warm parley's caches as the book view's first open does.
    engine
        .paginate(document, &book, &Typography::default(), VIEWPORT)
        .unwrap();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut styled = engine.style(document, &book).unwrap();
    let (mut style, mut restyle, mut fresh) = (Vec::new(), Vec::new(), Vec::new());
    let (mut apply, mut typeset, mut paginate) = (Vec::new(), Vec::new(), Vec::new());
    for run in 0..21 {
        let settings = Typography {
            font_size: if run % 2 == 0 { 125 } else { 100 },
            ..Typography::default()
        };
        let t = Instant::now();
        drop(engine.style(document, &book).unwrap());
        style.push(ms(t.elapsed()));
        let parsed = engine.parses();
        let t = Instant::now();
        engine.restyle(&mut styled, &settings, VIEWPORT);
        restyle.push(ms(t.elapsed()));
        assert_eq!(engine.parses(), parsed, "a restyle parsed");
        let spans = engine.spans();
        apply.push(ms(spans.apply));
        typeset.push(ms(spans.typeset));
        paginate.push(ms(spans.paginate));
        let t = Instant::now();
        engine.paginate(document, &book, &settings, VIEWPORT).unwrap();
        fresh.push(ms(t.elapsed()));
    }
    let (r, f) = (median(restyle), median(fresh));
    eprintln!(
        "restyle_{name} (medians of 21, ms): style {:.2} · restyle {r:.2} (apply {:.3} · typeset {:.2} · paginate {:.2}) · fresh {f:.2} · saved {:.2} = {:.0} %",
        median(style),
        median(apply),
        median(typeset),
        median(paginate),
        f - r,
        100.0 * (f - r) / f
    );
}

/// The corpus's `name`.epub (`./corpus` or `OOK_CORPUS`), or `None` with a message.
fn corpus_book(name: &str) -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("OOK_CORPUS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ook_testkit::workspace_root().join("corpus"));
    let path = dir.join(format!("{name}.epub"));
    if !path.exists() {
        eprintln!("restyle: skipped, no {} (run `just corpus`)", path.display());
        return None;
    }
    Some(path)
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn restyle_pg1661_spine_3() {
    let book = Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    let href = book.spine()[3].clone();
    restyle_row("pg1661_spine_3", ook_testkit::fixture("pg1661.epub"), &href);
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn restyle_time_machine_longest_chapter() {
    restyle_row(
        "time_machine_longest_chapter",
        ook_testkit::fixture("se-the-time-machine.epub"),
        "epub/text/chapter-5.xhtml",
    );
}

/// The corpus's long documents: Eliot's `poetry.xhtml` (its longest) and the EPUB 3 spec's
/// spine 5, when the corpus is downloaded.
#[test]
#[ignore = "timing: run with `just perf`"]
fn restyle_corpus_long_documents() {
    if let Some(path) = corpus_book("se-t-s-eliot-poetry") {
        restyle_row("eliot_poetry", path, "epub/text/poetry.xhtml");
    }
    if let Some(path) = corpus_book("idpf-epub30-spec") {
        let href = Publication::open(&path).unwrap().spine()[5].clone();
        restyle_row("epub30_spec_spine_5", path, &href);
    }
}

/// pg1661's cover (a 668×1000 JPEG) decoded to fill the library's cover cell (#110) at the Mac's
/// 2× and the iPhone's 3×. Decoding runs on the library worker, once per book and size.
#[test]
#[ignore = "timing: run with `just perf`"]
fn decode_cover_timing() {
    let book = Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    let cover = book.metadata().cover.expect("pg1661 declares a cover");
    for (scale, target) in [("2×", MAC_CELL), ("3×", PHONE_CELL)] {
        let times: Vec<String> = (0..5)
            .map(|_| {
                let t = Instant::now();
                let raster = decode_image_filling(&cover.bytes, Some(&cover.media_type), target).unwrap();
                std::hint::black_box(raster);
                format!("{:.1}", t.elapsed().as_secs_f64() * 1e3)
            })
            .collect();
        eprintln!(
            "pg1661 cover {} KB at {scale} ({}×{} px box), ms per decode: {}",
            cover.bytes.len() / 1024,
            target.width,
            target.height,
            times.join(" ")
        );
    }
}

/// A whole book's page count (#361, #359 §1) as the book counter does it: a fresh engine with the
/// book's fonts, then `count_pages`, at an iPhone's page (390 × 707 pt) and a Mac window's
/// (1280 × 760 pt), three runs each, printed.
fn count_row(name: &str, path: std::path::PathBuf) {
    let book = StylesheetCache::new(Publication::open(path).unwrap());
    for (label, width, height) in [("phone", 390.0, 707.0), ("mac", 1280.0, 760.0)] {
        let key = LayoutKey {
            typography: Typography::default(),
            viewport: Viewport { width, height },
            scale: 2.0,
            font_set: 0,
        };
        let mut pages = 0;
        let ms: Vec<String> = (0..3)
            .map(|_| {
                let t = Instant::now();
                let mut engine = ReaderEngine::new();
                engine.register_book_fonts(&BookFonts::of(&book), &book);
                let toc: Vec<_> = book.toc().iter().map(|e| e.target.clone()).collect();
                let counts = count_pages(&mut engine, &book, &key, &toc, |_| true).expect("not cancelled");
                let took = t.elapsed();
                pages = counts.pages.iter().sum::<u32>();
                format!("{:.0}", took.as_secs_f64() * 1e3)
            })
            .collect();
        eprintln!(
            "count_book_{name} {label} {width}×{height}: {pages} pages, ms over 3 runs: {}",
            ms.join(" / ")
        );
    }
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn count_book_pg1661() {
    count_row("pg1661", ook_testkit::fixture("pg1661.epub"));
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn count_book_time_machine() {
    count_row("time_machine", ook_testkit::fixture("se-the-time-machine.epub"));
}
