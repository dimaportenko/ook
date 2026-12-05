//! Shared by the `ook-layout` test binaries: the fixtures laid out the one way the snapshots and
//! goldens fix (default reading settings on a 600×860 pt page).

#![allow(dead_code)]

use ook_core::ReadingSettings;
use ook_layout::{BlockTree, BookEngine, ContentDocument, NoResources, Page, ReaderEngine, Viewport};

pub const VIEWPORT: Viewport = Viewport {
    width: 600.0,
    height: 860.0,
};

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(ook_testkit::fixture(name)).unwrap()
}

pub fn doc(bytes: &[u8]) -> ContentDocument<'_> {
    ContentDocument {
        href: "test.xhtml",
        bytes,
    }
}

pub fn blocks(bytes: &[u8]) -> BlockTree {
    ReaderEngine::new()
        .blocks(doc(bytes), &ReadingSettings::default())
        .expect("the document parses")
}

pub fn pages(bytes: &[u8], viewport: Viewport) -> Vec<Page> {
    ReaderEngine::new()
        .paginate(doc(bytes), &NoResources, &ReadingSettings::default(), viewport)
        .expect("the document parses")
}

/// Each page's lines under a `--- page N` header: what the `pages__*` snapshots review.
pub fn dump_pages(pages: &[Page]) -> String {
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        out.push_str(&format!("--- page {}\n", i + 1));
        for line in page.lines() {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out
}
