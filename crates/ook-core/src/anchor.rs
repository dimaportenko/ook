//! Reading positions (ADR-0003): a spine item plus a text anchor into its content document.

use std::fmt;
use std::str::FromStr;

/// A place in a content document that doesn't depend on layout: the path of element-child
/// indices from `<body>` (0-based, elements only) and an offset into that element's descendant
/// source text. The offset counts Unicode scalar values after entity decoding and before
/// whitespace collapsing. Written `4/2/57:153`; `<body>` itself is the empty path (`:153`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextAnchor {
    pub path: Vec<u32>,
    pub offset: usize,
}

/// Where the reader is in a publication: a spine item and the text anchor of the first char of
/// the page they're on. Only navigation sets it; re-pagination never rewrites it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub spine_index: usize,
    pub anchor: TextAnchor,
}

/// Why a string isn't a text anchor.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a text anchor (`4/2/57:153`): {0:?}")]
pub struct AnchorParseError(String);

impl fmt::Display for TextAnchor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, index) in self.path.iter().enumerate() {
            if i > 0 {
                f.write_str("/")?;
            }
            write!(f, "{index}")?;
        }
        write!(f, ":{}", self.offset)
    }
}

impl FromStr for TextAnchor {
    type Err = AnchorParseError;

    /// Parses the canonical form only: decimal numbers without signs or leading zeros, so a
    /// parsed anchor always writes back the same string.
    fn from_str(s: &str) -> Result<TextAnchor, AnchorParseError> {
        let malformed = || AnchorParseError(s.to_owned());
        let (path, offset) = s.split_once(':').ok_or_else(malformed)?;
        let path = match path {
            "" => Vec::new(),
            path => path
                .split('/')
                .map(|index| number(index).ok_or_else(malformed))
                .collect::<Result<_, _>>()?,
        };
        let offset = number(offset).ok_or_else(malformed)?;
        Ok(TextAnchor { path, offset })
    }
}

/// A canonical decimal number: digits only, no leading zero unless it's `0`, in range.
fn number<T: FromStr>(s: &str) -> Option<T> {
    let canonical = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    canonical.then(|| s.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(path: &[u32], offset: usize) -> TextAnchor {
        TextAnchor {
            path: path.to_vec(),
            offset,
        }
    }

    #[test]
    fn text_anchor_round_trips() {
        for (text, value) in [
            ("4/2/57:153", anchor(&[4, 2, 57], 153)),
            ("0:0", anchor(&[0], 0)),
            // Inline content straight in <body> has the empty path.
            (":12", anchor(&[], 12)),
            ("4294967295:18446744073709551615", anchor(&[u32::MAX], usize::MAX)),
        ] {
            assert_eq!(text.parse::<TextAnchor>(), Ok(value.clone()), "{text}");
            assert_eq!(value.to_string(), text);
        }
    }

    #[test]
    fn text_anchor_rejects_malformed() {
        for text in [
            "",
            ":",
            "4/2/57",
            "4/2/57:",
            "4/2/57:153:1",
            "/4:1",
            "4/:1",
            "4//2:1",
            "a:1",
            "4:x",
            "4:-1",
            "-4:1",
            "+4:1",
            "4:+1",
            "4:1.5",
            " 4:1",
            "4:1 ",
            "4 /2:1",
            "04:1",
            "4:01",
            "4294967296:0",
            "4:18446744073709551616",
            "4/2/57@153",
        ] {
            assert!(text.parse::<TextAnchor>().is_err(), "{text:?} parsed");
        }
    }
}
