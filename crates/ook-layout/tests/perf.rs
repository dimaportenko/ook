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
    let mut pages = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        pages = engine
            .paginate(doc(&bytes), &NoResources, &ReadingSettings::default(), VIEWPORT)
            .unwrap();
        times.push(t.elapsed());
    }

    let mut cx = RasterContext::new();
    let raster_ms: Vec<f64> = pages
        .iter()
        .map(|p| {
            let t = Instant::now();
            raster(p, 2.0, Theme::Day, &mut cx);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let mean = raster_ms.iter().sum::<f64>() / raster_ms.len() as f64;
    let max = raster_ms.iter().cloned().fold(0.0, f64::max);

    eprintln!(
        "red-headed league: {} pages · fonts {fonts:?} · layout first {:?}, then {:?} · raster per page @2x mean {mean:.1} ms, max {max:.1} ms",
        pages.len(),
        times[0],
        &times[1..],
    );
    assert!(times[0].as_millis() < 200, "first layout took {:?}", times[0]);
}
