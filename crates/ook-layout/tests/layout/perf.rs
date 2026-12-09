//! Timings (#21 Q3): ignored, run in release by `just perf`. They print their numbers.

use crate::support;

use std::time::Instant;

use ook_core::{Publication, ReadingSettings, Theme};
use ook_layout::{BookEngine, NoResources, RasterContext, ReaderEngine, decode_image_filling, raster};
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
                .paginate(doc(&bytes), &NoResources, &ReadingSettings::default(), VIEWPORT)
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
            raster(p, 2.0, Theme::Day, &mut cx);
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
