//! Hyphenation (#160): where a word may break at a line end. The block builder hands parley a
//! soft hyphen (U+00AD) at each break point, the book's own (`hyphens: manual`, the RS default)
//! and, under `hyphens: auto`, hypher's in the text's language. Parley breaks lines there;
//! `typeset` draws the hyphen. A soft hyphen is never page text, so copy and anchors never see
//! one.

use hypher::Lang;

/// U+00AD SOFT HYPHEN: a break opportunity that shows a hyphen only when a line breaks there.
pub const SOFT_HYPHEN: char = '\u{AD}';

/// The fewest letters a word needs to be hyphenated (its combining marks don't count), and the
/// fewest left on either side of a break (#155's fog). A language's own minimums, where hypher has larger ones (English keeps
/// three at a word's end), win.
const MIN_WORD: usize = 5;
const MIN_FRAGMENT: usize = 2;

/// The XML namespace, of `xml:lang`.
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// A hyphenation dictionary, by its ISO 639-1 code (`en`): one hypher has (see [`language`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dictionary([u8; 2]);

impl Dictionary {
    pub(crate) fn lang(self) -> Lang {
        Lang::from_iso(self.0).expect("a Dictionary is one hypher has")
    }
}

impl std::fmt::Display for Dictionary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(std::str::from_utf8(&self.0).unwrap_or("??"))
    }
}

/// The dictionary `element` sets: `None` when it sets no language (its parent's holds),
/// `Some(None)` when it names one hypher has no dictionary for. `xml:lang` wins over `lang` on
/// the same element, as XHTML has it.
pub(crate) fn element_language(element: roxmltree::Node<'_, '_>) -> Option<Option<Dictionary>> {
    Some(language(declared_tag(element)?))
}

/// The language tag `element` declares as written: `xml:lang`, else `lang`. `None` when it
/// declares none. Read by [`element_language`] (the hyphenation dictionary) and by a chapter's
/// language spans (Speak's voice, slice 16).
pub(crate) fn declared_tag<'a>(element: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    element.attribute((XML, "lang")).or_else(|| element.attribute("lang"))
}

/// The dictionary for a BCP 47 language tag (`en-GB`, `uk`, `de_DE`): its primary subtag's, if
/// hypher has one (the languages `ook-layout`'s `Cargo.toml` turns on). An empty or unknown tag
/// has none. Every language turned on shows a hyphen at a break; hypher's Indic ones don't
/// (`Lang::hyphenation_character`), so turning one on would need a check here.
pub(crate) fn language(tag: &str) -> Option<Dictionary> {
    let primary = tag.split(['-', '_']).next()?.trim().to_ascii_lowercase();
    let code: [u8; 2] = primary.as_bytes().try_into().ok()?;
    Lang::from_iso(code).map(|_| Dictionary(code))
}

/// The byte offsets in `text` where a soft hyphen goes: before each char at which hypher breaks a
/// word whose chars are all hyphenated in one language (`langs` has each char's dictionary, or
/// `None` where it isn't `hyphens: auto`). A word is a run of letters with their combining marks.
/// A word the book already gave soft hyphens keeps only those, as CSS has it.
///
/// hypher sees the word without its combining marks, so a mark (a Russian stress accent) never
/// splits a syllable or gets a break before it: a break before a mark would leave the mark on
/// the line's end, where Unicode's line breaking (LB9) holds it to the soft hyphen, so the line
/// breaks after it with no hyphen drawn and the next starts with a bare letter. A break goes
/// before the letter after the marks.
pub(crate) fn break_points(text: &str, langs: &[Option<Lang>]) -> Vec<usize> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    debug_assert_eq!(chars.len(), langs.len(), "a dictionary per char");
    let in_word = |c: char| c.is_alphabetic() || crate::text::extends(c) || c == SOFT_HYPHEN;
    let mut i = 0;
    while i < chars.len() {
        if !in_word(chars[i].1) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && in_word(chars[i].1) {
            i += 1;
        }
        let word = &chars[start..i];
        let Some(lang) = langs[start] else { continue };
        if word.iter().any(|&(_, c)| c == SOFT_HYPHEN) || langs[start..i].iter().any(|l| *l != Some(lang)) {
            continue;
        }
        // The letters, and where each is in `text`.
        let letters: Vec<(usize, char)> = word
            .iter()
            .copied()
            .filter(|&(_, c)| !crate::text::extends(c))
            .collect();
        if letters.len() < MIN_WORD {
            continue;
        }
        let bare: String = letters.iter().map(|&(_, c)| c).collect();
        let (left, right) = lang.bounds();
        let syllables = hypher::hyphenate_bounded(&bare, lang, left.max(MIN_FRAGMENT), right.max(MIN_FRAGMENT));
        let mut letter = 0;
        for (n, syllable) in syllables.enumerate() {
            if n > 0 {
                out.push(letters[letter].0);
            }
            letter += syllable.chars().count();
        }
    }
    out
}
