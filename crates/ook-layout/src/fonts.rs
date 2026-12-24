//! Book fonts (ADR-0001): bundled faces and the book's own, never system fonts, so layout is the
//! same on every OS. Literata sets book text (OFL, `fonts/OFL.txt`); IBM Plex Mono (OFL,
//! `fonts/IBMPlexMono-OFL.txt`) sets what the book marks `monospace`: `pre`, `code` and the like
//! (#159, ADR-0002's addendum). The font setting's other faces (#205): Charter (Modern,
//! Bitstream's licence, `fonts/Charter-License.txt`), Source Sans 3 (Sans, OFL,
//! `fonts/SourceSans3-OFL.txt`; also the generic `sans-serif` under Publisher) and Fira Sans
//! (Humanist, OFL, `fonts/FiraSans-OFL.txt`).
//!
//! A book's **embedded fonts** (#183) register into the same collection when the book opens:
//! every `@font-face` of every stylesheet in its manifest ([`FontLibrary::register_book`]), under
//! a name prefixed per book, so a book's "Literata" never shadows the bundled one; and a content
//! document's own `<style>` faces under a name that also carries its href, which only that
//! document sees ([`FontLibrary::register_document`]). An engine is made per book, so its faces
//! live until the book closes.
//!
//! Under the Publisher font choice an element's `font-family` list becomes a font stack in its
//! own order ([`FontLibrary::stack`]), which parley falls back through per character; under a
//! chosen face that face leads it, the book's embedded families after it. Literata and Plex Mono
//! end every stack. A char none of them has is a **missing glyph** (#185): it draws
//! the [`Placeholder`], never the face's blank `.notdef` box.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use icu_properties::CodePointSetData;
use icu_properties::props::DefaultIgnorableCodePoint;
use ook_core::FontFamily;
use parley::FontContext;
use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride, FontStyle, FontWeight, SourceCache};
use swash::FontRef;

use crate::ResourceResolver;
use crate::embedded::{self, BookFonts};
use crate::prepass::FontFaceRule;
use crate::style::{FamilyName, FontFamilies};

static LITERATA: [&[u8]; 4] = [
    include_bytes!("../fonts/Literata-Regular.ttf"),
    include_bytes!("../fonts/Literata-Italic.ttf"),
    include_bytes!("../fonts/Literata-Bold.ttf"),
    include_bytes!("../fonts/Literata-BoldItalic.ttf"),
];

static PLEX_MONO: [&[u8]; 4] = [
    include_bytes!("../fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Italic.ttf"),
    include_bytes!("../fonts/IBMPlexMono-Bold.ttf"),
    include_bytes!("../fonts/IBMPlexMono-BoldItalic.ttf"),
];

/// Modern: Charter, Matthew Butterick's TTFs of the faces Bitstream gave the X Consortium
/// ("Charter 210112", practicaltypography.com/charter.html), under Bitstream's licence.
static CHARTER: [&[u8]; 4] = [
    include_bytes!("../fonts/Charter-Regular.ttf"),
    include_bytes!("../fonts/Charter-Italic.ttf"),
    include_bytes!("../fonts/Charter-Bold.ttf"),
    include_bytes!("../fonts/Charter-BoldItalic.ttf"),
];

/// Sans: Source Sans 3, Adobe's release 3.052R (github.com/adobe-fonts/source-sans).
static SOURCE_SANS: [&[u8]; 4] = [
    include_bytes!("../fonts/SourceSans3-Regular.ttf"),
    include_bytes!("../fonts/SourceSans3-Italic.ttf"),
    include_bytes!("../fonts/SourceSans3-Bold.ttf"),
    include_bytes!("../fonts/SourceSans3-BoldItalic.ttf"),
];

/// Humanist: Fira Sans 4.301 (github.com/bBoxType/FiraSans, the Mozilla family's continuation).
static FIRA_SANS: [&[u8]; 4] = [
    include_bytes!("../fonts/FiraSans-Regular.ttf"),
    include_bytes!("../fonts/FiraSans-Italic.ttf"),
    include_bytes!("../fonts/FiraSans-Bold.ttf"),
    include_bytes!("../fonts/FiraSans-BoldItalic.ttf"),
];

