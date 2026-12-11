//! A content document's author stylesheets (ADR-0002, #9): its `<link rel="stylesheet">`s and
//! `<style>`s in document order, each after the sheets it `@import`s (one level: an import's
//! own imports are dropped), read through the [`ResourceResolver`] and pre-passed (#14).
//! `style` attributes are the cascade's (`style.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;

use crate::ResourceResolver;
use crate::image::ImageInfo;
use crate::prepass::{FontFaceRule, font_faces, imports, media_applies, prepass};

/// A stylesheet as the cascade reads it: its CSS after the pre-passes, and the sheets it
/// imports, resolved to zip paths (only those whose media list applies).
#[derive(Debug)]
pub struct Stylesheet {
    css: String,
    imports: Vec<String>,
    faces: Vec<FontFaceRule>,
}

impl Stylesheet {
    /// The sheet in `bytes`, found at zip path `href` (imports resolve against it).
    pub fn read(href: &str, bytes: &[u8]) -> Stylesheet {
        let text = String::from_utf8_lossy(bytes);
        Stylesheet::from_text(href, text.strip_prefix('\u{feff}').unwrap_or(&text))
    }

    fn from_text(href: &str, text: &str) -> Stylesheet {
        Stylesheet {
            css: prepass(text),
            imports: imports(text)
                .into_iter()
                .filter(|(_, applies)| *applies)
                .filter_map(|(target, _)| resolve(href, &target))
                .collect(),
            faces: font_faces(text)
                .into_iter()
                .map(|mut face| {
                    face.sources = face.sources.iter().filter_map(|url| resolve(href, url)).collect();
                    face
                })
                .collect(),
        }
    }

    /// The CSS, pre-passed.
    pub fn css(&self) -> &str {
        &self.css
    }

    /// Its `@font-face` rules (#183), each source resolved to a zip path against the sheet's
    /// href (a `data:` or web URL drops out).
    pub fn faces(&self) -> &[FontFaceRule] {
        &self.faces
    }
}

/// A [`ResourceResolver`] that reads each stylesheet once, and each image's size once (#182):
/// the book view keeps one per open publication, so a sheet every chapter links is read and
/// pre-passed once per book, not once per layout. A missing sheet or image is remembered too (and
/// warned about once). Image pixels aren't kept: they're decoded each time a page is drawn.
pub struct StylesheetCache<R> {
    resources: R,
    sheets: RefCell<HashMap<String, Option<Arc<Stylesheet>>>>,
    images: RefCell<HashMap<String, Option<ImageInfo>>>,
}

impl<R> StylesheetCache<R> {
    pub fn new(resources: R) -> StylesheetCache<R> {
        StylesheetCache {
            resources,
            sheets: RefCell::new(HashMap::new()),
            images: RefCell::new(HashMap::new()),
        }
    }
}

impl<R> Deref for StylesheetCache<R> {
    type Target = R;

    fn deref(&self) -> &R {
        &self.resources
    }
}

impl<R: ResourceResolver> ResourceResolver for StylesheetCache<R> {
    fn resource(&self, href: &str) -> Option<Vec<u8>> {
        self.resources.resource(href)
    }

    fn stylesheet(&self, href: &str) -> Option<Arc<Stylesheet>> {
        if let Some(sheet) = self.sheets.borrow().get(href) {
            return sheet.clone();
        }
        let sheet = self.resources.stylesheet(href);
        self.sheets.borrow_mut().insert(href.to_owned(), sheet.clone());
        sheet
    }

    fn image(&self, href: &str) -> Option<ImageInfo> {
        if let Some(info) = self.images.borrow().get(href) {
            return info.clone();
        }
        let info = self.resources.image(href);
        self.images.borrow_mut().insert(href.to_owned(), info.clone());
        info
    }
}

/// The author stylesheets of the content document at `href`, in cascade order.
pub(crate) fn author_sheets(
    doc: &roxmltree::Document<'_>,
    href: &str,
    resources: &dyn ResourceResolver,
) -> Vec<Arc<Stylesheet>> {
    let mut sheets = Vec::new();
    let mut push = |sheet: Arc<Stylesheet>| {
        for import in &sheet.imports {
            sheets.extend(resources.stylesheet(import));
        }
        sheets.push(sheet);
    };
    for node in doc.descendants().filter(|n| n.is_element()) {
        let name = node.tag_name().name();
        let css_type = node
            .attribute("type")
            .is_none_or(|t| t.trim().is_empty() || t.trim().eq_ignore_ascii_case("text/css"));
        let media = media_applies(node.attribute("media").unwrap_or(""));
        if !(css_type && media) {
            continue;
        }
        if name.eq_ignore_ascii_case("link") {
            let rel = node.attribute("rel").unwrap_or("").to_ascii_lowercase();
            let rel: Vec<&str> = rel.split_ascii_whitespace().collect();
            if !rel.contains(&"stylesheet") || rel.contains(&"alternate") {
                continue;
            }
            if let Some(sheet) = node
                .attribute("href")
                .and_then(|target| resolve(href, target))
                .and_then(|target| resources.stylesheet(&target))
            {
                push(sheet);
            }
        } else if name.eq_ignore_ascii_case("style") {
            let text: String = node.descendants().filter_map(|n| n.text()).collect();
            push(Arc::new(Stylesheet::from_text(href, &text)));
        }
    }
    sheets
}

/// The `@font-face` rules of a content document's own `<style>`s (#183), their sources resolved
/// against the document's href: the faces only that document can use.
pub(crate) fn inline_faces(doc: &roxmltree::Document<'_>, href: &str) -> Vec<FontFaceRule> {
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("style"))
        .filter(|n| {
            n.attribute("type")
                .is_none_or(|t| t.trim().is_empty() || t.trim().eq_ignore_ascii_case("text/css"))
                && media_applies(n.attribute("media").unwrap_or(""))
        })
        .flat_map(|n| {
            let text: String = n.descendants().filter_map(|n| n.text()).collect();
            Stylesheet::from_text(href, &text).faces
        })
        .collect()
}

/// `target`, written in the file at zip path `base`, as a zip path: relative to `base`'s
/// directory, `.` and `..` folded, percent-decoded, without its query or fragment. `None` for
/// a URL with a scheme (`http:`, `data:`) and an empty target.
pub(crate) fn resolve(base: &str, target: &str) -> Option<String> {
    let target = target.trim();
    let path = target.split(['#', '?']).next().unwrap_or("");
    let scheme = path.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if path.is_empty() || scheme {
        return None;
    }
    let mut parts: Vec<String> = if path.starts_with('/') {
        Vec::new()
    } else {
        let dir = base.rsplit_once('/').map_or("", |(dir, _)| dir);
        dir.split('/').filter(|p| !p.is_empty()).map(str::to_owned).collect()
    };
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(percent_decode(part)),
        }
    }
    Some(parts.join("/"))
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(Some(hi)), Some(Some(lo))) =
                (bytes.get(i + 1).map(|&b| hex(b)), bytes.get(i + 2).map(|&b| hex(b)))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
