//! The reader-owned book engine (ADR-0001): XHTML content document → styled blocks → typeset →
//! paginated [`Page`]s → RGBA raster. Rune-free and `Send`, so it runs on a worker thread and on
//! Linux. [`decode_image`] decodes a cover or a book image to the size it's drawn.
//!
//! ```text
//! bytes ─ entity pre-pass ─ roxmltree ─ cascade (RS defaults < author) ─ blocks ┐ style
//!       ┌────────────────────────────────────────────────────────────────────────┘
//!       └ apply(Typography) ─ parley lines ─ greedy pages                          restyle
//!       ─ raster (swash)
//! ```
//!
//! The cascade knows nothing of the reading settings (ADR-0002's #204 addendum): [`ReaderEngine::style`]
//! parses and cascades a content document once, and [`ReaderEngine::restyle`] lays the
//! [`StyledDocument`] out under any settings and viewport, writing the settings into its styles
//! first. [`BookEngine::paginate`] is the two in a row.

pub mod blocks;
mod cache;
mod chapter;
mod count;
mod embedded;
mod fonts;
mod hyphenate;
mod image;
mod packed;
mod page;
pub mod parse;
pub mod prepass;
mod raster;
mod sheets;
mod shrink;
pub mod style;
mod svg;
mod text;
mod typeset;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ook_core::{Publication, Typography};
use parley::LayoutContext;

pub use blocks::{
    Block, BlockTree, ContainerBlock, ElementPath, Image, InlineImage, LinkSpan, LinkTarget, ReplacedBlock, TextBlock,
};
pub use cache::{ChapterCache, LayoutKey};
pub use chapter::{Chapter, LanguageSpan};
pub use count::{Count, count_pages};
#[cfg(feature = "testing")]
pub use embedded::PANICS_THE_FONT_LOADER;
pub use embedded::{BookFonts, MAX_FONT_BYTES};
pub use fonts::{FontLibrary, FontLoad, reading_faces};
pub use hyphenate::{Dictionary, SOFT_HYPHEN};
#[cfg(feature = "testing")]
pub use image::PANICS_THE_DECODER;
pub use image::{ImageBox, ImageError, ImageInfo, MAX_CROP, decode_image, decode_image_filling};
pub use packed::PackedRaster;
pub use page::{Glyph, GlyphRun, ImageSource, LinkFragment, LinkRegion, Page, PageImage, Segment};
pub use parse::ParseError;
pub use raster::{Raster, RasterContext, raster};
pub use sheets::{Stylesheet, StylesheetCache};
pub use typeset::{PAGE_GUTTER, Viewport};

use style::{Cascade, CssParser, RS_DEFAULTS, Rule, SimpleCss};

/// A content document to lay out: its zip path and its bytes.
#[derive(Clone, Copy, Debug)]
pub struct ContentDocument<'a> {
    pub href: &'a str,
    pub bytes: &'a [u8],
}

/// The rest of the publication, for what a content document refers to (stylesheets, images and
/// fonts, from slice 6 on).
pub trait ResourceResolver {
    /// The bytes of the file at zip path `href`.
    fn resource(&self, href: &str) -> Option<Vec<u8>>;

    /// The stylesheet at zip path `href`, read and pre-passed; `None` (with a warning) when
    /// there's no such file. Read afresh on every call: wrap a publication in a
    /// [`StylesheetCache`] to read each sheet once.
    fn stylesheet(&self, href: &str) -> Option<Arc<Stylesheet>> {
        let Some(bytes) = self.resource(href) else {
            log::warn!("stylesheet {href} is missing: skipped");
            return None;
        };
        Some(Arc::new(Stylesheet::read(href, &bytes)))
    }

    /// The image at zip path `href`, its size read from its header (#182); `None` (with a
    /// warning) when there's no such file or its size can't be read. Read afresh on every call:
    /// a [`StylesheetCache`] reads each image's once.
    fn image(&self, href: &str) -> Option<ImageInfo> {
        let Some(bytes) = self.resource(href) else {
            log::warn!("image {href} is missing: laid out as nothing");
            return None;
        };
        ImageInfo::read(href, &bytes)
    }
}

impl ResourceResolver for Publication {
    fn resource(&self, href: &str) -> Option<Vec<u8>> {
        Publication::resource(self, href).map(|r| r.bytes)
    }
}

/// Resolves nothing: for a content document on its own.
pub struct NoResources;

