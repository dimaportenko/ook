//! A chapter's language spans (slice 16, #387): where each declared language holds in the body's
//! source text, and which hold a selection. A small hand-written document (CC0, written for the
//! test): an English paragraph with a French and a Latin phrase.

use crate::support;
use ook_core::TextAnchor;
use ook_layout::{Chapter, LanguageSpan, Viewport};

const VIEWPORT: Viewport = Viewport {
    width: 390.0,
    height: 844.0,
};

/// The document's body text, by chars: "She said à la mode, then e pluribus unum, and left." The
/// root's language is `lang` without `xml:`; the French phrase has both `xml:lang` and a `lang`
/// that disagrees (`xml:lang` wins); the Latin one has `lang` alone; an inline that repeats its
/// parent's language starts no span; a blank one starts none either.
fn chapter() -> Chapter {
    let doc = r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" lang="en"><head><title>t</title></head><body><p>She said <i xml:lang="fr" lang="de">à la <b>mode</b></i>, then <i lang="la">e pluribus unum</i>, <span xml:lang="en">and</span> <em lang=" ">left</em>.</p></body></html>"#;
    support::chapter(doc.as_bytes(), VIEWPORT)
}

fn span(range: std::ops::Range<usize>, tag: &str) -> LanguageSpan {
    LanguageSpan {
        range,
        tag: tag.to_owned(),
    }
}

fn at(path: &[u32], offset: usize) -> TextAnchor {
    TextAnchor {
        path: path.to_vec(),
        offset,
    }
}

#[test]
fn language_spans_follow_xml_lang() {
    let text = "She said à la mode, then e pluribus unum, and left.";
    let chars = |s: &str| {
        let start = text.find(s).unwrap();
        text[..start].chars().count()..text[..start].chars().count() + s.chars().count()
    };
    let chapter = chapter();
    assert_eq!(
        chapter.language_spans(),
        [
            // The root's `lang`, inherited by the whole body.
            span(0..text.chars().count(), "en"),
            span(chars("à la mode"), "fr"),
            span(chars("e pluribus unum"), "la"),
        ]
    );

    // The phrase alone: French, then the root's English.
    let (i, p) = (&[0u32, 0][..], &[0u32][..]);
    assert_eq!(chapter.languages_of(&at(i, 0), &at(i, 5)), ["fr", "en"]);
    // Inside the `<b>` inside it: still French.
    assert_eq!(
        chapter.languages_of(&at(&[0, 0, 0], 0), &at(&[0, 0, 0], 4)),
        ["fr", "en"]
    );
    // The sentence around it, or a selection that only starts in it: English only.
    assert_eq!(chapter.languages_of(&at(p, 0), &at(p, 7)), ["en"]);
    assert_eq!(chapter.languages_of(&at(i, 3), &at(&[0], 20)), ["en"]);
    // A path the document doesn't have names no language.
    assert!(chapter.languages_of(&at(&[9], 0), &at(&[9], 1)).is_empty());
}
