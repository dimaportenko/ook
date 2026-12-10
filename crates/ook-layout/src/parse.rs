//! Reading a content document (#14): an entity pre-pass, then roxmltree with DTDs allowed.

use std::borrow::Cow;

/// Why a content document couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("the content document is not well-formed XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("the content document has no <body>")]
    NoBody,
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

/// The document's text: UTF-8, without a byte-order mark, with HTML entities made numeric.
pub fn prepare(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    decode_html_entities(text).into_owned()
}

/// Parses prepared XHTML. DTDs are allowed: every Project Gutenberg book has a DOCTYPE (#14).
pub fn parse(text: &str) -> Result<roxmltree::Document<'_>, ParseError> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    Ok(roxmltree::Document::parse_with_options(text, options)?)
}

/// The document's `<body>`.
pub fn body<'a, 'input>(doc: &'a roxmltree::Document<'input>) -> Result<roxmltree::Node<'a, 'input>, ParseError> {
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name().eq_ignore_ascii_case("body"))
        .ok_or(ParseError::NoBody)
}
