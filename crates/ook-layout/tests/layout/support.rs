//! Shared by the `ook-layout` test modules: the fixtures laid out the one way the snapshots and
//! goldens fix (default reading settings on a 600×860 pt page).

use std::path::PathBuf;

use ook_core::{Publication, Typography};
use ook_layout::{
    BlockTree, BookEngine, BookFonts, Chapter, ContentDocument, GlyphRun, ImageBox, NoResources, Page, ReaderEngine,
    ResourceResolver, Segment, Viewport,
};

pub const VIEWPORT: Viewport = Viewport {
    width: 600.0,
    height: 860.0,
};

/// The library's cover cell in device pixels, as slice 13's grid draws it (#323, `library::grid`):
/// a Mac's default 900 pt window has five columns of 145 × 217.6 pt covers, at 2×; an iPhone 13
/// Pro in portrait (390 pt) two of 168.6 × 253 pt, at 3×. Before slice 13 they were 321 × 482
/// and 513 × 770 (#110).
pub const MAC_CELL: ImageBox = ImageBox::new(290, 435);
pub const PHONE_CELL: ImageBox = ImageBox::new(505, 759);

/// This test binary's allocator: the system's, counting what each thread allocates, so a test can
/// weigh what it holds (#204) or the peak a call reaches (#197). The apps use the system's.
pub mod alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    struct Counting;

    /// An allocation this big or bigger is a "large" one, as #186 counted the cover churn: the
    /// system allocator serves it from its large-allocation region, which keeps it dirty once freed.
    pub const LARGE: usize = 1 << 20;

    thread_local! {
        static LIVE: Cell<isize> = const { Cell::new(0) };
        static PEAK: Cell<isize> = const { Cell::new(0) };
        static LARGE_BYTES: Cell<usize> = const { Cell::new(0) };
    }

    fn count(bytes: isize, large: usize) {
        // Not during the thread's teardown.
        let _ = LIVE.try_with(|live| {
            let now = live.get() + bytes;
            live.set(now);
            let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
        });
        if large >= LARGE {
            let _ = LARGE_BYTES.try_with(|b| b.set(b.get() + large));
        }
    }

    // SAFETY: every call is the system allocator's, with the same arguments.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                count(layout.size() as isize, layout.size());
            }
            p
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(layout) };
            if !p.is_null() {
                count(layout.size() as isize, layout.size());
            }
            p
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) };
            count(-(layout.size() as isize), 0);
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let p = unsafe { System.realloc(ptr, layout, new_size) };
            if !p.is_null() {
                // A grown block is a new one as far as the large region goes.
                let large = if new_size > layout.size() { new_size } else { 0 };
                count(new_size as isize - layout.size() as isize, large);
            }
            p
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// The bytes this thread has live.
    pub fn live() -> isize {
        LIVE.with(Cell::get)
    }

    /// What `f` allocated on this thread: the most it held at once over what was live before it,
    /// and the bytes it asked for in large allocations ([`LARGE`] or more).
    #[derive(Clone, Copy, Debug)]
    pub struct Use {
        pub peak: usize,
        pub large: usize,
    }

    /// `f`'s result and what it allocated on this thread.
    pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Use) {
        let base = live();
        PEAK.with(|p| p.set(base));
        let large = LARGE_BYTES.with(Cell::get);
        let out = f();
        let used = Use {
            peak: (PEAK.with(Cell::get) - base).max(0) as usize,
            large: LARGE_BYTES.with(Cell::get) - large,
        };
        (out, used)
    }
}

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
macro_rules! snapshot {
    ($name:expr, $value:expr $(,)?) => {
        #[allow(
            clippy::disallowed_macros,
            reason = "insta's compile-time path is overridden by `snapshots()`"
        )]
        $crate::support::snapshots().bind(|| insta::assert_snapshot!($name, $value));
    };
}
pub(crate) use snapshot;

pub fn doc(bytes: &[u8]) -> ContentDocument<'_> {
    ContentDocument {
        href: "test.xhtml",
        bytes,
    }
}

pub fn blocks(bytes: &[u8]) -> BlockTree {
    blocks_with(doc(bytes), &NoResources)
}

