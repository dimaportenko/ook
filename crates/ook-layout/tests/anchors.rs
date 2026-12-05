//! The text-anchor invariants (ADR-0003, #13), as properties over the fixtures laid out at
//! viewports 320–1600 × 480–1200 pt, snapped to device pixels at scale 1, 2 or 3, with the font
//! size, line height and margins varied.
//!
//! A plain `cargo test` runs a few cases from a fixed seed, to fit the test budget
//! (CODING_STANDARDS.md); `just soak` runs 4096 (`PROPTEST_CASES`).

mod support;

use std::cell::RefCell;

use ook_core::ReadingSettings;
use ook_layout::{BookEngine, Chapter, NoResources, ReaderEngine, Viewport};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestCaseError};
use support::{doc, fixture, invariants};

/// Cases per property in a plain `cargo test`.
const CASES: u32 = 16;

fn config() -> Config {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(CASES);
    Config {
        cases,
        rng_seed: RngSeed::Fixed(0x00c0_ffee),
        ..Config::default()
    }
}

const FIXTURES: [&str; 2] = ["red-headed-league.xhtml", "giant-paragraph.xhtml"];

/// One way to lay a chapter out: the window and the reading settings.
#[derive(Clone, Debug)]
struct Layout {
    viewport: Viewport,
    settings: ReadingSettings,
}

fn layout() -> impl Strategy<Value = Layout> {
    (
        1..=3u32,
        320..=1600u32,
        480..=1200u32,
        0..=1000u32,
        0..=1000u32,
        (3..=10u16, 10..=20u16, 2..=8u16),
    )
        .prop_map(|(scale, w, h, dw, dh, (size, line, margins))| {
            // A window is a whole number of device pixels, so at scale 2 and 3 its size in
            // points is often fractional.
            let px = |pt: u32, frac: u32| (pt * scale + frac * scale / 1000) as f32 / scale as f32;
            Layout {
                viewport: Viewport {
                    width: px(w, dw),
                    height: px(h, dh),
                },
                settings: ReadingSettings {
                    font_size: size * 25,
                    line_height: line * 10,
                    page_margins: margins * 25,
                    ..ReadingSettings::default()
                },
            }
        })
}

fn fixture_name() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&FIXTURES[..])
}

thread_local! {
    // One engine per test thread: building the font library for every case costs more than
    // laying the chapter out.
    static ENGINE: RefCell<ReaderEngine> = RefCell::new(ReaderEngine::new());
}

fn lay_out(name: &str, layout: &Layout) -> Chapter {
    let bytes = fixture(name);
    ENGINE.with_borrow_mut(|engine| {
        engine
            .paginate(doc(&bytes), &NoResources, &layout.settings, layout.viewport)
            .expect("the fixture parses")
    })
}

/// An invariant's verdict, as a property-test result.
fn verdict(check: Result<(), String>) -> Result<(), TestCaseError> {
    check.map_err(TestCaseError::fail)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn page_of_anchor_of_is_identity(name in fixture_name(), layout in layout()) {
        verdict(invariants::page_of_anchor_of_is_identity(&lay_out(name, &layout)))?;
    }

    #[test]
    fn anchor_survives_relayout(name in fixture_name(), before in layout(), after in layout()) {
        verdict(invariants::anchor_survives_relayout(&lay_out(name, &before), &lay_out(name, &after)))?;
    }

    #[test]
    fn pages_tile_the_chapter(name in fixture_name(), layout in layout()) {
        let chapter = lay_out(name, &layout);
        let blocks = ENGINE.with_borrow(|e| e.blocks(doc(&fixture(name)), &layout.settings)).unwrap();
        verdict(invariants::pages_tile_the_chapter(&chapter, &blocks))?;
    }

    #[test]
    fn anchor_serialization_round_trips(name in fixture_name(), layout in layout()) {
        verdict(invariants::anchor_serialization_round_trips(&lay_out(name, &layout)))?;
    }
}
