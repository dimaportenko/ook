//! The block tree with computed styles (#21 Q3): container and text blocks, the RS defaults
//! cascaded, the reading settings applied on the reader-owned properties.

mod support;

#[test]
fn red_headed_league() {
    let tree = support::blocks(&support::fixture("red-headed-league.xhtml"));
    insta::assert_snapshot!("red_headed_league", tree.to_string());
}

#[test]
fn giant_paragraph() {
    let tree = support::blocks(&support::fixture("giant-paragraph.xhtml"));
    insta::assert_snapshot!("giant_paragraph", tree.to_string());
}
