//! Timings (#21 Q3): ignored, run in release by `just perf`. They print their numbers.

mod support;

use std::time::Instant;

use ook_core::{ReadingSettings, Theme};
use ook_layout::{BookEngine, NoResources, RasterContext, ReaderEngine, raster};
use support::{VIEWPORT, doc, fixture};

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
