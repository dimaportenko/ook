//! Book fonts (ADR-0001): bundled faces and the book's own, never system fonts, so layout is the
//! same on every OS. Literata sets book text (OFL, `fonts/OFL.txt`); IBM Plex Mono (OFL,
//! `fonts/IBMPlexMono-OFL.txt`) sets what the book marks `monospace`: `pre`, `code` and the like
//! (#159, ADR-0002's addendum).
//!
//! A book's **embedded fonts** (#183) register into the same collection when the book opens:
//! every `@font-face` of every stylesheet in its manifest ([`FontLibrary::register_book`]), under
//! a name prefixed per book, so a book's "Literata" never shadows the bundled one; and a content
//! document's own `<style>` faces under a name that also carries its href, which only that
//! document sees ([`FontLibrary::register_document`]). An engine is made per book, so its faces
//! live until the book closes.
//!
//! Under the Publisher font choice an element's `font-family` list becomes a font stack in its
//! own order ([`FontLibrary::stack`]), which parley falls back through per character; Literata
//! and Plex Mono end every stack. A char none of them has is a **missing glyph** (#185): it draws
//! the [`Placeholder`], never the face's blank `.notdef` box.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use icu_properties::CodePointSetData;
use icu_properties::props::DefaultIgnorableCodePoint;
use parley::FontContext;
use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride, FontStyle, FontWeight, SourceCache};
use swash::FontRef;

use crate::ResourceResolver;
use crate::embedded::{self, BookFonts};
use crate::prepass::FontFaceRule;
use crate::style::{FamilyName, FontFamilies};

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

/// One family as parley knows it: its name, and whether its faces have real small caps (the
/// OpenType `smcp` feature, read from the first face registered), else layout synthesizes them
/// (#159).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Family {
    pub(crate) name: Arc<str>,
    pub(crate) smcp: bool,
}

/// How one `@font-face` source of a book went (#183): what `just corpus` reports per book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontLoad {
    /// The `font-family` it was declared for.
    pub family: String,
    /// Its zip path.
    pub source: String,
    /// Why it was skipped; `None` when it registered.
    pub error: Option<String>,
}

/// What a **missing glyph** draws instead of the face's blank `.notdef` box (#185): U+FFFD
/// REPLACEMENT CHARACTER (`�`) from IBM Plex Mono, so a reader sees that a character is missing
/// and can ask for a font. Literata has no U+FFFD; Plex Mono has it in every face, so the
/// placeholder is set in the Plex face that matches its run's weight and style (regular, bold,
/// italic, bold italic) and sits beside its neighbours.
pub(crate) struct Placeholder {
    /// Plex Mono's faces, indexed by `bold as usize + 2 * italic as usize`.
    faces: [parley::FontData; 4],
    pub(crate) glyph: u32,
    /// Its advance in ems.
    pub(crate) advance: f32,
}

impl Placeholder {
    fn new() -> Placeholder {
        // `PLEX_MONO` is regular, italic, bold, bold italic.
        let font = FontRef::from_index(PLEX_MONO[0], 0).expect("Plex Mono Regular parses");
        let glyph = font.charmap().map('\u{fffd}');
        assert_ne!(glyph, 0, "Plex Mono has U+FFFD");
        let advance = font.glyph_metrics(&[]).advance_width(glyph) / f32::from(font.metrics(&[]).units_per_em);
        let face = |i: usize| parley::FontData::new(Blob::new(Arc::new(PLEX_MONO[i])), 0);
        Placeholder {
            faces: [face(0), face(2), face(1), face(3)],
            glyph: glyph.into(),
            advance,
        }
    }

    /// The Plex Mono face for bold and/or italic text.
    pub(crate) fn face(&self, bold: bool, italic: bool) -> parley::FontData {
        self.faces[usize::from(bold) + 2 * usize::from(italic)].clone()
    }
}

