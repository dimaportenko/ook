//! Shared by the `ook-layout` test binaries: the fixtures laid out the one way the snapshots and
//! goldens fix (default reading settings on a 600×860 pt page).

#![allow(dead_code)]

use ook_core::ReadingSettings;
use ook_layout::{
    BlockTree, BookEngine, Chapter, ContentDocument, ImageBox, NoResources, Page, ReaderEngine, Viewport,
};

pub const VIEWPORT: Viewport = Viewport {
    width: 600.0,
    height: 860.0,
};

/// The library's cover cell in device pixels (#110): a Mac's default 900 pt window has five
/// columns of 160.5 × 241 pt cells, at 2×; an iPhone in portrait two of 171 × 256.5 pt, at 3×.
pub const MAC_CELL: ImageBox = ImageBox::new(321, 482);
pub const PHONE_CELL: ImageBox = ImageBox::new(513, 770);

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(ook_testkit::fixture(name)).unwrap()
}

/// Insta's settings with the snapshots of the checkout the tests run in, found at run time.
/// Insta alone takes them from the compile-time `CARGO_MANIFEST_DIR`, and cargo can reuse a test
/// build from another checkout's `target/`, maybe a removed worktree (#96). Use [`snapshot!`].
pub fn snapshots() -> insta::Settings {
    let mut settings = insta::Settings::clone_current();
    settings.set_snapshot_path(ook_testkit::workspace_root().join("crates/ook-layout/tests/snapshots"));
    settings
}

/// `insta::assert_snapshot!(name, value)` under [`snapshots`]. The workspace's clippy config
/// bans `env!`, which insta's macro expands to, so a raw `insta::assert_snapshot!` fails
/// `just check`; this is the one place it is allowed.
#[allow(unused_macros, reason = "like the rest of support: not every test binary snapshots")]
macro_rules! snapshot {
    ($name:expr, $value:expr $(,)?) => {
        #[allow(
            clippy::disallowed_macros,
            reason = "insta's compile-time path is overridden by `snapshots()`"
        )]
        $crate::support::snapshots().bind(|| insta::assert_snapshot!($name, $value));
    };
}
#[allow(unused_imports, reason = "as above")]
pub(crate) use snapshot;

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

/// The text-anchor invariants (ADR-0003, #13), checked on one layout or a pair: shared by the
/// property tests over the fixtures and the corpus sweep over real books. Each returns what
/// broke.
pub mod invariants {
    use ook_core::TextAnchor;
    use ook_layout::{BlockTree, Chapter};

    /// Every page's anchor leads back to that page.
    pub fn page_of_anchor_of_is_identity(chapter: &Chapter) -> Result<(), String> {
        for page in 0..chapter.pages().len() {
            let anchor = chapter.anchor_of(page);
            let landed = chapter.page_of(&anchor);
            if landed != page {
                return Err(format!("anchor {anchor} of page {page} leads to page {landed}"));
            }
        }
        Ok(())
    }

    /// Every page's anchor, laid out `before`, lands `after` on a page that holds its char.
    pub fn anchor_survives_relayout(before: &Chapter, after: &Chapter) -> Result<(), String> {
        for page in 0..before.pages().len() {
            if before.pages()[page].segments.is_empty() {
                continue; // a chapter with no text: its anchor names no char
            }
            let anchor = before.anchor_of(page);
            let landed = after.page_of(&anchor);
            if !holds(after, landed, &anchor) {
                return Err(format!("{anchor} landed on page {landed} without it"));
            }
        }
        Ok(())
    }

    /// Whether page `page` holds the char `anchor` names: one of its lines comes from that
    /// element and covers that offset.
    fn holds(chapter: &Chapter, page: usize, anchor: &TextAnchor) -> bool {
        chapter.pages()[page]
            .segments
            .iter()
            .any(|s| *s.path == *anchor.path && s.source.contains(&anchor.offset))
    }

    /// Every page has text, and the pages' lines, in order, run through every text block's
    /// source and text exactly once: nothing skipped, nothing shown twice. A chapter with no
    /// text is one empty page.
    pub fn pages_tile_the_chapter(chapter: &Chapter, blocks: &BlockTree) -> Result<(), String> {
        let blocks = blocks.text_blocks();
        if blocks.is_empty() {
            let pages = chapter.pages();
            return match pages {
                [page] if page.segments.is_empty() => Ok(()),
                _ => Err(format!("no text, but {} pages with lines", pages.len())),
            };
        }
        let mut segments = Vec::new();
        for (i, page) in chapter.pages().iter().enumerate() {
            if page.segments.is_empty() {
                return Err(format!("page {i} is empty"));
            }
            segments.extend(page.segments.iter().map(|s| (page, s)));
        }
        let mut next = 0;
        for (i, block) in blocks.iter().enumerate() {
            let mut source = block.source[0];
            let mut text = String::new();
            for &(page, s) in segments[next..].iter().take_while(|(_, s)| s.block == i) {
                if *s.path != *block.path {
                    return Err(format!("block {i}: a line from {:?}, not {:?}", s.path, block.path));
                }
                if s.source.start != source {
                    return Err(format!(
                        "block {i} skips or repeats source at {source}: a line starts at {}",
                        s.source.start
                    ));
                }
                source = s.source.end;
                text.push_str(&page.text[s.text.clone()]);
                next += 1;
            }
            let end = *block.source.last().unwrap();
            if source != end {
                return Err(format!("block {i} ends at {source}, its source at {end}"));
            }
            if text != block.text.replace('\n', "") {
                return Err(format!("block {i}: the lines' text differs from the block's"));
            }
        }
        if next != segments.len() {
            return Err(format!("{} lines from no block", segments.len() - next));
        }
        Ok(())
    }

    /// Every page's anchor serializes and parses back to itself.
    pub fn anchor_serialization_round_trips(chapter: &Chapter) -> Result<(), String> {
        for page in 0..chapter.pages().len() {
            let anchor = chapter.anchor_of(page);
            let parsed = anchor.to_string().parse::<TextAnchor>();
            if parsed.as_ref() != Ok(&anchor) {
                return Err(format!("anchor {anchor:?} of page {page} parses back as {parsed:?}"));
            }
        }
        Ok(())
    }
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