impl ResourceResolver for NoResources {
    fn resource(&self, _href: &str) -> Option<Vec<u8>> {
        None
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error(transparent)]
    Parse(#[from] ParseError),
}

/// Whatever turns a content document, under the reading settings, into pages (ADR-0001): a
/// [`Chapter`], which also maps between its pages and text anchors. The seam for a future
/// full-fidelity engine.
pub trait BookEngine {
    fn paginate(
        &mut self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
        settings: &Typography,
        viewport: Viewport,
    ) -> Result<Chapter, LayoutError>;
}

/// The reader-owned engine: parse → blocks → typeset → paginate.
pub struct ReaderEngine {
    fonts: FontLibrary,
    lcx: LayoutContext<()>,
    rs_defaults: Vec<Rule<'static>>,
    /// How many content documents this engine has parsed (#174).
    parses: AtomicU64,
    /// The content documents whose missing glyphs have been logged (debug builds, #185).
    logged_missing: HashSet<String>,
    /// How long the last restyle's steps took.
    spans: Spans,
}

/// A content document parsed and cascaded without the reading settings (ADR-0002, #204): its
/// settings-free styled blocks, its elements' index and its headings. [`ReaderEngine::restyle`]
/// lays it out under any settings and viewport without parsing it again; it writes the
/// settings into its styles each time, so it's only ever read by one restyle at a time.
#[derive(Debug)]
pub struct StyledDocument {
    href: String,
    tree: BlockTree,
    index: Arc<chapter::Index>,
    headings: Arc<[Option<u32>]>,
}

impl StyledDocument {
    /// The content document's zip path.
    pub fn href(&self) -> &str {
        &self.href
    }
}

/// How long each step of the last [`ReaderEngine::restyle`] took (#204's `restyle_*` rows):
/// writing the settings into the styles, shaping and breaking the lines, and filling the pages.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spans {
    pub apply: Duration,
    pub typeset: Duration,
    pub paginate: Duration,
}

// The engine is shared by reference across threads (#174's review): keep it `Sync`.
const _: fn() = || {
    fn sync<T: Sync>() {}
    sync::<ReaderEngine>();
};

impl Default for ReaderEngine {
    fn default() -> Self {
        ReaderEngine::new()
    }
}

impl ReaderEngine {
    pub fn new() -> ReaderEngine {
        ReaderEngine {
            fonts: FontLibrary::new(),
            lcx: LayoutContext::new(),
            rs_defaults: SimpleCss.parse(RS_DEFAULTS),
            parses: AtomicU64::new(0),
            logged_missing: HashSet::new(),
            spans: Spans::default(),
        }
    }

    /// Registers the book's embedded fonts (#183): the `@font-face` faces of every stylesheet in
    /// its manifest, read through `resources`, before its first layout. The engine is the
    /// book's: make one per book, so a book's faces never reach another's text. What a chapter
    /// can name is then fixed for the book, whichever chapter is laid out first. Returns how
    /// each source went (a failed one is skipped with a warning; the text falls back).
    pub fn register_book_fonts(&mut self, book: &BookFonts, resources: &dyn ResourceResolver) -> Vec<FontLoad> {
        self.fonts.register_book(book, resources)
    }

    /// How many content documents this engine has parsed: one for each [`blocks`], [`style`] or
    /// [`paginate`] call that got as far as parsing, and none for a [`restyle`] (#204). A caller
    /// that wants a chapter's pages and its heading levels gets both from one `paginate`
    /// ([`Chapter::heading_level`]), so a lay-out costs one parse and one cascade (#174).
    ///
    /// [`blocks`]: ReaderEngine::blocks
    /// [`style`]: ReaderEngine::style
    /// [`restyle`]: ReaderEngine::restyle
    /// [`paginate`]: BookEngine::paginate
    pub fn parses(&self) -> u64 {
        self.parses.load(Ordering::Relaxed)
    }

    /// Logs the chapter's **missing glyphs** (#185), once per content document (a relayout at
    /// another size or setting draws the same chars): the code points a font would have to add.
    fn log_missing(&mut self, href: &str, chapter: &Chapter) {
        let missing = chapter.missing_glyphs();
        if missing.is_empty() || !self.logged_missing.insert(href.to_owned()) {
            return;
        }
        const SHOWN: usize = 20;
        let mut list: Vec<String> = (missing.iter())
            .take(SHOWN)
            .map(|(c, n)| format!("U+{:04X} {c} ×{n}", u32::from(*c)))
            .collect();
        if missing.len() > SHOWN {
            list.push(format!("and {} more", missing.len() - SHOWN));
        }
        log::warn!("{href}: no face has {}: each drawn as a placeholder", list.join(", "));
    }

