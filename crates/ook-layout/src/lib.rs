//! The reader-owned book engine (ADR-0001): XHTML content document → styled blocks → typeset →
//! paginated [`Page`]s → RGBA raster. Rune-free and `Send`, so it runs on a worker thread and on
//! Linux CI.
//!
//! ```text
//! bytes ─ entity pre-pass ─ roxmltree ─ cascade (RS defaults) + ReadingSettings ─ blocks
//!       ─ parley lines ─ greedy pages ─ raster (swash)
//! ```

pub mod blocks;
mod fonts;
mod page;
pub mod parse;
mod raster;
pub mod style;
mod typeset;

use ook_core::{Publication, ReadingSettings};
use parley::LayoutContext;

pub use blocks::{Block, BlockTree, ContainerBlock, ElementPath, TextBlock};
pub use fonts::FontLibrary;
pub use page::{Glyph, GlyphRun, Page, Segment};
pub use parse::ParseError;
pub use raster::{Raster, RasterContext, raster};
pub use typeset::{PAGE_GUTTER, Viewport};

use style::{Cascade, ComputedStyle, CssParser, RS_DEFAULTS, Rule, SimpleCss};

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

/// Whatever turns a content document, under the reading settings, into pages (ADR-0001). The
/// seam for a future full-fidelity engine.
pub trait BookEngine {
    fn paginate(
        &mut self,
        document: ContentDocument<'_>,
        resources: &dyn ResourceResolver,
        settings: &ReadingSettings,
        viewport: Viewport,
    ) -> Result<Vec<Page>, LayoutError>;
}

/// The reader-owned engine: parse → blocks → typeset → paginate.
pub struct ReaderEngine {
    fonts: FontLibrary,
    lcx: LayoutContext<()>,
    rs_defaults: Vec<Rule<'static>>,
}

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
        }
    }

    /// The content document's blocks, styled under `settings`.
    pub fn blocks(&self, document: ContentDocument<'_>, settings: &ReadingSettings) -> Result<BlockTree, LayoutError> {
        let text = parse::prepare(document.bytes);
        let doc = parse::parse(&text)?;
        let body = parse::body(&doc)?;
        // Borrow the RS defaults' rules rather than re-parsing them per document.
        let rules = self
            .rs_defaults
            .iter()
            .map(|r| Rule {
                selector: Box::new(Borrowed(&*r.selector)),
                specificity: r.specificity,
                declarations: r.declarations.clone(),
            })
            .collect();
        let cascade = Cascade::new(rules);
        Ok(blocks::build(body, &cascade, &ComputedStyle::root(settings)))
    }

    /// Whether the content document's body has any text to show: a cover or an image wrapper
    /// has none.
    pub fn has_text(&self, document: ContentDocument<'_>) -> bool {
        self.blocks(document, &ReadingSettings::default())
            .is_ok_and(|tree| !tree.text_blocks().is_empty())
    }
}

/// A selector lent from a longer-lived rule.
struct Borrowed<'r>(&'r dyn style::Selector);

impl style::Selector for Borrowed<'_> {
    fn matches(&self, element: style::Element<'_, '_>) -> bool {
        self.0.matches(element)
    }
}

impl BookEngine for ReaderEngine {
    fn paginate(
        &mut self,
        document: ContentDocument<'_>,
        _resources: &dyn ResourceResolver,
        settings: &ReadingSettings,
        viewport: Viewport,
    ) -> Result<Vec<Page>, LayoutError> {
        let tree = self.blocks(document, settings)?;
        Ok(typeset::paginate(
            &tree,
            &mut self.fonts,
            &mut self.lcx,
            settings,
            viewport,
        ))
    }
}
