//! Shared by the `ook-layout` test binaries: the fixtures laid out the one way the snapshots and
//! goldens fix (default reading settings on a 600×860 pt page).

#![allow(dead_code)]

use ook_core::ReadingSettings;
use ook_layout::{BlockTree, BookEngine, Chapter, ContentDocument, NoResources, Page, ReaderEngine, Viewport};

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

pub fn chapter(bytes: &[u8], viewport: Viewport) -> Chapter {
    ReaderEngine::new()
        .paginate(doc(bytes), &NoResources, &ReadingSettings::default(), viewport)
        .expect("the document parses")
}

/// Each page's lines under a `--- page N` header, each after its anchor segment (the source
/// element's path and the line's range in its source text): what the `pages__*` snapshots
/// review.
pub fn dump_pages(pages: &[Page]) -> String {
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        out.push_str(&format!("--- page {}\n", i + 1));
        assert_eq!(page.lines().count(), page.segments.len(), "one segment per line");
        for (line, s) in page.lines().zip(&page.segments) {
            assert_eq!(line, &page.text[s.text.clone()]);
            let path: Vec<String> = s.path.iter().map(u32::to_string).collect();
            let segment = format!("{}:{}..{}", path.join("/"), s.source.start, s.source.end);
            out.push_str(format!("{segment:<16} {line}").trim_end());
            out.push('\n');
        }
    }
    out
}
