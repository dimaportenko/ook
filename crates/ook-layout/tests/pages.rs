//! The line text of every page (#21 Q3): greedy pagination of whole chapters.

mod support;

use support::{VIEWPORT, dump_pages, fixture, pages};

#[test]
fn red_headed_league() {
    let pages = pages(&fixture("red-headed-league.xhtml"), VIEWPORT);
    insta::assert_snapshot!("red_headed_league", dump_pages(&pages));
}

#[test]
fn giant_paragraph() {
    let pages = pages(&fixture("giant-paragraph.xhtml"), VIEWPORT);
    insta::assert_snapshot!("giant_paragraph", dump_pages(&pages));
}