/// The bundled faces `choice` sets a book in, for text drawn outside the page in the reader's
/// faces (the chat panel, decision 13 on #264): the family list to name, as CSS reads one, and the
/// faces to register for it. As on the page, Literata ends the list: a character the chosen face
/// lacks (Charter has no Cyrillic) is set in Literata, as the page's stack sets it (#282's
/// review). Publisher keeps a book's own stacks, which only the book has, so outside the page it's
/// the default reading face, Literata, alone.
pub fn reading_faces(choice: FontFamily) -> (&'static str, Vec<&'static [u8]>) {
    let (family, chosen): (&'static str, Option<&'static [&'static [u8]; 4]>) = match choice {
        FontFamily::Publisher | FontFamily::OldStyle => ("Literata", None),
        FontFamily::Modern => ("Charter, Literata", Some(&CHARTER)),
        FontFamily::Sans => ("Source Sans 3, Literata", Some(&SOURCE_SANS)),
        FontFamily::Humanist => ("Fira Sans, Literata", Some(&FIRA_SANS)),
    };
    let faces = chosen.into_iter().flatten().chain(LITERATA.iter()).copied().collect();
    (family, faces)
}

/// One family as parley knows it: its name; whether each of its faces has real small caps (the
/// OpenType `smcp` feature), else layout synthesizes them (#159), read per face (#205: Source
/// Sans 3's uprights have `smcp`, its italics don't); and, from its regular face, the advances of
/// its `0` (CSS's `ch`) and its hyphen in ems, when it has them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Family {
    pub(crate) name: Arc<str>,
    /// Per face, indexed by `bold as usize + 2 * italic as usize`.
    smcp: [bool; 4],
    zero: Option<f32>,
    hyphen: Option<f32>,
}

impl Family {
    /// Whether the family's face for bold and/or italic text has real small caps.
    pub(crate) fn smcp(&self, bold: bool, italic: bool) -> bool {
        self.smcp[slot(bold, italic)]
    }
}

/// A face's index in [`Family::smcp`].
fn slot(bold: bool, italic: bool) -> usize {
    usize::from(bold) + 2 * usize::from(italic)
}

/// What [`Family`] reads from one face.
#[derive(Clone, Copy, Debug)]
struct FaceInfo {
    smcp: bool,
    zero: Option<f32>,
    hyphen: Option<f32>,
}

