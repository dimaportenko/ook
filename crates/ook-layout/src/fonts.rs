//! Book fonts (ADR-0001): bundled faces only, never system fonts, so layout is the same on every
//! OS. Literata sets book text (OFL, `fonts/OFL.txt`); it is also the fallback under the
//! Publisher choice while books' embedded fonts wait for slice 7. IBM Plex Mono (OFL,
//! `fonts/IBMPlexMono-OFL.txt`) sets what the book marks `monospace`: `pre`, `code` and the like
//! (#159, ADR-0002's addendum).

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

const PLEX_MONO: [&[u8]; 4] = [
    include_bytes!("../fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Italic.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Bold.ttf"),
    include_bytes!("../fonts/IBMPlexMono-BoldItalic.ttf"),
];

/// One bundled family: its name as parley knows it, and whether its faces have real small caps.
struct Family {
    name: Arc<str>,
    smcp: bool,
}

/// The fonts book text is set in, and the parley context that holds them.
pub struct FontLibrary {
    pub(crate) cx: FontContext,
    reading: Family,
    mono: Family,
}

impl Default for FontLibrary {
    fn default() -> Self {
        FontLibrary::new()
    }
}

impl FontLibrary {
    /// Literata's and Plex Mono's four faces each, with system fonts off.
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
        let reading = register(&mut cx, &LITERATA);
        let mono = register(&mut cx, &PLEX_MONO);
        FontLibrary { cx, reading, mono }
    }

    /// The family book text is set in.
    pub fn family(&self) -> &str {
        &self.reading.name
    }

    /// The family text marked `monospace` is set in.
    pub fn mono_family(&self) -> &str {
        &self.mono.name
    }

    /// The name of the family for text that is `monospace` or not, shared.
    pub(crate) fn family_name(&self, monospace: bool) -> Arc<str> {
        if monospace {
            self.mono.name.clone()
        } else {
            self.reading.name.clone()
        }
    }

    /// The family for text that is `monospace` or not.
    pub(crate) fn family_for(&self, monospace: bool) -> &str {
        if monospace { self.mono_family() } else { self.family() }
    }

    /// Whether that family has real small caps (the OpenType `smcp` feature): if not, layout
    /// synthesizes them (#159). Read from its regular face; the bundled families' four faces
    /// agree.
    pub(crate) fn has_small_caps(&self, monospace: bool) -> bool {
        if monospace { self.mono.smcp } else { self.reading.smcp }
    }

    /// The width of the body face's hyphen (U+2010) at `size`: what a hyphen at a line's end
    /// hangs into the margin by (#160).
    pub(crate) fn hyphen(&self, size: f32) -> f32 {
        let font = FontRef::from_index(LITERATA[0], 0).expect("Literata Regular parses");
        let glyph = font.charmap().map('\u{2010}');
        font.glyph_metrics(&[]).scale(size).advance_width(glyph)
    }

    /// The width of `0` in the body face at `size`: CSS's `ch`, which line length is set in.
    pub fn ch(&self, size: f32) -> f32 {
        let font = FontRef::from_index(LITERATA[0], 0).expect("Literata Regular parses");
        let glyph = font.charmap().map('0');
        font.glyph_metrics(&[]).scale(size).advance_width(glyph)
    }
}

/// Registers a family's faces; its name and whether its regular face (the first) has `smcp`.
fn register(cx: &mut FontContext, faces: &[&'static [u8]]) -> Family {
    let mut name = None;
    for bytes in faces {
        let registered = cx
            .collection
            .register_fonts(Blob::new(Arc::new(*bytes)), None::<FontInfoOverride<'_>>);
        if name.is_none()
            && let Some((id, _)) = registered.first()
        {
            name = cx.collection.family_name(*id).map(str::to_owned);
        }
    }
    let regular = FontRef::from_index(faces[0], 0).expect("a bundled face parses");
    let smcp = swash::tag_from_bytes(b"smcp");
    Family {
        name: Arc::from(name.expect("a bundled family registers")),
        smcp: regular.features().any(|f| f.tag() == smcp),
    }
}
