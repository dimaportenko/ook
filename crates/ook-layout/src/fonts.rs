//! Book fonts (ADR-0001): bundled faces only, never system fonts, so layout is the same on every
//! OS. Literata is the only bundled family so far (OFL, `fonts/OFL.txt`); it is also the
//! fallback under the Publisher choice while books' embedded fonts wait for slice 7.

use std::sync::Arc;

use parley::FontContext;
use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride, SourceCache};
use swash::FontRef;

const LITERATA: [&[u8]; 4] = [
    include_bytes!("../fonts/Literata-Regular.ttf"),
    include_bytes!("../fonts/Literata-Italic.ttf"),
    include_bytes!("../fonts/Literata-Bold.ttf"),
    include_bytes!("../fonts/Literata-BoldItalic.ttf"),
];

/// The fonts book text is set in, and the parley context that holds them.
pub struct FontLibrary {
    pub(crate) cx: FontContext,
    family: String,
}

impl Default for FontLibrary {
    fn default() -> Self {
        FontLibrary::new()
    }
}

impl FontLibrary {
    /// Literata's four faces, with system fonts off.
    pub fn new() -> FontLibrary {
        // Not `FontContext::new()`: Rune turns on parley's system-font feature in this
        // workspace, and that would scan the system's fonts.
        let mut cx = FontContext {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: SourceCache::default(),
        };
        let mut family = None;
        for bytes in LITERATA {
            let registered = cx
                .collection
                .register_fonts(Blob::new(Arc::new(bytes)), None::<FontInfoOverride<'_>>);
            if family.is_none()
                && let Some((id, _)) = registered.first()
            {
                family = cx.collection.family_name(*id).map(str::to_owned);
            }
        }
        FontLibrary {
            cx,
            family: family.expect("Literata registers a family"),
        }
    }

    /// The family book text is set in.
    pub fn family(&self) -> &str {
        &self.family
    }

    /// The width of `0` in the body face at `size`: CSS's `ch`, which line length is set in.
    pub fn ch(&self, size: f32) -> f32 {
        let font = FontRef::from_index(LITERATA[0], 0).expect("Literata Regular parses");
        let glyph = font.charmap().map('0');
        font.glyph_metrics(&[]).scale(size).advance_width(glyph)
    }
}