pub fn chapter(bytes: &[u8], viewport: Viewport) -> Chapter {
    chapter_with(doc(bytes), &NoResources, viewport)
}

/// `document`'s blocks, styled by its stylesheets from `resources`, under default settings.
pub fn blocks_with(document: ContentDocument<'_>, resources: &dyn ResourceResolver) -> BlockTree {
    ReaderEngine::new()
        .blocks(document, resources, &Typography::default())
        .expect("the document parses")
}

/// `document` laid out at `viewport`, styled by its stylesheets from `resources`.
pub fn chapter_with(document: ContentDocument<'_>, resources: &dyn ResourceResolver, viewport: Viewport) -> Chapter {
    ReaderEngine::new()
        .paginate(document, resources, &Typography::default(), viewport)
        .expect("the document parses")
}

/// An engine for `book` as the book view makes one at open: its embedded fonts registered
/// (#183).
pub fn book_engine(book: &Publication) -> ReaderEngine {
    let mut engine = ReaderEngine::new();
    engine.register_book_fonts(&BookFonts::of(book), book);
    engine
}

/// The family name (from its `name` table) of the face `run` is drawn in: "Literata", "IBM Plex
/// Mono", or an embedded face's own name.
pub fn face_of(run: &GlyphRun) -> String {
    let font = swash::FontRef::from_index(run.font.data.data(), run.font.index as usize).expect("a run's font parses");
    (font.localized_strings())
        .find_by_id(swash::StringId::Family, None)
        .map(|s| s.chars().collect())
        .unwrap_or_default()
}

/// Each char of the first line holding `phrase`, with the face it's drawn in (its glyph run's,
/// by source offset: the fixtures' lines collapse no whitespace). A char no run draws (a space
/// at a line's end) is left out.
pub fn faces_in_line(chapter: &Chapter, phrase: &str) -> Vec<(char, String)> {
    for page in chapter.pages() {
        for s in &page.segments {
            if page.text[s.text.clone()].contains(phrase) {
                return faces_of_line(page, s);
            }
        }
    }
    panic!("no line holds {phrase:?}");
}

/// Each char of line `s` of `page`, with the face it's drawn in (as [`faces_in_line`]).
pub fn faces_of_line(page: &Page, s: &Segment) -> Vec<(char, String)> {
    (page.text[s.text.clone()].chars().enumerate())
        .filter_map(|(i, c)| {
            let at = s.source.start + i;
            let run = (page.runs.iter()).find(|r| *r.path == *s.path && r.source.contains(&at))?;
            Some((c, face_of(run)))
        })
        .collect()
}

/// A folder of `fixtures/` as a publication's files: a zip path is a path under it.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn fixture(name: &str) -> Folder {
        Folder(ook_testkit::workspace_root().join("fixtures").join(name))
    }
}

impl ResourceResolver for Folder {
    fn resource(&self, href: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(href)).ok()
    }
}

