//! The line text of every page (#21 Q3): greedy pagination of whole chapters.

use crate::support;

use ook_layout::ContentDocument;
use support::{VIEWPORT, chapter, chapter_with, dump_pages, fixture};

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

#[test]
fn lists_and_blockquote() {
    let chapter = chapter(&fixture("lists-and-blockquote.xhtml"), VIEWPORT);
    support::snapshot!("lists_and_blockquote", dump_pages(chapter.pages()));
}

#[test]
fn table() {
    let chapter = chapter(&fixture("table.xhtml"), VIEWPORT);
    support::snapshot!("table", dump_pages(chapter.pages()));
}

#[test]
fn breaks() {
    let chapter = chapter(&fixture("breaks.xhtml"), VIEWPORT);
    support::snapshot!("breaks", dump_pages(chapter.pages()));
}

#[test]
fn widows_orphans() {
    let chapter = chapter(&fixture("widows-orphans.xhtml"), VIEWPORT);
    support::snapshot!("widows_orphans", dump_pages(chapter.pages()));
}

#[test]
fn inline() {
    let chapter = chapter(&fixture("inline.xhtml"), VIEWPORT);
    support::snapshot!("inline", dump_pages(chapter.pages()));
}

#[test]
fn time_machine_chapter_1() {
    let d = support::time_machine_chapter_1();
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    support::snapshot!("time_machine_chapter_1", dump_pages(chapter.pages()));
}

#[test]
fn media_supports() {
    let (bytes, folder) = support::media_supports();
    let document = ContentDocument {
        href: support::MEDIA_SUPPORTS_HREF,
        bytes: &bytes,
    };
    let chapter = chapter_with(document, &folder, VIEWPORT);
    support::snapshot!("media_supports", dump_pages(chapter.pages()));
}

#[test]
fn sloppy_epub2() {
    let d = support::sloppy_epub2();
    let chapter = chapter_with(d.document(), &d.book, VIEWPORT);
    support::snapshot!("sloppy_epub2", dump_pages(chapter.pages()));
}
