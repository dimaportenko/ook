//! Timings (#21 Q3): ignored, run in release by `just perf`. They print their numbers.

use crate::support;

use std::time::{Duration, Instant};

use ook_core::{Publication, Theme, Typography};
use ook_layout::{
    BookEngine, BookFonts, ContentDocument, NoResources, RasterContext, ReaderEngine, StylesheetCache,
    decode_image_filling, raster,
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

/// One font-size step (100 → 125 %, then back, five times) restyling `fixture`'s spine document
/// `href` from its kept blocks (#204, ADR-0002), against a fresh layout (parse, cascade, typeset,
/// paginate) under the same settings: the restyle's whole time and its sub-spans (apply,
/// typeset, paginate), the one-off `style` (parse and cascade) it saves, and the fresh times.
fn restyle_row(name: &str, fixture: &str, href: &str) {
    let d = support::BookDocument::open(fixture, href);
    let book = StylesheetCache::new(d.book);
    let document = ContentDocument {
        href: &d.href,
        bytes: &d.bytes,
    };
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(&book), &book);
    // Warm parley's caches as the book view's first open does.
    engine
        .paginate(document, &book, &Typography::default(), VIEWPORT)
        .unwrap();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let t = Instant::now();
    let mut styled = engine.style(document, &book).unwrap();
    let style = t.elapsed();
    engine.restyle(&mut styled, &Typography::default(), VIEWPORT);
    let parsed = engine.parses();
    let (mut restyles, mut fresh) = (Vec::new(), Vec::new());
    for run in 0..10 {
        let settings = Typography {
            font_size: if run % 2 == 0 { 125 } else { 100 },
            ..Typography::default()
        };
        let t = Instant::now();
        let pages = engine.restyle(&mut styled, &settings, VIEWPORT).pages().len();
        let (whole, spans) = (t.elapsed(), engine.spans());
        restyles.push(format!(
            "{:.1} (apply {:.2} · typeset {:.1} · paginate {:.1}; {pages} pages)",
            ms(whole),
            ms(spans.apply),
            ms(spans.typeset),
            ms(spans.paginate)
        ));
        let t = Instant::now();
        engine.paginate(document, &book, &settings, VIEWPORT).unwrap();
        fresh.push(format!("{:.1}", ms(t.elapsed())));
    }
    assert_eq!(engine.parses(), parsed + 10, "only the fresh layouts parse");
    eprintln!(
        "restyle_{name}: style (parse + cascade, once) {:.1} ms\n  restyle 100 → 125 % and back (ms): {}\n  fresh paginate, same settings (ms): {}",
        ms(style),
        restyles.join(", "),
        fresh.join(" ")
    );
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn restyle_pg1661_spine_3() {
    let book = Publication::open(ook_testkit::fixture("pg1661.epub")).unwrap();
    let href = book.spine()[3].clone();
    restyle_row("pg1661_spine_3", "pg1661.epub", &href);
}

#[test]
#[ignore = "timing: run with `just perf`"]
fn restyle_time_machine_longest_chapter() {
    restyle_row(
        "time_machine_longest_chapter",
        "se-the-time-machine.epub",
        "epub/text/chapter-5.xhtml",
    );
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
