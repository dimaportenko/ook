//! Hyphenation (#160): where a word may break at a line end. The block builder hands parley a
//! soft hyphen (U+00AD) at each break point, the book's own (`hyphens: manual`, the RS default)
//! and, under `hyphens: auto`, hypher's in the text's language. Parley breaks lines there;
//! `typeset` draws the hyphen. A soft hyphen is never page text, so copy and anchors never see
//! one.

use hypher::Lang;

/// U+00AD SOFT HYPHEN: a break opportunity that shows a hyphen only when a line breaks there.
pub const SOFT_HYPHEN: char = '\u{AD}';

/// The fewest chars a word needs to be hyphenated, and the fewest left on either side of a
/// break (#155's fog). A language's own minimums, where hypher has larger ones (English keeps
/// three at a word's end), win.
const MIN_WORD: usize = 5;
const MIN_FRAGMENT: usize = 2;

/// The XML namespace, of `xml:lang`.
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// The language `element` sets for hyphenation: `None` when it sets none (its parent's holds),
/// `Some(None)` when it names one hypher has no dictionary for. `xml:lang` wins over `lang` on
/// the same element, as XHTML has it.
pub(crate) fn element_language(element: roxmltree::Node<'_, '_>) -> Option<Option<Lang>> {
    let tag = element.attribute((XML, "lang")).or_else(|| element.attribute("lang"))?;
    Some(language(tag))
}

/// The dictionary for a BCP 47 language tag (`en-GB`, `uk`, `de_DE`): its primary subtag's, if
/// hypher has one (the languages `ook-layout`'s `Cargo.toml` turns on). An empty or unknown tag
/// has none. Every language turned on shows a hyphen at a break; hypher's Indic ones don't
/// (`Lang::hyphenation_character`), so turning one on would need a check here.
pub(crate) fn language(tag: &str) -> Option<Lang> {
    let primary = tag.split(['-', '_']).next()?.trim().to_ascii_lowercase();
    let code: [u8; 2] = primary.as_bytes().try_into().ok()?;
    Lang::from_iso(code)
}

/// The byte offsets in `text` where a soft hyphen goes: before each char at which hypher breaks a
/// word whose chars are all hyphenated in one language (`langs` has each char's dictionary, or
/// `None` where it isn't `hyphens: auto`). A word is a run of letters (with their combining
/// marks). A word the book already gave soft hyphens keeps only those, as CSS has it.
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
        if word.len() < MIN_WORD
            || word.iter().any(|&(_, c)| c == SOFT_HYPHEN)
            || langs[start..i].iter().any(|l| *l != Some(lang))
        {
            continue;
        }
        let (left, right) = lang.bounds();
        let from = word[0].0;
        let to = chars.get(i).map_or(text.len(), |&(at, _)| at);
        let mut at = from;
        let mut syllables =
            hypher::hyphenate_bounded(&text[from..to], lang, left.max(MIN_FRAGMENT), right.max(MIN_FRAGMENT));
        if let Some(first) = syllables.next() {
            at += first.len();
        }
        // (A word keeps its combining marks, so hypher sees them; its patterns never break
        // between a letter and its mark.)
        for syllable in syllables {
            out.push(at);
            at += syllable.len();
        }
    }
    out
}