/// Whether `c` is one of Unicode's `Default_Ignorable_Code_Point`s: variation selectors,
/// joiners, the BOM, bidi controls and the like. They draw nothing (the shaper hides them), so
/// one is never a **missing glyph**, even in a cluster with one.
pub(crate) fn is_default_ignorable(c: char) -> bool {
    CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(c)
}

/// The next engine's prefix for its book's faces: two books' families never meet.
static NEXT_BOOK_PREFIX: AtomicU64 = AtomicU64::new(0);

/// The fonts book text is set in, and the parley context that holds them.
pub struct FontLibrary {
    pub(crate) cx: FontContext,
    reading: Family,
    mono: Family,
    pub(crate) placeholder: Placeholder,
    /// The prefix of this book's registered names.
    prefix: String,
    /// What the book's fonts need from the publication (the obfuscation key).
    book: BookFonts,
    /// The manifest stylesheets' families, by CSS family name lowercased.
    book_faces: HashMap<String, Family>,
    /// Each content document's own `<style>` families, by its href, then by family name
    /// lowercased. A document is here once its faces have been registered (even if none were).
    document_faces: HashMap<String, HashMap<String, Family>>,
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
        FontLibrary {
            cx,
            reading,
            mono,
            placeholder: Placeholder::new(),
            prefix: format!("ook-book-{}", NEXT_BOOK_PREFIX.fetch_add(1, Ordering::Relaxed)),
            book: BookFonts::default(),
            book_faces: HashMap::new(),
            document_faces: HashMap::new(),
        }
    }

    /// The family book text is set in.
    pub fn family(&self) -> &str {
        &self.reading.name
    }

    /// The family text marked `monospace` is set in.
    pub fn mono_family(&self) -> &str {
        &self.mono.name
    }

    /// Registers the `@font-face` faces of every stylesheet in the book's manifest (#183), read
    /// through `resources`: what any of its documents can name. Each source that can't be
    /// read, de-obfuscated, decoded or parsed is skipped with a warning, and the next is tried;
    /// a family with none left isn't registered, so it drops out of every stack. Returns how
    /// each source went.
    pub fn register_book(&mut self, book: &BookFonts, resources: &dyn ResourceResolver) -> Vec<FontLoad> {
        self.book = book.clone();
        let faces: Vec<FontFaceRule> = (book.stylesheets.iter())
            .filter_map(|href| resources.stylesheet(href))
            .flat_map(|sheet| sheet.faces().to_vec())
            .collect();
        let prefix = self.prefix.clone();
        let (registered, loads) = self.register_faces(&prefix, &faces, resources);
        for (family, face) in registered {
            self.book_faces.entry(family).or_insert(face);
        }
        loads
    }

    /// Whether content document `href`'s own faces have been registered (even if it had none).
    pub(crate) fn has_document(&self, href: &str) -> bool {
        self.document_faces.contains_key(href)
    }

    /// Registers the faces of the content document `href`'s own `<style>`s, once per document:
    /// under names carrying its href, so only it sees them (#183).
    pub(crate) fn register_document(&mut self, href: &str, faces: &[FontFaceRule], resources: &dyn ResourceResolver) {
        if self.document_faces.contains_key(href) {
            return;
        }
        let prefix = format!("{}/{href}", self.prefix);
        let (registered, _) = self.register_faces(&prefix, faces, resources);
        let mut families = HashMap::new();
        for (family, face) in registered {
            families.entry(family).or_insert(face);
        }
        self.document_faces.insert(href.to_owned(), families);
    }

    /// Registers each face's first source that loads, under `prefix` and its family name, with
    /// the rule's weight and style. Returns each family's first registered face (by its
    /// lowercased CSS name) and how every source went.
    fn register_faces(
        &mut self,
        prefix: &str,
        faces: &[FontFaceRule],
        resources: &dyn ResourceResolver,
    ) -> (Vec<(String, Family)>, Vec<FontLoad>) {
        // One read and decode per file, however many rules name it.
        let mut loaded: HashMap<&str, Result<(Blob<u8>, bool), String>> = HashMap::new();
        let (mut registered, mut loads) = (Vec::new(), Vec::new());
        for face in faces {
            let name = format!("{prefix}:{}", face.family);
            let mut ok = false;
            for source in &face.sources {
                // Each source under its own `catch_unwind` (as each image decode is, #182): a
                // decoder or parser that panics on one font costs that source, never the book.
                let attempt = catch_unwind(AssertUnwindSafe(|| {
                    let font = loaded.entry(source).or_insert_with(|| {
                        let bytes = embedded::load(source, resources, &self.book)?;
                        // Whether it parses is fontique's to say, below.
                        let smcp = FontRef::from_index(&bytes, 0)
                            .is_some_and(|font| font.features().any(|f| f.tag() == swash::tag_from_bytes(b"smcp")));
                        Ok((Blob::new(Arc::new(bytes)), smcp))
                    });
                    let (blob, smcp) = font.as_ref().map_err(Clone::clone)?;
                    let fonts = self.cx.collection.register_fonts(
                        blob.clone(),
                        Some(FontInfoOverride {
                            family_name: Some(&name),
                            weight: Some(FontWeight::new(face.weight as f32)),
                            style: Some(if face.italic {
                                FontStyle::Italic
                            } else {
                                FontStyle::Normal
                            }),
                            ..FontInfoOverride::default()
                        }),
                    );
                    if fonts.is_empty() {
                        return Err("doesn't parse as a font".to_owned());
                    }
                    Ok(Family {
                        name: Arc::from(name.as_str()),
                        smcp: *smcp,
                    })
                }));
                let error = match attempt {
                    Ok(Ok(family)) => {
                        registered.push((face.family.to_lowercase(), family));
                        None
                    }
                    Ok(Err(e)) => Some(e),
                    Err(panic) => {
                        let detail = (panic.downcast_ref::<&str>().map(|s| s.to_string()))
                            .or_else(|| panic.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "no reason given".into());
                        Some(format!("reading it panicked ({detail})"))
                    }
                };
                if let Some(e) = &error {
                    log::warn!("font {source} for \"{}\": {e}: skipped", face.family);
                }
                loads.push(FontLoad {
                    family: face.family.clone(),
                    source: source.clone(),
                    error: error.clone(),
                });
                if error.is_none() {
                    ok = true;
                    break;
                }
            }
            if !ok {
                log::warn!(
                    "font family \"{}\": no source loaded: the reading font sets its text",
                    face.family
                );
            }
        }
        (registered, loads)
    }

    /// The font stack text with `families` (its `font-family`) in content
    /// document `document` is set in, under the Publisher font choice (#183, ADR-0002): the
    /// list in its order, each family the book embeds (the document's own first) at its place,
    /// each generic as the reading font (`monospace` as Plex Mono) at its place, any other name
    /// skipped; then Literata and Plex Mono end it, each family once (so monospace text, whose
    /// list names `monospace`, has Plex Mono first). Parley sets each character in the first
    /// family that has it.
    pub(crate) fn stack(&self, families: &FontFamilies, document: &str) -> Vec<Family> {
        let mut stack: Vec<Family> = Vec::new();
        let mut push = |family: &Family| {
            if !stack.iter().any(|f| f.name == family.name) {
                stack.push(family.clone());
            }
        };
        for family in families.iter() {
            match family {
                FamilyName::Named(name) => {
                    if let Some(face) = self.embedded(document, name) {
                        push(face);
                    }
                }
                FamilyName::Reading => push(&self.reading),
                FamilyName::Monospace => push(&self.mono),
            }
        }
        push(&self.reading);
        push(&self.mono);
        stack
    }

    /// The family `name` names in `document`: one of its own `<style>` faces, else the book's.
    fn embedded(&self, document: &str, name: &str) -> Option<&Family> {
        let key = name.to_lowercase();
        (self.document_faces.get(document))
            .and_then(|faces| faces.get(&key))
            .or_else(|| self.book_faces.get(&key))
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