/// A face's `smcp`, and the advances of its `0` and its hyphen (U+2010, else `-`, as a drawn
/// hyphen takes it) in ems.
fn read_face(font: &FontRef<'_>) -> FaceInfo {
    let em = f32::from(font.metrics(&[]).units_per_em);
    let charmap = font.charmap();
    let advance = |chars: &[char]| {
        let glyph = chars.iter().map(|&c| charmap.map(c)).find(|&g| g != 0)?;
        (em > 0.0).then(|| font.glyph_metrics(&[]).advance_width(glyph) / em)
    };
    FaceInfo {
        smcp: font.features().any(|f| f.tag() == swash::tag_from_bytes(b"smcp")),
        zero: advance(&['0']),
        hyphen: advance(&['\u{2010}', '-']),
    }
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
    /// The font setting's other faces: Charter, Source Sans 3 and Fira Sans (#205).
    modern: Family,
    sans: Family,
    humanist: Family,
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
    /// Literata's, Plex Mono's, Charter's, Source Sans 3's and Fira Sans's four faces each, with
    /// system fonts off.
    pub fn new() -> FontLibrary {
        // Not `FontContext::new()`: were parley's system-font feature on in this workspace (Rune
        // turned it on until it dropped parley), that would scan the system's fonts.
        let mut cx = FontContext {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: SourceCache::default(),
        };
        let reading = register(&mut cx, &LITERATA);
        let mono = register(&mut cx, &PLEX_MONO);
        let modern = register(&mut cx, &CHARTER);
        let sans = register(&mut cx, &SOURCE_SANS);
        let humanist = register(&mut cx, &FIRA_SANS);
        FontLibrary {
            cx,
            reading,
            mono,
            modern,
            sans,
            humanist,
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

    /// The bundled face a font choice sets the book in (#205); `None` under Publisher, which
    /// keeps the book's own stacks.
    fn chosen(&self, choice: FontFamily) -> Option<&Family> {
        match choice {
            FontFamily::Publisher => None,
            FontFamily::OldStyle => Some(&self.reading),
            FontFamily::Modern => Some(&self.modern),
            FontFamily::Sans => Some(&self.sans),
            FontFamily::Humanist => Some(&self.humanist),
        }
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
        merge(&mut self.book_faces, registered);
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
        merge(&mut families, registered);
        self.document_faces.insert(href.to_owned(), families);
    }

    /// Registers each face's first source that loads, under `prefix` and its family name, with
    /// the rule's weight and style. Returns each registered face and how every source went.
    fn register_faces(
        &mut self,
        prefix: &str,
        faces: &[FontFaceRule],
        resources: &dyn ResourceResolver,
    ) -> (Vec<Registered>, Vec<FontLoad>) {
        // One read and decode per file, however many rules name it.
        let mut loaded: HashMap<&str, Result<Loaded, String>> = HashMap::new();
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
                        let info = FontRef::from_index(&bytes, 0).map(|f| read_face(&f));
                        Ok((Blob::new(Arc::new(bytes)), info))
                    });
                    let (blob, info) = font.as_ref().map_err(Clone::clone)?;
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
                    Ok((Arc::<str>::from(name.as_str()), *info))
                }));
                let error = match attempt {
                    Ok(Ok((name, info))) => {
                        registered.push(Registered {
                            family: face.family.to_lowercase(),
                            name,
                            info: info.unwrap_or(FaceInfo {
                                smcp: false,
                                zero: None,
                                hyphen: None,
                            }),
                            weight: face.weight,
                            italic: face.italic,
                        });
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

    /// The font stack text with `families` (its `font-family`) in content document `document`
    /// is set in under the font choice `choice` (ADR-0002's slice-7 and slice-8 addenda).
    /// Parley sets each character in the first family of it that has the character.
    ///
    /// - **Publisher**, and **monospace text** (a list naming `monospace`) under every choice: the
    ///   list in its order, each family the book embeds (the document's own first) at its place,
    ///   `sans-serif` as Source Sans 3, `monospace` as Plex Mono and every other generic as
    ///   Literata at its place, any other name skipped (#183, #205).
    /// - **A chosen face**: that face first, then the families the book embeds in the list's
    ///   order, as per-character fallback only (#205).
    ///
    /// Literata and Plex Mono end every stack, each family once (so monospace text has Plex
    /// Mono before Literata).
    pub(crate) fn stack(&self, families: &FontFamilies, document: &str, choice: FontFamily) -> Vec<Family> {
        let mut stack: Vec<Family> = Vec::new();
        let mut push = |family: &Family| {
            if !stack.iter().any(|f| f.name == family.name) {
                stack.push(family.clone());
            }
        };
        let chosen = self.chosen(choice).filter(|_| !families.names_monospace());
        if let Some(face) = chosen {
            push(face);
        }
        for family in families.iter() {
            match (family, chosen) {
                (FamilyName::Named(name), _) => {
                    if let Some(face) = self.embedded(document, name) {
                        push(face);
                    }
                }
                (_, Some(_)) => {}
                (FamilyName::Reading, None) => push(&self.reading),
                (FamilyName::Sans, None) => push(&self.sans),
                (FamilyName::Monospace, None) => push(&self.mono),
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

    /// The width of a hyphen at `size` in the body's face (as [`FontLibrary::ch`] finds it),
    /// and never narrower than Literata's: what a hyphen at a line's end hangs into the margin
    /// by (#160). Fira Sans's is wider than Literata's (#205).
    pub(crate) fn hyphen(&self, size: f32, body: &FontFamilies, document: &str, choice: FontFamily) -> f32 {
        let stack = self.stack(body, document, choice);
        let hyphen = stack
            .iter()
            .find_map(|f| f.hyphen)
            .expect("Literata, in every stack, has a hyphen");
        hyphen.max(self.reading.hyphen.expect("Literata has a hyphen")) * size
    }

    /// The width of `0` at `size` in the body's face: the first family of the body's stack (its
    /// `font-family` list `body` in `document`, under `choice`) that has a `0` (#205). That's
    /// CSS's `ch`, which line length is set in: the chosen face, else under Publisher the
    /// book's body font when it embeds one, else Literata.
    pub(crate) fn ch(&self, size: f32, body: &FontFamilies, document: &str, choice: FontFamily) -> f32 {
        let stack = self.stack(body, document, choice);
        let zero = stack.iter().find_map(|f| f.zero);
        zero.expect("Literata, in every stack, has a 0") * size
    }
}

/// A source's font, read once however many rules name it, and what [`Family`] reads from it
/// (`None` when swash can't parse it; whether fontique can is checked as it registers).
type Loaded = (Blob<u8>, Option<FaceInfo>);

/// One `@font-face` face of a book, registered.
struct Registered {
    /// Its family's CSS name, lowercased.
    family: String,
    /// The name it's registered under.
    name: Arc<str>,
    info: FaceInfo,
    weight: u16,
    italic: bool,
}

/// Adds each registered face's family to `families` (by lowercased CSS name): its `smcp` per
/// face, for each of regular, bold, italic and bold italic the face CSS's matching picks (as
/// parley does: the slant first, upright standing in for italic, then the nearest weight), and
/// the `0` and hyphen of its regular face (weight 400, upright), else of its first.
fn merge(families: &mut HashMap<String, Family>, registered: Vec<Registered>) {
    let mut by_family: Vec<(String, Vec<Registered>)> = Vec::new();
    for face in registered {
        match by_family.iter_mut().find(|(f, _)| *f == face.family) {
            Some((_, faces)) => faces.push(face),
            None => by_family.push((face.family.clone(), vec![face])),
        }
    }
    for (family, faces) in by_family {
        if families.contains_key(&family) {
            continue;
        }
        let first = &faces[0];
        let regular = faces.iter().find(|f| f.weight == 400 && !f.italic).unwrap_or(first);
        let smcp = [(false, false), (true, false), (false, true), (true, true)].map(|(bold, italic)| {
            let slanted = faces.iter().any(|f| f.italic == italic);
            let want: i32 = if bold { 700 } else { 400 };
            let face = (faces.iter())
                .filter(|f| !slanted || f.italic == italic)
                // The nearest weight; a tie goes heavier for bold, lighter for regular.
                .min_by_key(|f| {
                    let w = i32::from(f.weight);
                    ((w - want).abs(), if bold { -w } else { w })
                })
                .unwrap_or(first);
            face.info.smcp
        });
        families.insert(
            family,
            Family {
                name: first.name.clone(),
                smcp,
                zero: regular.info.zero,
                hyphen: regular.info.hyphen,
            },
        );
    }
}

/// Registers a family's faces (regular, italic, bold, bold italic, in that order); its name,
/// whether each face has `smcp`, and its regular face's `0` and hyphen widths.
fn register(cx: &mut FontContext, faces: &[&'static [u8]; 4]) -> Family {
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
    // Regular, italic, bold, bold italic, as every bundled family's faces are listed.
    let info = faces.map(|bytes| read_face(&FontRef::from_index(bytes, 0).expect("a bundled face parses")));
    Family {
        name: Arc::from(name.expect("a bundled family registers")),
        smcp: [info[0].smcp, info[2].smcp, info[1].smcp, info[3].smcp],
        zero: info[0].zero,
        hyphen: info[0].hyphen,
    }
}

#[cfg(test)]
mod tests {
    use ook_core::FontFamily;

    use super::{CHARTER, FIRA_SANS, LITERATA, SOURCE_SANS, reading_faces};

    /// Every family `reading_faces` names ends in Literata and hands out all four of its faces
    /// (#282's review round 2): a character the chosen face lacks (Charter has no Cyrillic) is set
    /// in Literata, as the page's stack sets it, so a family that drops it sets Ukrainian in
    /// Rune's sans.
    #[test]
    fn every_reading_family_falls_back_to_literata() {
        for choice in FontFamily::ALL {
            let (family, faces) = reading_faces(choice);
            assert!(
                family == "Literata" || family.ends_with(", Literata"),
                "{choice:?}: {family:?} doesn't end in Literata"
            );
            for literata in &LITERATA {
                assert!(
                    faces.iter().any(|f| std::ptr::eq(*f, *literata)),
                    "{choice:?}: a Literata face is missing"
                );
            }
        }
    }

    /// The bundled faces are linked once (#282's review): `reading_faces` hands out the same bytes
    /// the library registers, not a copy. As `const` arrays each use copied them, which linked the
    /// fonts twice (+4.7 MiB in each app).
    #[test]
    fn reading_faces_share_the_library_s_bytes() {
        let linked: Vec<&[u8]> = [&LITERATA, &CHARTER, &SOURCE_SANS, &FIRA_SANS]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for choice in FontFamily::ALL {
            let (_, handed) = reading_faces(choice);
            for face in handed {
                assert!(
                    linked.iter().any(|l| std::ptr::eq(*l, face)),
                    "{choice:?}: a copy of one of its faces"
                );
            }
        }
    }
}
