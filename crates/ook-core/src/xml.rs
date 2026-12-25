//! How deeply a book's XML nests (#427). Reading, laying out and dropping a book recurse as
//! deeply as its elements nest, and a stack overflow closes the app (`catch_unwind` can't catch
//! one), so whatever reads a book's XML checks it here first. [`tags`] scans the text without
//! recursion.

use std::collections::HashMap;
use std::ops::Range;

/// The deepest a book's elements may nest, `<html>` counted. The corpus's deepest chapter is 24
/// deep; the first overflow was at 668 (a debug build, on the 2 MiB stack every worker thread has).
pub const MAX_DEPTH: usize = 128;

/// What a tag does to the nesting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    /// `<p>`
    Open,
    /// `<br/>`
    Empty,
    /// `</p>`
    Close,
}

/// The element tags of `text` in order, each with its byte range. Comments, CDATA, processing
/// instructions and the DOCTYPE are stepped over. Ends at the first construct that isn't closed.
pub fn tags(text: &str) -> impl Iterator<Item = (Range<usize>, TagKind)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at + text[at..].find('<')?;
            let rest = &text[start..];
            let past = |end: &str| rest.find(end).map(|i| start + i + end.len());
            if rest.starts_with("<!--") {
                at = past("-->")?;
            } else if rest.starts_with("<![CDATA[") {
                at = past("]]>")?;
            } else if rest.starts_with("<?") {
                at = past("?>")?;
            } else if rest.starts_with("<!") {
                at = start + doctype_len(rest)?;
            } else {
                at = start + tag_len(rest)?;
                let kind = if rest.starts_with("</") {
                    TagKind::Close
                } else if text[..at].ends_with("/>") {
                    TagKind::Empty
                } else {
                    TagKind::Open
                };
                return Some((start..at, kind));
            }
        }
    })
}

/// The length of the tag `text` starts with: up to its `>`, one in a quoted value aside.
fn tag_len(text: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in text.bytes().enumerate() {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// The length of the DOCTYPE `text` starts with, its internal subset included.
fn doctype_len(text: &str) -> Option<usize> {
    let mut at = 2;
    let mut subset = false;
    loop {
        let rest = &text[at..];
        let b = *rest.as_bytes().first()?;
        at += match b {
            b'"' | b'\'' => rest[1..].find(b as char)? + 2,
            b'<' if rest.starts_with("<!--") => rest.find("-->")? + 3,
            b'<' if rest.starts_with("<?") => rest.find("?>")? + 2,
            b'>' if !subset => return Some(at + 1),
            _ => {
                subset = match b {
                    b'[' => true,
                    b']' => false,
                    _ => subset,
                };
                rest.chars().next()?.len_utf8()
            }
        };
    }
}

/// How deeply the elements of `text` nest.
pub fn depth(text: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    for (_, kind) in tags(text) {
        match kind {
            TagKind::Open => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            TagKind::Empty => deepest = deepest.max(depth + 1),
            TagKind::Close => depth = depth.saturating_sub(1),
        }
    }
    deepest
}

/// The value of `tag`'s attribute `name`, as written.
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag.trim_start_matches('<');
    rest = &rest[rest.find(|c: char| c.is_ascii_whitespace())?..];
    loop {
        let (key, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, after) = after[1..].split_once(quote)?;
        if key.trim() == name {
            return Some(value);
        }
        rest = after;
    }
}

/// Whether the package document `opf` has metadata refining metadata (`refines="#id"`) in a chain
/// longer than [`MAX_DEPTH`], or in a circle.
pub(crate) fn refines_too_deep(opf: &str) -> bool {
    let refines: HashMap<&str, &str> = tags(opf)
        .filter_map(|(at, _)| {
            let tag = &opf[at];
            let refined = attribute(tag, "refines")?.trim().trim_start_matches('#');
            Some((attribute(tag, "id")?.trim(), refined))
        })
        .collect();
    refines.keys().any(|&id| {
        let mut chain = std::iter::successors(Some(id), |id| refines.get(id).copied());
        chain.nth(MAX_DEPTH).is_some()
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn tags_steps_over_what_only_looks_like_one() {
        let text = r#"<?xml version="1.0"?><!DOCTYPE a [<!-- it's ]> --><!ENTITY e "<x>]>"><?p ]>?>]><a t="1>2"><!-- <b> --><![CDATA[<c>]]><d q='"/>'/>é</a>"#;
        let found: Vec<_> = tags(text).map(|(at, kind)| (&text[at], kind)).collect();
        assert_eq!(
            found,
            [
                (r#"<a t="1>2">"#, TagKind::Open),
                (r#"<d q='"/>'/>"#, TagKind::Empty),
                ("</a>", TagKind::Close),
            ]
        );
        assert_eq!(depth(text), 2);
        assert_eq!(depth("<a><b></b><b><c></c></b></a>"), 3);
        assert_eq!(depth("<a><!-- never closed <b><b><b>"), 1);
    }

    #[test]
    fn a_chain_of_refining_metadata_has_a_limit() {
        let chain = |n: usize| -> String {
            (0..n)
                .map(|i| format!("<meta id='m{i}' property=\"p\" refines = \"#m{}\">v</meta>", i + 1))
                .collect()
        };
        assert!(!refines_too_deep(&chain(MAX_DEPTH - 1)));
        assert!(refines_too_deep(&chain(MAX_DEPTH)));
        assert!(refines_too_deep(
            r##"<meta id="a" refines="#b"/><meta id="b" refines="#a"/>"##
        ));
    }
}
