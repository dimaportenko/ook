//! Reading a content document (#14): an entity pre-pass, then roxmltree with DTDs allowed.

use std::borrow::Cow;

use roxmltree::{Document, Node};

/// The deepest a content document's elements may nest once read, `<html>` counted (#427): everything
/// that walks one recurses as deeply. The corpus's deepest chapter is 24 deep; the first overflow
/// was at 668 (a debug build, on the 2 MiB stack every worker thread has).
pub const MAX_DEPTH: usize = 128;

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

/// Reads the content document in `bytes` and gives it to `then`: UTF-8, without a byte-order mark,
/// with HTML entities made numeric, and flattened if it nests too deeply ([`flatten`]). DTDs are
/// allowed: every Project Gutenberg book has a DOCTYPE (#14).
pub fn read<T>(bytes: &[u8], then: impl FnOnce(&Document<'_>) -> T) -> Result<T, ParseError> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let text = decode_html_entities(text);
    let doc = parse(&text)?;
    let Some(flat) = flatten(&doc) else {
        return Ok(then(&doc));
    };
    log::warn!("a content document nests more than {MAX_DEPTH} elements deep: flattened");
    drop(doc);
    Ok(then(&parse(&flat)?))
}

fn parse(text: &str) -> Result<Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    Document::parse_with_options(text, options)
}

/// `doc` written out again with no more than [`MAX_DEPTH`] elements inside one another, or `None`
/// if it has no more (#427).
///
/// It's the middle that goes: from half the limit down, an element with too much inside it to fit
/// is left empty where it opened (with its id) and where it closed, and what was in it goes beside
/// it. So a wrapper still breaks the text around it as its kind does, and every element with up to
/// half the limit inside it is there whole: paragraphs, links, `<pre>`, `<style>`. An `<svg>` that
/// goes takes what's in it along: its labels aren't the chapter's text. Text anchors and ids are of
/// the flattened document, the same at every open.
fn flatten(doc: &Document<'_>) -> Option<String> {
    // By node id: a parent comes before its children.
    let nodes: Vec<Node<'_, '_>> = doc.descendants().collect();
    let index = |node: Node<'_, '_>| node.id().get_usize();
    // How many elements deep each goes, itself included.
    let mut heights = vec![0usize; nodes.len()];
    for node in nodes.iter().rev() {
        let height = heights[index(*node)] + usize::from(node.is_element());
        heights[index(*node)] = height;
        if let Some(parent) = node.parent() {
            heights[index(parent)] = heights[index(parent)].max(height);
        }
    }
    if heights[0] <= MAX_DEPTH {
        return None;
    }

    enum Step<'a, 'i> {
        /// A node, how many elements are open around it, and the default namespace there.
        Node(Node<'a, 'i>, usize, &'a str),
        Close(&'a str),
        Empty(&'a str),
    }
    let mut out = String::new();
    let mut left = vec![Step::Node(doc.root(), 0, "")];
    while let Some(step) = left.pop() {
        let (node, open, around) = match step {
            Step::Node(node, open, around) => (node, open, around),
            Step::Close(name) => {
                out.extend(["</", name, ">"]);
                continue;
            }
            Step::Empty(name) => {
                out.extend(["<", name, "/>"]);
                continue;
            }
        };
        if node.is_text() {
            escape(node.text().unwrap_or_default(), &mut out);
        }
        let (mut inside, mut namespace) = (open, around);
        if node.is_element() {
            let name = node.tag_name().name();
            let whole = open < MAX_DEPTH / 2 || open + heights[index(node)] <= MAX_DEPTH;
            out.extend(["<", name]);
            if whole {
                inside += 1;
                namespace = node.tag_name().namespace().unwrap_or("");
                if namespace != around {
                    attribute("xmlns", namespace, &mut out);
                }
            }
            for (i, a) in node.attributes().enumerate() {
                match a.namespace() {
                    None if whole || a.name() == "id" => attribute(a.name(), a.value(), &mut out),
                    Some(XML) if whole => attribute(&format!("xml:{}", a.name()), a.value(), &mut out),
                    Some(ns) if whole => {
                        attribute(&format!("xmlns:n{i}"), ns, &mut out);
                        attribute(&format!("n{i}:{}", a.name()), a.value(), &mut out);
                    }
                    _ => {}
                }
            }
            if whole {
                out.push('>');
                left.push(Step::Close(name));
            } else {
                out.push_str("/>");
                if name == "svg" {
                    continue;
                }
                left.push(Step::Empty(name));
            }
        }
        left.extend(node.children().rev().map(|child| Step::Node(child, inside, namespace)));
    }
    Some(out)
}

const XML: &str = "http://www.w3.org/XML/1998/namespace";

fn attribute(name: &str, value: &str, out: &mut String) {
    out.extend([" ", name, "=\""]);
    escape(value, out);
    out.push('"');
}

/// `text` as XML that reads back as the same text, in an element or a quoted attribute.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' | '<' | '>' | '"' | '\r' | '\n' | '\t' => out.push_str(&format!("&#{};", c as u32)),
            c => out.push(c),
        }
    }
}

/// The document's `<body>`.
pub fn body<'a, 'input>(doc: &'a Document<'input>) -> Result<Node<'a, 'input>, ParseError> {
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name().eq_ignore_ascii_case("body"))
        .ok_or(ParseError::NoBody)
}
