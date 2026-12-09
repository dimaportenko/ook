//! The line text of every page (#21 Q3): greedy pagination of whole chapters.

use crate::support;

use support::{VIEWPORT, chapter, dump_pages, fixture};

#[test]
fn red_headed_league() {
    let chapter = chapter(&fixture("red-headed-league.xhtml"), VIEWPORT);
    support::snapshot!("red_headed_league", dump_pages(chapter.pages()));
}

#[test]
fn giant_paragraph() {
    let chapter = chapter(&fixture("giant-paragraph.xhtml"), VIEWPORT);
    support::snapshot!("giant_paragraph", dump_pages(chapter.pages()));
}