/// Files held in memory, by zip path: stylesheets for the examples.
pub struct Files(pub Vec<(&'static str, String)>);

impl ResourceResolver for Files {
    fn resource(&self, href: &str) -> Option<Vec<u8>> {
        self.0
            .iter()
            .find(|(path, _)| *path == href)
            .map(|(_, text)| text.clone().into_bytes())
    }
}

/// The slice-6 fixtures (#156), each laid out with its own stylesheets: The Time Machine's
/// first chapter (Standard Ebooks' sheets), `media-supports/` (links, imports and the #14
/// pre-passes) and the sloppy EPUB 2's one chapter.
pub fn time_machine_chapter_1() -> BookDocument {
    BookDocument::open("se-the-time-machine.epub", "epub/text/chapter-1.xhtml")
}

pub fn sloppy_epub2() -> BookDocument {
    BookDocument::open("sloppy-epub2.epub", "OEBPS/Text/Stave1.html")
}

/// `media-supports/`: its chapter's bytes and the folder as its publication.
pub fn media_supports() -> (Vec<u8>, Folder) {
    (
        fixture("media-supports/text/chapter.xhtml"),
        Folder::fixture("media-supports"),
    )
}

pub const MEDIA_SUPPORTS_HREF: &str = "text/chapter.xhtml";

/// A fixture EPUB and the zip path of one of its content documents, laid out with the book's
/// own stylesheets.
pub struct BookDocument {
    pub book: Publication,
    pub href: String,
    pub bytes: Vec<u8>,
}

impl BookDocument {
    pub fn open(fixture: &str, href: &str) -> BookDocument {
        let book = Publication::open(ook_testkit::fixture(fixture)).expect("the fixture opens");
        let index = book
            .spine()
            .iter()
            .position(|h| h == href)
            .expect("the href is in the spine");
        let bytes = book.content_document(index).expect("the spine document reads");
        BookDocument {
            book,
            href: href.to_owned(),
            bytes,
        }
    }

    pub fn document(&self) -> ContentDocument<'_> {
        ContentDocument {
            href: &self.href,
            bytes: &self.bytes,
        }
    }
}

/// The text-anchor invariants (ADR-0003, #13), checked on one layout or a pair: shared by the
/// property tests over the fixtures and the corpus sweep over real books. Each returns what
/// broke.
pub mod invariants {
    use ook_core::TextAnchor;
    use ook_layout::{BlockTree, Chapter, SOFT_HYPHEN};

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
            let p = &before.pages()[page];
            if p.segments.is_empty() && p.images.is_empty() {
                continue; // a chapter with nothing in it: its anchor names nothing
            }
            let anchor = before.anchor_of(page);
            let landed = after.page_of(&anchor);
            if !holds(after, landed, &anchor) {
                return Err(format!("{anchor} landed on page {landed} without it"));
            }
        }
        Ok(())
    }

    /// The chapter's heading levels (#174), which the book view reads in place of a block pass of
    /// its own, are those of `blocks`' text blocks, index for index, and there are none past
    /// them. `blocks` is as in [`pages_tile_the_chapter`].
    pub fn heading_levels_are_the_blocks(chapter: &Chapter, blocks: &BlockTree) -> Result<(), String> {
        let blocks = blocks.text_blocks();
        for (i, block) in blocks.iter().enumerate() {
            let (laid, parsed) = (chapter.heading_level(i), block.heading_level());
            if laid != parsed {
                return Err(format!(
                    "text block {i} <{}>: level {laid:?}, its tag's {parsed:?}",
                    block.tag
                ));
            }
        }
        match chapter.heading_level(blocks.len()) {
            None => Ok(()),
            Some(level) => Err(format!("a level {level} past the last of {} text blocks", blocks.len())),
        }
    }

    /// Whether page `page` holds the char `anchor` names: one of its lines comes from that
    /// element and covers that offset; or the image it names (#182).
    fn holds(chapter: &Chapter, page: usize, anchor: &TextAnchor) -> bool {
        let page = &chapter.pages()[page];
        page.segments
            .iter()
            .any(|s| *s.path == *anchor.path && s.source.contains(&anchor.offset))
            || page.images.iter().any(|i| *i.path == *anchor.path)
    }

    /// Every page has text or a replaced block (#182), and the pages' lines, in order, run through
    /// every text block's source and text exactly once: nothing skipped, nothing shown twice, and
    /// no soft hyphen (#160: a break point, never page text). A chapter with neither is one empty
    /// page.
    ///
    /// `blocks` is `ReaderEngine::blocks` under the resources the chapter was laid out with, and
    /// each line's segment must name its block by that list's index and element: so this also
    /// pins that the two block passes agree (#156).
    pub fn pages_tile_the_chapter(chapter: &Chapter, blocks: &BlockTree) -> Result<(), String> {
        let blocks = blocks.text_blocks();
        let images = chapter.pages().iter().any(|p| !p.images.is_empty());
        if blocks.is_empty() && !images {
            let pages = chapter.pages();
            return match pages {
                [page] if page.segments.is_empty() => Ok(()),
                _ => Err(format!("no text, but {} pages with lines", pages.len())),
            };
        }
        let mut segments = Vec::new();
        for (i, page) in chapter.pages().iter().enumerate() {
            if page.segments.is_empty() && !page.images.iter().any(|im| im.block) {
                return Err(format!("page {i} is empty"));
            }
            if page.text.contains(SOFT_HYPHEN) {
                return Err(format!("page {i}'s text has a soft hyphen"));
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
            if text != block.text.replace(['\n', SOFT_HYPHEN], "") {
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
/// element's path and the line's range in its source text): what the `layout__pages__*` snapshots
/// review. A line that ends in a drawn hyphen (#160), which isn't page text, ends in `‹‐›`.
pub fn dump_pages(pages: &[Page]) -> String {
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        out.push_str(&format!("--- page {}\n", i + 1));
        assert_eq!(page.lines().count(), page.segments.len(), "one segment per line");
        for (line, s) in page.lines().zip(&page.segments) {
            assert_eq!(line, &page.text[s.text.clone()]);
            let path: Vec<String> = s.path.iter().map(u32::to_string).collect();
            let segment = format!("{}:{}..{}", path.join("/"), s.source.start, s.source.end);
            let hyphen = if drawn_hyphen(page, s).is_some() {
                "‹‐›"
            } else {
                ""
            };
            out.push_str(format!("{segment:<16} {line}").trim_end());
            out.push_str(hyphen);
            out.push('\n');
        }
        dump_links(page, &mut out);
        dump_images(page, &mut out);
    }
    out
}

/// The page's images (#182): each one's element path, whether it's a replaced block or inline,
/// its box (whole points), what it draws and its `alt` (#184), if it has one.
fn dump_images(page: &Page, out: &mut String) {
    for image in &page.images {
        let path: Vec<String> = image.path.iter().map(u32::to_string).collect();
        let [x, y, w, h] = image.rect.map(|v| v.round() as i32);
        let kind = if image.block { "block" } else { "inline" };
        let alt = image.alt.as_ref().map_or(String::new(), |alt| format!(" alt {alt:?}"));
        out.push_str(&format!(
            "image {kind} at {} [{x} {y} {w} {h}] {:?}{alt}\n",
            path.join("/"),
            image.source
        ));
    }
}

/// The page's link regions (#181): each one's `href` and `a` path, then each piece's text (or
/// `(image)` for an image's piece, #184) and rect (whole points).
fn dump_links(page: &Page, out: &mut String) {
    for region in &page.links {
        let path: Vec<String> = region.path.iter().map(u32::to_string).collect();
        out.push_str(&format!("link {:?} at {}\n", region.href, path.join("/")));
        for f in &region.fragments {
            let text = f
                .text
                .clone()
                .map_or("(image)".to_owned(), |t| format!("{:?}", &page.text[t]));
            let [x, y, w, h] = f.rect.map(|v| v.round() as i32);
            out.push_str(&format!("  {text} [{x} {y} {w} {h}]\n"));
        }
    }
}

/// The hyphen drawn at the end of line `s` (#160), if one is: a run with no source text (drawn,
/// not the book's), at the source offset where the line ends, on the line's baseline. A list
/// marker, the one other such run, is on its item's first line, at that line's start.
pub fn drawn_hyphen<'p>(page: &'p Page, s: &Segment) -> Option<&'p GlyphRun> {
    let first = page.text[..s.text.start].chars().count();
    let rects = &page.rects[first..first + page.text[s.text.clone()].chars().count()];
    let (top, bottom) = rects
        .iter()
        .fold((f32::MAX, f32::MIN), |(t, b), r| (t.min(r[1]), b.max(r[1] + r[3])));
    page.runs.iter().find(|r| {
        r.source == (s.source.end..s.source.end)
            && *r.path == *s.path
            && r.glyphs.iter().all(|g| g.y > top && g.y < bottom)
    })
}

/// What `f` logs on this thread, one line per record (`LEVEL message`). The test binary's one
/// logger keeps records only for a thread inside `capture_logs`, so tests running in parallel
/// never see each other's.
pub fn capture_logs(f: impl FnOnce()) -> Vec<String> {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&Capture).expect("no other logger in the test binary");
        log::set_max_level(log::LevelFilter::Debug);
    });
    CAPTURED.set(Some(Vec::new()));
    f();
    CAPTURED.take().unwrap_or_default()
}

thread_local! {
    static CAPTURED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        CAPTURED.with_borrow_mut(|logs| {
            if let Some(logs) = logs {
                logs.push(format!("{} {}", record.level(), record.args()));
            }
        });
    }

    fn flush(&self) {}
}
