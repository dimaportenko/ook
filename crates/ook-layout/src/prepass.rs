//! The stylesheet pre-passes (#14): CSS text in, CSS text out, before simplecss reads it.
//! simplecss skips every at-rule, block and all, so without them a Standard Ebooks title loses
//! whatever it wraps in `@media all` or `@supports`, and an older book written in upper case
//! loses its property names.
//!
//! - `@media` whose query is only `screen` or `all` (or a comma list with one of them bare) is
//!   unwrapped; every other `@media` is dropped (`print`, and any query with a media feature).
//! - `@supports (<prop>: <value>)` is unwrapped when `<prop>` is on the allowlist; every other
//!   `@supports` is dropped (`not`, `and`, `or`, `selector()`).
//! - Every other at-rule is dropped: `@import` (read by `sheets.rs` before this runs),
//!   `@namespace`, `@charset`, `@page`, `@font-face` (slice 7) and unknown ones.
//! - Property names and type selectors are lowercased. Classes, ids, attribute selectors and
//!   values keep their case.
//!
//! An `@media` or `@supports` nested more than [`MAX_DEPTH`] deep is dropped (#427): both walks
//! here recurse into them.
//!
//! Comments outside declaration blocks are dropped. Unbalanced braces end the sheet where they
//! stop making sense, as simplecss would.

use ook_core::xml::MAX_DEPTH;

use crate::style::honours;

/// `css` with the pre-passes applied.
pub fn prepass(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    statements(css, 1, &mut out);
    out
}

/// Whether a media query list applies to the reader: `screen` or `all`, bare (or after `only`),
/// alone or as one item of a comma list. An empty list applies (`<link>` without `media`).
pub fn media_applies(query: &str) -> bool {
    let query = query.trim();
    query.is_empty()
        || query.split(',').any(|q| {
            let q = q.trim();
            let q = strip_prefix_ignore_case(q, "only ").map_or(q, str::trim_start);
            q.eq_ignore_ascii_case("screen") || q.eq_ignore_ascii_case("all")
        })
}

/// The `@import`s of a stylesheet, in order: each target as written and whether its media list
/// applies. Only top-level `@import`s before any other rule count (`@charset` aside), as CSS has
/// it.
pub(crate) fn imports(css: &str) -> Vec<(String, bool)> {
    let mut found = Vec::new();
    let mut s = Scanner::new(css);
    while s.skip_space_and_comments() {
        if s.peek() == Some('@') {
            s.bump();
            let name = s.ident().to_ascii_lowercase();
            let prelude = s.until(&[';', '{']);
            match s.peek() {
                Some('{') => {
                    s.bump();
                    s.block();
                }
                Some(_) => s.bump(),
                None => {}
            }
            match name.as_str() {
                "import" => {
                    if let Some((target, media)) = import_target(prelude) {
                        found.push((target, media_applies(media)));
                    }
                }
                "charset" => {}
                _ => break,
            }
        } else {
            break; // a style rule: any @import after it is ignored
        }
    }
    found
}

/// An `@import`'s target and media list: `url("a.css") screen`, `url(a.css)`, `"a.css"`.
fn import_target(prelude: &str) -> Option<(String, &str)> {
    let p = prelude.trim();
    let (target, rest) = if let Some(after) = strip_prefix_ignore_case(p, "url(") {
        let end = after.find(')')?;
        (unquote(after[..end].trim()), &after[end + 1..])
    } else {
        let quote = p.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let end = p[1..].find(quote)? + 1;
        (p[1..end].to_owned(), &p[end + 1..])
    };
    (!target.is_empty()).then_some((target, rest))
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

fn unquote(s: &str) -> String {
    s.strip_prefix(['"', '\''])
        .and_then(|s| s.strip_suffix(['"', '\'']))
        .unwrap_or(s)
        .to_owned()
}

/// Whether a `@supports` condition is one allowlisted declaration: `(<prop>: <value>)`.
fn supports_applies(condition: &str) -> bool {
    let c = condition.trim();
    let Some(inner) = c.strip_prefix('(').and_then(|c| c.strip_suffix(')')) else {
        return false;
    };
    // `(a: b) and (c: d)` strips to `a: b) and (c: d`: one declaration has no bracket of its own
    // outside its value's.
    if depth_goes_negative(inner) {
        return false;
    }
    let Some((prop, value)) = inner.split_once(':') else {
        return false;
    };
    let prop = prop.trim().to_ascii_lowercase();
    !value.trim().is_empty() && honours(&prop)
}

fn depth_goes_negative(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return true;
        }
    }
    false
}