    /// The content document's blocks, styled by its own stylesheets (from `resources`) under
    /// `settings`: the same blocks [`BookEngine::paginate`] lays out, given the same resources.
    pub fn blocks(
        &self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
        settings: &Typography,
    ) -> Result<BlockTree, LayoutError> {
        self.parses.fetch_add(1, Ordering::Relaxed);
        let mut tree = parse::read(document.bytes, |doc| self.cascade(doc, document.href, resources))??;
        blocks::apply(&mut tree, settings);
        Ok(tree)
    }

    /// Parses and cascades `document` with its own stylesheets (from `resources`), without the
    /// reading settings (#204): what [`ReaderEngine::restyle`] lays out under them, as often as
    /// they change, with no parse. Also registers the document's own `<style>` faces, for it
    /// alone (#183), at its first styling.
    pub fn style(
        &mut self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
    ) -> Result<StyledDocument, LayoutError> {
        self.parses.fetch_add(1, Ordering::Relaxed);
        parse::read(document.bytes, |doc| self.style_parsed(doc, document, resources))?
    }

    fn style_parsed(
        &mut self,
        doc: &roxmltree::Document<'_>,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
    ) -> Result<StyledDocument, LayoutError> {
        let body = parse::body(doc)?;
        let tree = self.cascade(doc, document.href, resources)?;
        let headings = tree.text_blocks().iter().map(|b| b.heading_level()).collect();
        // The document's own `<style>` faces, for it alone (#183): registered at its first
        // layout, under names no other document's stack can reach.
        if !self.fonts.has_document(document.href) {
            let faces = sheets::inline_faces(doc, document.href);
            self.fonts.register_document(document.href, &faces, resources);
        }
        Ok(StyledDocument {
            href: document.href.to_owned(),
            tree,
            index: Arc::new(chapter::Index::of(body)),
            headings,
        })
    }

    /// Lays `styled` out under `settings` at `viewport` (#204): the settings written into its
    /// styles ([`ComputedStyle::apply`](style::ComputedStyle)), then typeset and paginated. No
    /// parse and no cascade; the chapter equals [`BookEngine::paginate`]'s under the same
    /// settings, whatever `styled` was laid out under before (`restyled_layout_equals_fresh_layout`).
    pub fn restyle(&mut self, styled: &mut StyledDocument, settings: &Typography, viewport: Viewport) -> Chapter {
        let start = Instant::now();
        blocks::apply(&mut styled.tree, settings);
        let mut spans = Spans {
            apply: start.elapsed(),
            ..Spans::default()
        };
        let pages = typeset::paginate(
            &styled.tree,
            &mut self.fonts,
            &mut self.lcx,
            settings,
            viewport,
            &styled.href,
            &mut spans,
        );
        self.spans = spans;
        let chapter = Chapter::new(pages, styled.index.clone(), styled.headings.clone());
        if cfg!(debug_assertions) {
            self.log_missing(&styled.href, &chapter);
        }
        chapter
    }

    /// How long each step of the last [`ReaderEngine::restyle`] (or `paginate`) took.
    pub fn spans(&self) -> Spans {
        self.spans
    }

    /// `doc`'s blocks, cascaded with its stylesheets, before the reading settings.
    fn cascade(
        &self,
        doc: &roxmltree::Document<'_>,
        href: &str,
        resources: &dyn ResourceResolver,
    ) -> Result<BlockTree, ParseError> {
        let body = parse::body(doc)?;
        let sheets = sheets::author_sheets(doc, href, resources);
        let author: Vec<Rule<'_>> = sheets.iter().flat_map(|s| SimpleCss.parse(s.css())).collect();
        let cascade = Cascade::new(&self.rs_defaults, &author);
        Ok(blocks::build(body, &cascade, href, resources))
    }
}

impl BookEngine for ReaderEngine {
    fn paginate(
        &mut self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
        settings: &Typography,
        viewport: Viewport,
    ) -> Result<Chapter, LayoutError> {
        let mut styled = self.style(document, resources)?;
        Ok(self.restyle(&mut styled, settings, viewport))
    }
}
