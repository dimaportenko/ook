//! Golden page PNGs at scale 2 in Day colours (#21 Q3): the raster, the bundled face and its
//! colours, which the text snapshots can't see. `OOK_BLESS=1` rewrites them.

mod support;

use ook_core::Theme;
use ook_layout::{RasterContext, raster};
use ook_testkit::{Image, Tolerance, assert_png_golden};
use support::{VIEWPORT, chapter, fixture};

fn check(fixture_name: &str, page: usize, golden: &str) {
    let chapter = chapter(&fixture(fixture_name), VIEWPORT);
    let r = raster(&chapter.pages()[page - 1], 2.0, Theme::Day, &mut RasterContext::new());
    let path = format!("{}/tests/golden/{golden}", env!("CARGO_MANIFEST_DIR"));
    assert_png_golden(path, &Image::new(r.width, r.height, r.rgba), Tolerance::default());
}

#[test]
fn red_headed_league_p1_day() {
    check("red-headed-league.xhtml", 1, "red_headed_league_p1_day.png");
}

#[test]
fn giant_paragraph_p3_day() {
    check("giant-paragraph.xhtml", 3, "giant_paragraph_p3_day.png");
}