/// An `@font-face` rule, as the pre-pass reads it (#183): what a book's embedded font is called
/// and where its files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFaceRule {
    /// `font-family`, unquoted.
    pub family: String,
    /// `src`'s `url(…)`s in order, as written (a [`crate::Stylesheet`]'s are resolved to zip
    /// paths). `local(…)` is dropped (no system fonts, ADR-0001) and so are `format(…)` hints:
    /// the format is sniffed from the bytes.
    pub sources: Vec<String>,
    /// `font-weight`: `normal` (400), `bold` (700) or a number; a range takes its first value.
    pub weight: u16,
    /// `font-style: italic` or `oblique`.
    pub italic: bool,
}

/// The `@font-face` rules of a stylesheet, in order: at the top level, and inside an `@media` or
/// `@supports` the pre-pass unwraps. A rule with no family or no `url(…)` is dropped, and so are
/// `unicode-range` and `font-display` (the whole font registers).
pub fn font_faces(css: &str) -> Vec<FontFaceRule> {
    let mut out = Vec::new();
    faces_in(css, 1, &mut out);
    out
}

fn faces_in(css: &str, depth: usize, out: &mut Vec<FontFaceRule>) {
    let mut s = Scanner::new(css);
    while s.skip_space_and_comments() {
        if s.peek() == Some('@') {
            s.bump();
            let name = s.ident().to_ascii_lowercase();
            let prelude = s.until(&[';', '{']);
            match s.peek() {
                Some('{') => {
                    s.bump();
                    let body = s.block();
                    match name.as_str() {
                        "font-face" => out.extend(font_face(body)),
                        _ if depth == MAX_DEPTH => {}
                        "media" if media_applies(prelude) && !prelude.trim().is_empty() => {
                            faces_in(body, depth + 1, out);
                        }
                        "supports" if supports_applies(prelude) => faces_in(body, depth + 1, out),
                        _ => {}
                    }
                }
                Some(_) => s.bump(),
                None => {}
            }
        } else {
            s.until(&['{', '}']);
            if s.peek() == Some('{') {
                s.bump();
                s.block();
            } else if s.peek().is_some() {
                s.bump();
            }
        }
    }
}

/// An `@font-face` block's descriptors.
fn font_face(body: &str) -> Option<FontFaceRule> {
    let mut face = FontFaceRule {
        family: String::new(),
        sources: Vec::new(),
        weight: 400,
        italic: false,
    };
    let mut s = Scanner::new(body);
    while s.skip_space_and_comments() {
        let name = s.until(&[':', ';']).trim().to_ascii_lowercase();
        if s.peek() != Some(':') {
            s.bump();
            continue;
        }
        s.bump();
        let value = s.until(&[';']).trim();
        s.bump();
        match name.as_str() {
            "font-family" => face.family = unquote(value).trim().to_owned(),
            "src" => face.sources = sources(value),
            "font-weight" => {
                let first = value.split_ascii_whitespace().next().unwrap_or("");
                face.weight = match first.to_ascii_lowercase().as_str() {
                    "bold" => 700,
                    "normal" => 400,
                    n => n.parse::<f32>().map_or(400, |w| w.clamp(1.0, 1000.0) as u16),
                };
            }
            "font-style" => {
                let first = value.split_ascii_whitespace().next().unwrap_or("").to_ascii_lowercase();
                face.italic = first == "italic" || first == "oblique";
            }
            _ => {}
        }
    }
    (!face.family.is_empty() && !face.sources.is_empty()).then_some(face)
}

/// The `url(…)`s of a `src` list, in order.
fn sources(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut s = Scanner::new(value);
    while s.skip_space_and_comments() {
        let item = s.until(&[',']).trim();
        s.bump();
        // `url(a.woff) format("woff")`: the format hint is after the url's own `)`.
        if let Some(after) = strip_prefix_ignore_case(item, "url(")
            && let Some(end) = after.find(')')
        {
            let url = unquote(after[..end].trim());
            if !url.is_empty() {
                out.push(url);
            }
        }
    }
    out
}

/// A list of statements (a sheet, or the inside of an unwrapped `@media`/`@supports`, one more
/// `depth`).
fn statements(css: &str, depth: usize, out: &mut String) {
    let mut s = Scanner::new(css);
    while s.skip_space_and_comments() {
        if s.peek() == Some('@') {
            s.bump();
            let name = s.ident().to_ascii_lowercase();
            let prelude = s.until(&[';', '{']);
            match s.peek() {
                Some('{') => {
                    s.bump();
                    let body = s.block();
                    let keep = match name.as_str() {
                        "media" => media_applies(prelude) && !prelude.trim().is_empty(),
                        "supports" => supports_applies(prelude),
                        _ => false,
                    };
                    if keep && depth < MAX_DEPTH {
                        statements(body, depth + 1, out);
                    }
                }
                Some(_) => s.bump(), // `;`: a statement at-rule, dropped
                None => {}
            }
        } else {
            let prelude = s.until(&['{', '}']);
            match s.peek() {
                Some('{') => {
                    s.bump();
                    let body = s.block();
                    selectors(prelude, out);
                    out.push('{');
                    declarations(body, out);
                    out.push_str("}\n");
                }
                // A stray `}` ends nothing: skip it and what came before it.
                Some(_) => s.bump(),
                None => {}
            }
        }
    }
}

