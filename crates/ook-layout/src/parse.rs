//! Reading a content document (#14): an entity pre-pass, then roxmltree with DTDs allowed.

use std::borrow::Cow;

use ook_core::xml::{MAX_DEPTH, TagKind, tags};

/// Why a content document couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("the content document is not well-formed XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("the content document has no <body>")]
    NoBody,
    /// Only elements inside its DTD's entities still nest too deeply once [`prepare`] has
    /// flattened it (#427).
    #[error("the content document nests more than {MAX_DEPTH} elements deep")]
    TooDeep,
}

/// The XML-predefined entities, which the parser decodes itself.
const XML_ENTITIES: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];

/// Rewrites HTML named entities (`&nbsp;`, `&mdash;`, …) as numeric character references, which
/// any XML parser reads. XHTML's DTD declares them, but roxmltree never loads an external DTD,
/// so without this they're undefined entities. The XML-predefined five and unknown names are
/// left alone.
pub fn decode_html_entities(xhtml: &str) -> Cow<'_, str> {
    if !xhtml.contains('&') {
        return Cow::Borrowed(xhtml);
    }
    let mut out = String::with_capacity(xhtml.len());
    let mut rest = xhtml;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let name_len = after.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(after.len());
        let name = &after[..name_len];
        let terminated = after[name_len..].starts_with(';');
        let decoded = (terminated && !name.is_empty() && !XML_ENTITIES.contains(&name))
            .then(|| html_escape::decode_html_entities(&rest[amp..amp + name_len + 2]).into_owned())
            .filter(|d| !d.starts_with('&'));
        match decoded {
            Some(text) => {
                for c in text.chars() {
                    out.push_str(&format!("&#{};", c as u32));
                }
                rest = &after[name_len + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// `xhtml` with no more than [`MAX_DEPTH`] elements open at once (#427): everything that walks a
/// content document recurses as deeply as it nests. An element past that is closed where it opens
/// (`<p id="a">text</p>` becomes `<p id="a"/>text`), so its text, its images and its id are
/// all still there, inside its ancestor at the limit. Text anchors and ids are of the flattened
/// document, the same at every open.
pub fn flatten(xhtml: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let (mut depth, mut copied) = (0usize, 0);
    for (at, kind) in tags(xhtml) {
        match kind {
            TagKind::Open => {
                depth += 1;
                if depth > MAX_DEPTH {
                    out.push_str(&xhtml[copied..at.end - 1]);
                    out.push_str("/>");
                    copied = at.end;
                }
            }
            TagKind::Close => {
                if depth > MAX_DEPTH {
                    out.push_str(&xhtml[copied..at.start]);
                    copied = at.end;
                }
                depth = depth.saturating_sub(1);
            }
            TagKind::Empty => {}
        }
    }
    if copied == 0 {
        return Cow::Borrowed(xhtml);
    }
    out.push_str(&xhtml[copied..]);
    Cow::Owned(out)
}

/// The document's text: UTF-8, without a byte-order mark, with HTML entities made numeric and
/// elements nested too deeply flattened ([`flatten`]).
pub fn prepare(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let text = decode_html_entities(text);
    match flatten(&text) {
        Cow::Borrowed(_) => text.into_owned(),
        Cow::Owned(flat) => {
            log::warn!("a content document nests more than {MAX_DEPTH} elements deep: flattened there");
            flat
        }
    }
}

/// Parses prepared XHTML. DTDs are allowed: every Project Gutenberg book has a DOCTYPE (#14).
pub fn parse(text: &str) -> Result<roxmltree::Document<'_>, ParseError> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)?;
    // One more than `flatten` leaves open: what it closes, and any `<br/>`, is inside the last.
    if depth(&doc) > MAX_DEPTH + 1 {
        return Err(ParseError::TooDeep);
    }
    Ok(doc)
}

/// How deeply `doc`'s elements nest, its DTD's entities expanded.
pub(crate) fn depth(doc: &roxmltree::Document<'_>) -> usize {
    // By node id: a parent comes before its children.
    let mut depths: Vec<usize> = Vec::new();
    for node in doc.descendants() {
        let above = node.parent().map_or(0, |p| depths[p.id().get_usize()]);
        depths.push(above + usize::from(node.is_element()));
    }
    depths.into_iter().max().unwrap_or(0)
}

/// The document's `<body>`.
pub fn body<'a, 'input>(doc: &'a roxmltree::Document<'input>) -> Result<roxmltree::Node<'a, 'input>, ParseError> {
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name().eq_ignore_ascii_case("body"))
        .ok_or(ParseError::NoBody)
}
