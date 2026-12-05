//! The text-anchor invariants (ADR-0003, #13), as properties over the fixtures laid out at
//! viewports 320–1600 × 480–1200 pt, snapped to device pixels at scale 1, 2 or 3, with the font
//! size, line height and margins varied.
//!
//! A plain `cargo test` runs a few cases from a fixed seed, to fit the test budget
//! (CODING_STANDARDS.md); `just soak` runs 4096 (`PROPTEST_CASES`).

mod support;

use std::cell::RefCell;

use ook_core::{ReadingSettings, TextAnchor};
use ook_layout::{BookEngine, Chapter, NoResources, ReaderEngine, Viewport};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use support::{doc, fixture};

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

/// Whether page `page` holds the char `anchor` names: one of its lines comes from that
/// element and covers that offset.
fn holds(chapter: &Chapter, page: usize, anchor: &TextAnchor) -> bool {
    chapter.pages()[page]
        .segments
        .iter()
        .any(|s| *s.path == *anchor.path && s.source.contains(&anchor.offset))
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn page_of_anchor_of_is_identity(name in fixture_name(), layout in layout()) {
        let chapter = lay_out(name, &layout);
        for page in 0..chapter.pages().len() {
            let anchor = chapter.anchor_of(page);
            prop_assert_eq!(chapter.page_of(&anchor), page, "anchor {}", anchor);
        }
    }

    #[test]
    fn anchor_survives_relayout(name in fixture_name(), before in layout(), after in layout()) {
        let (before, after) = (lay_out(name, &before), lay_out(name, &after));
        for page in 0..before.pages().len() {
            let anchor = before.anchor_of(page);
            let landed = after.page_of(&anchor);
            prop_assert!(holds(&after, landed, &anchor), "{} landed on page {} without it", anchor, landed);
        }
    }

    #[test]
    fn pages_tile_the_chapter(name in fixture_name(), layout in layout()) {
        // Every page has text, and the pages' lines, in order, run through every text block's
        // source and text exactly once: nothing skipped, nothing shown twice.
        let chapter = lay_out(name, &layout);
        let blocks = ENGINE.with_borrow(|e| e.blocks(doc(&fixture(name)), &layout.settings)).unwrap();
        let blocks = blocks.text_blocks();
        let mut segments = Vec::new();
        for (i, page) in chapter.pages().iter().enumerate() {
            prop_assert!(!page.segments.is_empty(), "page {} is empty", i);
            segments.extend(page.segments.iter().map(|s| (page, s)));
        }
        let mut next = 0;
        for (i, block) in blocks.iter().enumerate() {
            let mut source = block.source[0];
            let mut text = String::new();
            for &(page, s) in segments[next..].iter().take_while(|(_, s)| s.block == i) {
                prop_assert_eq!(&*s.path, &*block.path);
                prop_assert_eq!(s.source.start, source, "block {} skips or repeats source", i);
                source = s.source.end;
                text.push_str(&page.text[s.text.clone()]);
                next += 1;
            }
            prop_assert_eq!(source, *block.source.last().unwrap(), "block {} ends early", i);
            prop_assert_eq!(text, block.text.replace('\n', ""), "block {}", i);
        }
        prop_assert_eq!(next, segments.len(), "lines from no block");
    }

    #[test]
    fn anchor_serialization_round_trips(name in fixture_name(), layout in layout()) {
        let chapter = lay_out(name, &layout);
        for page in 0..chapter.pages().len() {
            let anchor = chapter.anchor_of(page);
            prop_assert_eq!(anchor.to_string().parse::<TextAnchor>(), Ok(anchor.clone()));
        }
    }
}