/// A rule's selector list, with type selectors lowercased.
fn selectors(prelude: &str, out: &mut String) {
    #[derive(PartialEq)]
    enum At {
        /// Where a type selector may start.
        Type,
        /// Inside a class, id or pseudo-class name, or a namespace prefix.
        Name,
    }
    let mut at = At::Type;
    let mut chars = prelude.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' | '#' | ':' => {
                at = At::Name;
                out.push(c);
            }
            '[' | '(' => {
                // Copied as written up to the matching close (attribute selectors, :not(…)).
                let close = if c == '[' { ']' } else { ')' };
                out.push(c);
                let mut depth = 1;
                for d in chars.by_ref() {
                    out.push(d);
                    if d == c {
                        depth += 1;
                    } else if d == close {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                at = At::Name;
            }
            c if c.is_alphanumeric() || c == '-' || c == '_' || c == '\\' => {
                out.push(if at == At::Type { c.to_ascii_lowercase() } else { c });
            }
            c => {
                // Whitespace, combinators, commas, `*`, `|`: a type selector may follow.
                at = At::Type;
                out.push(c);
            }
        }
    }
}

/// A declaration block, with property names lowercased.
fn declarations(body: &str, out: &mut String) {
    let mut s = Scanner::new(body);
    while s.skip_space_and_comments() {
        let name = s.until(&[':', ';', '{', '}']);
        out.push_str(&name.trim().to_ascii_lowercase());
        match s.peek() {
            Some(':') => {
                s.bump();
                out.push(':');
                out.push_str(s.until(&[';', '{', '}']));
                if s.peek() == Some('{') {
                    // A nested block in a declaration list: not ours to read; copied whole.
                    s.bump();
                    out.push('{');
                    out.push_str(s.block());
                    out.push('}');
                } else if s.peek().is_some() {
                    s.bump();
                }
                out.push(';');
            }
            Some('{') => {
                s.bump();
                out.push('{');
                out.push_str(s.block());
                out.push('}');
            }
            Some(c) => {
                s.bump();
                out.push(c);
            }
            None => {}
        }
    }
}

/// A cursor over CSS text that steps over strings and comments as units.
struct Scanner<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Scanner<'a> {
        Scanner { text, at: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.at += c.len_utf8();
        }
    }

    /// Skips whitespace and comments; whether anything is left.
    fn skip_space_and_comments(&mut self) -> bool {
        loop {
            let rest = &self.text[self.at..];
            let trimmed = rest.trim_start();
            self.at += rest.len() - trimmed.len();
            if let Some(comment) = trimmed.strip_prefix("/*") {
                self.at = match comment.find("*/") {
                    Some(end) => self.at + 2 + end + 2,
                    None => self.text.len(),
                };
            } else {
                return !trimmed.is_empty();
            }
        }
    }

    fn ident(&mut self) -> &'a str {
        let start = self.at;
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                self.bump();
            } else {
                break;
            }
        }
        &self.text[start..self.at]
    }

    /// The text up to the first of `stops` outside strings, comments and brackets, which stays
    /// unread.
    fn until(&mut self, stops: &[char]) -> &'a str {
        let start = self.at;
        let mut depth = 0u32;
        while let Some(c) = self.peek() {
            if depth == 0 && stops.contains(&c) {
                break;
            }
            match c {
                '"' | '\'' => {
                    self.string(c);
                    continue;
                }
                '/' if self.text[self.at..].starts_with("/*") => {
                    self.at = self.text[self.at + 2..]
                        .find("*/")
                        .map_or(self.text.len(), |end| self.at + 2 + end + 2);
                    continue;
                }
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.bump();
        }
        &self.text[start..self.at]
    }

    fn string(&mut self, quote: char) {
        self.bump();
        while let Some(c) = self.peek() {
            self.bump();
            if c == '\\' {
                self.bump();
            } else if c == quote || c == '\n' {
                break;
            }
        }
    }

    /// After a `{`: the block's inside, up to its matching `}`, which is read too.
    fn block(&mut self) -> &'a str {
        let start = self.at;
        let mut depth = 0u32;
        while let Some(c) = self.peek() {
            match c {
                '"' | '\'' => {
                    self.string(c);
                    continue;
                }
                '/' if self.text[self.at..].starts_with("/*") => {
                    self.at = self.text[self.at + 2..]
                        .find("*/")
                        .map_or(self.text.len(), |end| self.at + 2 + end + 2);
                    continue;
                }
                '{' => depth += 1,
                '}' if depth == 0 => {
                    let inside = &self.text[start..self.at];
                    self.bump();
                    return inside;
                }
                '}' => depth -= 1,
                _ => {}
            }
            self.bump();
        }
        &self.text[start..]
    }
}
