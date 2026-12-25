//! The pure EPUB functions ported from ook-reader's `src/epub.rs`, and [`Publication`], the one
//! way the rest of the app reads a book: layout never touches rbook or the zip.
//!
//! ook-reader served the book to a webview, so its links arrived as rewritten
//! `dioxus://index.html/epub/<zip path>` URLs. Here nothing is rewritten: an `href` reaches
//! [`resolve_internal_link`] as the book wrote it, relative to the content document it's in.

use std::io;
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;
use rbook::Epub;
use rbook::ebook::errors::{ArchiveError, EbookError, FormatError};
use rbook::epub::errors::EpubError;

use crate::open;
use crate::toc::{TocEntry, toc_entries};

const XHTML: &str = "application/xhtml+xml";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("spine entry with a dangling idref")]
    DanglingIdref,
}

/// Why an EPUB didn't open. `Display` is plain words: `couldn't open /abs/book.epub: no such
/// file` for a file, the bare reason for a book opened from bytes (the caller names the book).
/// The underlying error stays behind [`std::error::Error::source`] for logs.
#[derive(Debug)]
pub struct OpenError {
    path: Option<PathBuf>,
    reason: String,
    cause: Box<dyn std::error::Error + Send + Sync>,
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.path {
            Some(path) => write!(f, "couldn't open {}: {}", path.display(), self.reason),
            None => f.write_str(&self.reason),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.cause.as_ref())
    }
}

impl OpenError {
    fn at(path: &Path, error: impl Into<OpenError>) -> OpenError {
        OpenError {
            path: Some(path.to_owned()),
            ..error.into()
        }
    }
}

impl From<EbookError> for OpenError {
    fn from(error: EbookError) -> OpenError {
        OpenError {
            path: None,
            reason: reason(&error),
            cause: Box::new(error),
        }
    }
}

impl From<Error> for OpenError {
    fn from(error: Error) -> OpenError {
        let reason = match error {
            Error::DanglingIdref => "the spine lists a file the manifest doesn't",
        };
        OpenError {
            path: None,
            reason: reason.to_owned(),
            cause: Box::new(error),
        }
    }
}

/// rbook's error in plain words. What it has no words for keeps rbook's own text.
fn reason(error: &EbookError) -> String {
    plain_reason(error).unwrap_or_else(|| error.to_string())
}

fn plain_reason(error: &EbookError) -> Option<String> {
    Some(match error {
        EbookError::Archive(ArchiveError::UnreadableArchive { source, .. }) => match source.kind() {
            io::ErrorKind::NotFound => "no such file".to_owned(),
            io::ErrorKind::InvalidData => "not a zip archive, so not an EPUB".to_owned(),
            _ => source.to_string(),
        },
        EbookError::Archive(ArchiveError::InvalidResource { resource, .. }) => {
            format!("the EPUB has no {}", resource.key().value()?.trim_start_matches('/'))
        }
        EbookError::Format(FormatError::Epub(EpubError::NoOpfReference)) => {
            "META-INF/container.xml names no .opf file".to_owned()
        }
        EbookError::Format(FormatError::Epub(EpubError::NoPackageFound)) => {
            "the .opf file has no package element".to_owned()
        }
        _ => return None,
    })
}

/// Where an internal link points: a spine item and, maybe, a fragment in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    pub spine_index: usize,
    pub fragment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookMeta {
    pub title: String,
    pub author: Option<String>,
    /// The OPF's first `dc:language`, as written, or `None` when it has none or it's blank
    /// (slice 16: the last language Speak's voice falls back to).
    pub language: Option<String>,
    pub cover: Option<CoverImage>,
}

/// A file inside the publication, typed by its manifest entry (or its extension when the
/// manifest doesn't list it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// An open EPUB: its metadata, its spine (reading order) and its files.
pub struct Publication {
    epub: Epub,
    spine: Vec<String>,
    toc: Vec<TocEntry>,
    /// Where the zip is, for its central directory ([`Publication::content_sizes`]).
    zip: Zip,
}

/// Where a publication's zip is.
#[derive(Clone, Debug)]
enum Zip {
    Path(PathBuf),
    Bytes(&'static [u8]),
}

impl std::fmt::Debug for Publication {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publication")
            .field("spine", &self.spine)
            .finish_non_exhaustive()
    }
}

impl Publication {
    pub fn open(path: impl AsRef<Path>) -> Result<Publication, OpenError> {
        let (epub, spine) = open_with_spine(path.as_ref())?;
        Ok(Publication::new(epub, spine, Zip::Path(path.as_ref().to_owned())))
    }

    /// The EPUB whose zip is `bytes`, such as one compiled into the app.
    pub fn from_bytes(bytes: &'static [u8]) -> Result<Publication, OpenError> {
        let epub = open::from_bytes(bytes)?;
        let spine = spine_hrefs(&epub)?;
        Ok(Publication::new(epub, spine, Zip::Bytes(bytes)))
    }

    fn new(epub: Epub, spine: Vec<String>, zip: Zip) -> Publication {
        let toc = toc_entries(&epub, &spine);
        Publication { epub, spine, toc, zip }
    }

    /// Each spine item's content document's uncompressed size in bytes, from the zip's central
    /// directory alone: nothing is decompressed (#362, the scrubber's chapter weights before the
    /// book is counted). `None` for one the zip doesn't hold under its spine path, and for every
    /// one if the central directory can't be read again.
    pub fn content_sizes(&self) -> Vec<Option<u64>> {
        let sizes = match &self.zip {
            Zip::Path(path) => std::fs::File::open(path)
                .map_err(zip::result::ZipError::from)
                .and_then(|file| sizes_in(zip::ZipArchive::new(io::BufReader::new(file))?, &self.spine)),
            Zip::Bytes(bytes) => {
                zip::ZipArchive::new(io::Cursor::new(*bytes)).and_then(|zip| sizes_in(zip, &self.spine))
            }
        };
        sizes.unwrap_or_else(|e| {
            log::warn!("the zip's sizes couldn't be read: {e}");
            vec![None; self.spine.len()]
        })
    }

    /// The book's table of contents, flattened in reading order (see [`crate::toc`]).
    pub fn toc(&self) -> &[TocEntry] {
        &self.toc
    }

    pub fn metadata(&self) -> BookMeta {
        read_metadata(&self.epub)
    }

    /// The book's language: the first `dc:language`, as [`BookMeta::language`] has it.
    pub fn language(&self) -> Option<String> {
        read_language(&self.epub)
    }

    /// The title and the first author, as [`Publication::metadata`] reads them, without the cover:
    /// a loose book's `{title}` and `{author}` for a **prompt template** (#268).
    pub fn byline(&self) -> (String, Option<String>) {
        read_byline(&self.epub)
    }

    /// The content documents in reading order, as zip paths (no leading `/`).
    pub fn spine(&self) -> &[String] {
        &self.spine
    }

    /// The bytes of the content document at `spine_index`.
    pub fn content_document(&self, spine_index: usize) -> Option<Vec<u8>> {
        let href = self.spine.get(spine_index)?;
        self.epub.read_resource_bytes(format!("/{href}")).ok()
    }

    /// The package's unique identifier: the `dc:identifier` the package's `unique-identifier`
    /// names, as written (#183: the key font obfuscation is derived from).
    pub fn unique_identifier(&self) -> Option<String> {
        self.epub.metadata().identifier().map(|i| i.value().to_owned())
    }

    /// The manifest's stylesheets (media type `text/css`), as zip paths in manifest order: the
    /// sheets whose `@font-face` rules a book's fonts come from (#183).
    pub fn stylesheets(&self) -> Vec<String> {
        self.epub
            .manifest()
            .iter()
            // rbook lowercases media types.
            .filter(|entry| entry.media_type().trim() == "text/css")
            .map(|entry| entry.href().decode().trim_start_matches('/').to_owned())
            .collect()
    }

    /// The files `META-INF/encryption.xml` lists, each with its algorithm (#183): obfuscated
    /// fonts, or files under DRM. Empty when there's no such file or it doesn't parse.
    pub fn encrypted(&self) -> Vec<Encrypted> {
        match self.epub.read_resource_bytes("/META-INF/encryption.xml") {
            Ok(bytes) => encryption_entries(&String::from_utf8_lossy(&bytes)),
            Err(_) => Vec::new(),
        }
    }

    /// The file at zip path `href` (with or without a leading `/`). The manifest's declared
    /// media type beats a guess from the extension.
    pub fn resource(&self, href: &str) -> Option<Resource> {
        let path = format!("/{}", href.trim_start_matches('/'));
        let media_type = self
            .epub
            .manifest()
            .by_href(&path)
            .map(|entry| entry.media_type().to_owned())
            .unwrap_or_else(|| content_type_for(&path).to_owned());
        let bytes = self.epub.read_resource_bytes(path).ok()?;
        Some(Resource { media_type, bytes })
    }
}

/// The uncompressed size of each of `paths` in `zip`, from its central directory.
fn sizes_in<R: io::Read + io::Seek>(
    zip: zip::ZipArchive<R>,
    paths: &[String],
) -> zip::result::ZipResult<Vec<Option<u64>>> {
    Ok(paths
        .iter()
        .map(|path| {
            let index = zip.index_for_name(path)?;
            zip.by_index_data(index).ok().map(|entry| entry.size())
        })
        .collect())
}

/// A file `META-INF/encryption.xml` lists: its zip path and the algorithm it's encrypted or
/// obfuscated with, as the book wrote it (`http://www.idpf.org/2008/embedding` is IDPF's font
/// obfuscation, `http://ns.adobe.com/pdf/enc#RC` Adobe's; anything else is DRM to a reader).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encrypted {
    pub href: String,
    pub algorithm: String,
}

/// IDPF's font obfuscation algorithm (EPUB 3 OCF, "Font Obfuscation").
pub const IDPF_OBFUSCATION: &str = "http://www.idpf.org/2008/embedding";
/// Adobe's font obfuscation algorithm.
pub const ADOBE_OBFUSCATION: &str = "http://ns.adobe.com/pdf/enc#RC";

/// The entries of an `encryption.xml`: each `EncryptedData`'s `CipherReference` URI (a path from
/// the container's root, percent-decoded) and its `EncryptionMethod`'s algorithm. Entries missing
/// either are skipped; XML that doesn't parse gives none (with a warning).
fn encryption_entries(xml: &str) -> Vec<Encrypted> {
    let doc = match roxmltree::Document::parse(xml) {
        Ok(doc) => doc,
        Err(e) => {
            log::warn!("META-INF/encryption.xml doesn't parse ({e}): no file is read as encrypted");
            return Vec::new();
        }
    };
    fn named<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
        node.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == name)
    }
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "EncryptedData")
        .filter_map(|data| {
            let algorithm = named(data, "EncryptionMethod")?.attribute("Algorithm")?.trim();
            let uri = named(data, "CipherReference")?.attribute("URI")?.trim();
            Some(Encrypted {
                href: percent_decode(uri).trim_start_matches('/').to_owned(),
                algorithm: algorithm.to_owned(),
            })
        })
        .collect()
}

pub fn extension_for(media_type: &str) -> Option<&'static str> {
    let media_type = media_type.to_ascii_lowercase();
    match media_type.as_str() {
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/gif" => Some("gif"),
        "image/svg+xml" => Some("svg"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

pub fn content_type_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "css" => "text/css",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "xhtml" | "htm" | "html" | "xml" => XHTML,
        _ => "application/octet-stream",
    }
}

fn percent_decode(raw: &str) -> String {
    percent_decode_str(raw).decode_utf8_lossy().into_owned()
}

/// The spine item at zip path `path` (percent-encoded or not, with or without a leading `/`).
pub fn link_target(hrefs: &[String], path: &str, fragment: Option<&str>) -> Option<LinkTarget> {
    let path = percent_decode(path);

    Some(LinkTarget {
        spine_index: hrefs.iter().position(|href| href == path.trim_start_matches('/'))?,
        fragment: fragment.map(percent_decode),
    })
}

/// Where `href`, written in the content document at `current_index`, points inside the book.
/// `None` for external links and for paths outside the spine.
pub fn resolve_internal_link(hrefs: &[String], current_index: usize, href: &str) -> Option<LinkTarget> {
    let (path, fragment) = match href.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (href, None),
    };

    if path.is_empty() {
        return Some(LinkTarget {
            spine_index: current_index,
            fragment: fragment.map(percent_decode),
        });
    }
    if has_scheme(path) {
        return None;
    }

    let base = hrefs
        .get(current_index)
        .map_or("", |h| h.rsplit_once('/').map_or("", |(dir, _)| dir));
    link_target(hrefs, &join(base, path), fragment)
}

/// `https:`, `mailto:` and the like: a scheme is letters, digits, `+`, `-` and `.` before a `:`
/// that comes before any `/`.
fn has_scheme(path: &str) -> bool {
    let Some((scheme, _)) = path.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && !scheme.contains('/')
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
}

/// `path` resolved against the directory `base`, with `.` and `..` folded. A path starting with
/// `/` is already from the zip root.
fn join(base: &str, path: &str) -> String {
    let mut parts: Vec<&str> = if path.starts_with('/') {
        Vec::new()
    } else {
        base.split('/').filter(|p| !p.is_empty()).collect()
    };
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

pub fn read_metadata(epub: &Epub) -> BookMeta {
    let (title, author) = read_byline(epub);

    let cover = epub.manifest().cover_image().and_then(|entry| {
        let bytes = entry.read_bytes().ok()?;
        Some(CoverImage {
            media_type: entry.media_type().to_string(),
            bytes,
        })
    });

    BookMeta {
        title,
        author,
        language: read_language(epub),
        cover,
    }
}

/// The first `dc:language`, trimmed; blank is none.
pub(crate) fn read_language(epub: &Epub) -> Option<String> {
    let first = epub.metadata().languages().next()?;
    Some(first.value().trim().to_owned()).filter(|l| !l.is_empty())
}

/// The title ("Untitled" without one) and the first creator.
fn read_byline(epub: &Epub) -> (String, Option<String>) {
    let metadata = epub.metadata();
    let title = metadata
        .title()
        .map(|t| t.value().to_string())
        .unwrap_or_else(|| "Untitled".to_string());
    let author = metadata.creators().next().map(|c| c.value().to_string());
    (title, author)
}

pub fn spine_hrefs(epub: &Epub) -> Result<Vec<String>, Error> {
    epub.spine()
        .into_iter()
        .map(|entry| {
            let manifest_entry = entry.manifest_entry().ok_or(Error::DanglingIdref)?;
            Ok(manifest_entry.href().decode().trim_start_matches('/').to_string())
        })
        .collect()
}

pub fn open_with_spine(path: &Path) -> Result<(Epub, Vec<String>), OpenError> {
    let epub = open::open(path).map_err(|e| OpenError::at(path, e))?;
    let docs = spine_hrefs(&epub).map_err(|e| OpenError::at(path, e))?;
    Ok((epub, docs))
}

#[cfg(test)]
mod test {
    use super::*;

    fn book() -> std::path::PathBuf {
        ook_testkit::fixture("pg1661.epub")
    }

    fn is_image(bytes: &[u8]) -> bool {
        // JPEG → FF D8 FF; PNG → 89 50 4E 47.
        bytes.starts_with(&[0xFF, 0xD8, 0xFF]) || bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47])
    }

    /// `points` nested in an NCX, `items` in a navigation document, and `refining` metadata each
    /// refining the next.
    fn deep_book(
        points: usize,
        items: usize,
        refining: usize,
        instead: &[(&'static str, &'static str)],
    ) -> Publication {
        use ook_testkit::{SmallBook, nested};
        let point = r#"<navPoint><navLabel><text>One</text></navLabel><content src="c0.xhtml"/>"#;
        let item = r#"<ol><li><a href="c0.xhtml">One</a>"#;
        let navs = nested(item, "</li></ol>", items, "");
        let metadata = (1..=refining)
            .map(|i| format!(r##"<meta id="m{i}" property="p" refines="#m{}">v</meta>"##, i + 1))
            .collect();
        let book = SmallBook {
            metadata,
            nav_points: nested(point, "</navPoint>", points, ""),
            navs: if items > 0 {
                format!(r#"<nav epub:type="toc">{navs}</nav>"#)
            } else {
                navs
            },
            chapters: vec!["<p>One</p>".into()],
            instead: instead.to_vec(),
            ..SmallBook::default()
        };
        Publication::from_bytes(book.build().leak()).expect("the book opens")
    }

    /// A ToC nested past any stack (#427): the book opens without it, and reads. At the limit it's
    /// kept. With a chain of refining metadata as long, it opens and reads as well.
    #[test]
    fn a_book_opens_without_what_nests_too_deeply() {
        let test = "epub::test::a_book_opens_without_what_nests_too_deeply";
        ook_testkit::survives(test, 1 << 20, || {
            for (points, items, refining) in [(30_000, 0, 0), (0, 30_000, 0), (0, 0, 30_000), (30_000, 0, 30_000)] {
                let deep = deep_book(points, items, refining, &[]);
                assert_eq!(deep.toc(), []);
                assert!(deep.content_document(0).is_some());
            }
            // A file over 8 MB isn't read as a ToC, whatever is in it.
            let long: &str = format!("<!--{}-->", " ".repeat(8 << 20)).leak();
            assert_eq!(deep_book(1, 0, 0, &[("</navMap>", "<x/></navMap>")]).toc().len(), 1);
            assert_eq!(deep_book(1, 0, 0, &[("<navMap>", long), ("</navMap>", "")]).toc(), []);
            // Any other that long is there once the book is open.
            let book = ook_testkit::SmallBook {
                chapters: vec![long.into()],
                ..Default::default()
            };
            let book = Publication::from_bytes(book.build().leak()).expect("the book opens");
            assert!(book.content_document(0).unwrap().len() > 8 << 20);
            assert_eq!(deep_book(128, 0, 0, &[]).toc().len(), 128);
            assert_eq!(deep_book(129, 0, 0, &[]).toc(), []);
            assert_eq!(deep_book(0, 128, 0, &[]).toc().len(), 128);
            assert_eq!(deep_book(0, 0, 250, &[]).metadata().title, "Small book");
        });
    }

    /// The same, written so that a reader of the file other than rbook's own may not see it (#429):
    /// each once overflowed the stack past a check that read the file for itself.
    #[test]
    fn nesting_is_found_however_it_is_written() {
        let test = "epub::test::nesting_is_found_however_it_is_written";
        ook_testkit::survives(test, 1 << 20, || {
            for (what, points, refining, was, now) in [
                ("an odd comment", 40_000, 0, "<ncx ", "<!--><![CDATA[ --><ncx "),
                (
                    "a quote in a DTD",
                    40_000,
                    0,
                    "<ncx ",
                    "<!DOCTYPE ncx [<!ELEMENT a (it's)>]><ncx ",
                ),
                (
                    "an escaped id",
                    40_000,
                    0,
                    r#"<spine toc="ncx">"#,
                    r#"<spine toc="&#110;cx">"#,
                ),
                (
                    "two spines",
                    40_000,
                    0,
                    r#"<spine toc="ncx">"#,
                    r#"<spine toc="none"></spine><spine toc="ncx">"#,
                ),
                (
                    "an escaped refines",
                    0,
                    30_000,
                    "refines=\"#m2\"",
                    "refines=\"#&#109;2\"",
                ),
                (
                    "an id twice",
                    0,
                    30_000,
                    "</metadata>",
                    r#"</metadata><x id="m1" refines=""/>"#,
                ),
            ] {
                let deep = deep_book(points, 0, refining, &[(was, now)]);
                assert_eq!(deep.toc(), [], "{what}");
                assert!(deep.content_document(0).is_some(), "{what}");
            }
        });
    }

    #[test]
    fn ignores_external_links() {
        let epub = Epub::open(book()).expect("open fixture book");
        let docs = spine_hrefs(&epub).expect("should open the bundled epub");

        assert_eq!(resolve_internal_link(&docs, 1, "https://www.gutenberg.org"), None);
    }

    #[test]
    fn resolves_contents_link_to_doc_and_fragment() {
        let epub = Epub::open(book()).expect("open fixture book");
        let docs = spine_hrefs(&epub).expect("should open the bundled epub");

        // The contents page links to the stories relative to itself, as the book wrote it.
        let target = resolve_internal_link(&docs, 1, "5186027266282590649_1661-h-1.htm.xhtml#chap01")
            .expect("contents link should point at another spine item");

        assert_eq!(target.spine_index, 2);
        assert_eq!(target.fragment.as_deref(), Some("chap01"));
    }

    #[test]
    fn a_link_target_decodes_and_trims_before_matching_the_spine() {
        let hrefs = vec!["OEBPS/Chapter 1.xhtml".to_string()];

        assert_eq!(
            link_target(&hrefs, "/OEBPS/Chapter%201.xhtml", Some("s%20a")),
            Some(LinkTarget {
                spine_index: 0,
                fragment: Some("s a".to_string()),
            })
        );

        assert_eq!(link_target(&hrefs, "OEBPS/missing.xhtml", None), None);
    }

    #[test]
    fn reads_title_and_author_from_metadata() {
        let epub = Epub::open(book()).expect("open fixture book");
        let meta = read_metadata(&epub);

        assert!(
            meta.title.contains("Sherlock Holmes"),
            "expected the book's title, got {:#?}",
            meta.title,
        );

        assert!(
            meta.author.as_deref().unwrap_or("").contains("Doyle"),
            "expected Conan Doyle as the author, got {:#?}",
            meta.author,
        );
    }

    /// The first `dc:language` is the book's (slice 16): kept as written, a second one ignored,
    /// and a missing or blank one is none.
    #[test]
    fn book_language_comes_from_dc_language() {
        let language = |dc: &[&str]| {
            let bytes = ook_testkit::language_book(dc, "", "<p>x</p>");
            let dir = tempfile::tempdir().expect("a temp dir");
            let path = dir.path().join("b.epub");
            std::fs::write(&path, bytes).expect("written");
            let book = Publication::open(&path).expect("opens");
            assert_eq!(book.metadata().language, book.language());
            book.language()
        };
        assert_eq!(language(&["fr-CA", "en"]).as_deref(), Some("fr-CA"));
        assert_eq!(language(&["  de "]).as_deref(), Some("de"));
        assert_eq!(language(&[]), None);
        assert_eq!(language(&[" "]), None);
        let epub = Epub::open(book()).expect("open fixture book");
        assert_eq!(read_metadata(&epub).language.as_deref(), Some("en"));
    }

    #[test]
    fn read_metadata_extracts_the_cover_image() {
        let epub = Epub::open(book()).expect("open fixture book");
        let meta = read_metadata(&epub);

        let cover = meta.cover.expect("the bundled book declares a cover image");
        assert!(cover.media_type.starts_with("image/"));
        assert!(
            is_image(&cover.bytes),
            "expected JPEG or PNG bytes, got {} bytes",
            cover.bytes.len()
        );
    }

    #[test]
    fn resolves_a_percent_encoded_href_to_a_decoded_target() {
        let docs = vec!["OEBPS/cover.xhtml".into(), "OEBPS/Chapter 1.xhtml".into()];

        let target = resolve_internal_link(&docs, 0, "Chapter%201.xhtml#s%20a")
            .expect("an encoded href should still match its decoded spine entry");

        assert_eq!(target.spine_index, 1);
        assert_eq!(target.fragment.as_deref(), Some("s a"));
    }

    #[test]
    fn resolves_a_bare_fragment_against_the_current_chapter() {
        let docs = vec!["OEBPS/c1.xhtml".into()];

        let target = resolve_internal_link(&docs, 0, "#note%201").expect("bare fragments resolve");

        assert_eq!(target.spine_index, 0);
        assert_eq!(target.fragment.as_deref(), Some("note 1"));
    }

    #[test]
    fn resolves_a_link_relative_to_the_current_document() {
        let docs = vec!["OEBPS/text/c1.xhtml".into(), "OEBPS/notes.xhtml".into()];

        let target = resolve_internal_link(&docs, 0, "../notes.xhtml#n1").expect("a parent-relative link resolves");

        assert_eq!(target.spine_index, 1);
        assert_eq!(resolve_internal_link(&docs, 0, "mailto:someone@example.org"), None);
    }

    #[test]
    fn serves_an_image_resource_as_raw_bytes() {
        let book = Publication::open(book()).expect("open fixture book");

        let served = book
            .resource("/OEBPS/374963762688302552_cover.jpg")
            .expect("the fixture's cover is reachable by path");

        assert!(served.media_type.starts_with("image/"));
        assert!(is_image(&served.bytes));
    }

    #[test]
    fn the_manifest_declaration_beats_the_extension_guess() {
        let book = Publication::open(book()).expect("open fixture book");

        let served = book.resource("OEBPS/toc.ncx").expect("the fixture declares a toc.ncx");

        assert_eq!(served.media_type, "application/x-dtbncx+xml");
        assert_eq!(content_type_for("/OEBPS/toc.ncx"), "application/octet-stream");
    }

    #[test]
    fn extension_lookup_ignores_media_type_case() {
        assert_eq!(extension_for("image/jpeg"), Some("jpg"));
        assert_eq!(extension_for("IMAGE/JPEG"), Some("jpg"));
        assert_eq!(extension_for("Image/SVG+XML"), Some("svg"));
        assert_eq!(extension_for("application/pdf"), None);
    }

    #[test]
    fn content_type_ignores_extension_case() {
        assert_eq!(content_type_for("OEBPS/cover.jpg"), "image/jpeg");
        assert_eq!(content_type_for("OEBPS/COVER.JPG"), "image/jpeg");
        assert_eq!(content_type_for("OEBPS/Styles/Main.CSS"), "text/css");
        assert_eq!(content_type_for("OEBPS/ch01.XHTML"), XHTML);
    }

    #[test]
    fn serving_an_unknown_path_is_a_miss() {
        let book = Publication::open(book()).expect("open fixture book");
        assert!(book.resource("/OEBPS/nope.xhtml").is_none());
    }

    #[test]
    fn spine_hrefs_are_relative_zip_paths_in_reading_order() {
        let epub = Epub::open(book()).expect("open fixture book");
        let hrefs = spine_hrefs(&epub).expect("fixture spine");

        assert_eq!(hrefs.len(), 15); // same count load_spine produced
        assert!(hrefs[2].ends_with(".xhtml"));
        assert!(hrefs.iter().all(|h| !h.starts_with('/'))); // relative to the zip root, as before
    }

    #[test]
    fn open_with_spine_pairs_the_book_with_its_own_reading_order() {
        let (epub, docs) = open_with_spine(&book()).expect("the bundled fixture opens");

        assert_eq!(docs, spine_hrefs(&epub).expect("fixture spine"));
        assert!(
            docs.iter()
                .all(|href| epub.read_resource_bytes(format!("/{href}")).is_ok()),
            "every returned href must be readable from the epub it was returned with",
        );
    }

    /// The scrubber's chapter weights (#362): each spine item's uncompressed size, from the central
    /// directory, the same from a file and from bytes; a path the zip doesn't hold has none.
    #[test]
    fn content_sizes_come_from_the_zip() {
        let publication = Publication::open(book()).expect("open fixture book");
        let sizes = publication.content_sizes();
        let read: Vec<Option<u64>> = (0..publication.spine().len())
            .map(|i| publication.content_document(i).map(|bytes| bytes.len() as u64))
            .collect();
        assert_eq!(sizes, read, "the uncompressed sizes, as decompressing gives them");
        let bytes: &'static [u8] = Box::leak(std::fs::read(book()).unwrap().into_boxed_slice());
        assert_eq!(Publication::from_bytes(bytes).unwrap().content_sizes(), read);
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let paths = [publication.spine()[1].clone(), "OEBPS/nope.xhtml".to_owned()];
        assert_eq!(sizes_in(zip, &paths).unwrap(), [read[1], None]);
    }

    /// The bytes of a zip holding only `files`.
    fn zip_bytes(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (path, body) in files {
            zip.start_file(*path, stored).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// An EPUB with only `files` in it, written to the target directory (a fixed name per
    /// test, so nothing depends on time or another test).
    fn epub_with(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let dir = ook_testkit::target_dir().join("ook-core-open-errors");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, zip_bytes(files)).unwrap();
        path
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    /// The message `Publication::open(path)` fails with.
    fn open_error(path: &Path) -> String {
        Publication::open(path)
            .expect_err("this file shouldn't open")
            .to_string()
    }

    /// #97: one path, plain words, no Debug output, for the file that isn't there.
    #[test]
    fn a_missing_file_says_no_such_file_after_one_path() {
        let path = std::env::temp_dir().join("ook-97-no-such-dir").join("book.epub");

        assert_eq!(
            open_error(&path),
            format!("couldn't open {}: no such file", path.display())
        );
    }

    /// #97: a file that isn't a zip at all (here an XHTML fixture).
    #[test]
    fn a_file_that_is_not_a_zip_says_so() {
        let path = ook_testkit::fixture("giant-paragraph.xhtml");

        assert_eq!(
            open_error(&path),
            format!("couldn't open {}: not a zip archive, so not an EPUB", path.display())
        );
    }

    /// #97: a zip that's missing the container, or whose container points at nothing.
    #[test]
    fn a_zip_without_the_container_or_the_opf_names_the_missing_file() {
        let no_container = epub_with("no-container.epub", &[("a.txt", "x")]);
        assert_eq!(
            open_error(&no_container),
            format!(
                "couldn't open {}: the EPUB has no META-INF/container.xml",
                no_container.display()
            )
        );

        let no_opf = epub_with("no-opf.epub", &[("META-INF/container.xml", CONTAINER)]);
        assert_eq!(
            open_error(&no_opf),
            format!("couldn't open {}: the EPUB has no content.opf", no_opf.display())
        );
    }

    /// #97: a container that names no `.opf`, and an `.opf` that holds no package.
    #[test]
    fn a_malformed_container_or_opf_says_what_is_missing() {
        let no_rootfile = epub_with("no-rootfile.epub", &[("META-INF/container.xml", "<container/>")]);
        assert_eq!(
            open_error(&no_rootfile),
            format!(
                "couldn't open {}: META-INF/container.xml names no .opf file",
                no_rootfile.display()
            )
        );

        let no_package = epub_with(
            "no-package.epub",
            &[("META-INF/container.xml", CONTAINER), ("content.opf", "<a/>")],
        );
        assert_eq!(
            open_error(&no_package),
            format!(
                "couldn't open {}: the .opf file has no package element",
                no_package.display()
            )
        );
    }

    /// #97: a book opened from bytes has no path to name; the caller names the book.
    #[test]
    fn a_book_from_bytes_gives_the_reason_alone() {
        let bytes: &'static [u8] = b"not a zip";

        assert_eq!(
            Publication::from_bytes(bytes).unwrap_err().to_string(),
            "not a zip archive, so not an EPUB"
        );
    }

    /// A package whose `unique-identifier` names the second of two identifiers, with two
    /// stylesheets (one in a folder, percent-encoded) among other files.
    const FONTS_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="isbn">urn:isbn:9780000000000</dc:identifier><dc:identifier id="uid"> urn:uuid:0123-4567 </dc:identifier><dc:title>X</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="s1" href="book.css" media-type="text/css"/><item id="f" href="fonts/a.otf" media-type="font/otf"/><item id="s2" href="css/my%20fonts.css" media-type="TEXT/CSS"/></manifest><spine><itemref idref="a"/></spine></package>"#;

    const ENCRYPTION: &str = r#"<?xml version="1.0"?><encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/><enc:CipherData><enc:CipherReference URI="fonts/a.otf"/></enc:CipherData></enc:EncryptedData><EncryptedData xmlns="http://www.w3.org/2001/04/xmlenc#"><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/><KeyInfo/><CipherData><CipherReference URI="/fonts/my%20b.ttf"/></CipherData></EncryptedData><enc:EncryptedData><enc:CipherData><enc:CipherReference URI="no-method.ttf"/></enc:CipherData></enc:EncryptedData><enc:EncryptedData><enc:EncryptionMethod/><enc:CipherData><enc:CipherReference URI="no-algorithm.ttf"/></enc:CipherData></enc:EncryptedData></encryption>"#;

    /// #183: the key font obfuscation is derived from is the identifier the package names as
    /// unique (not the first), as written; the manifest's stylesheets are its `text/css` items,
    /// whatever the media type's case, as decoded zip paths.
    #[test]
    fn reads_the_unique_identifier_and_the_manifest_stylesheets() {
        let files = [("META-INF/container.xml", CONTAINER), ("content.opf", FONTS_OPF)];
        let book = Publication::open(epub_with("fonts.epub", &files)).expect("it opens");

        assert_eq!(
            book.unique_identifier().as_deref().map(str::trim),
            Some("urn:uuid:0123-4567")
        );
        assert_eq!(book.stylesheets(), ["book.css", "css/my fonts.css"]);
        assert_eq!(book.encrypted(), [], "no encryption.xml: nothing is encrypted");
    }

    /// #183: `encryption.xml`'s entries, with or without a namespace prefix, each URI a decoded
    /// zip path from the container's root; an entry with no method or no algorithm is skipped, and XML that
    /// doesn't parse lists nothing.
    #[test]
    fn reads_the_encryption_entries() {
        let files = [
            ("META-INF/container.xml", CONTAINER),
            ("content.opf", FONTS_OPF),
            ("META-INF/encryption.xml", ENCRYPTION),
        ];
        let book = Publication::open(epub_with("encrypted.epub", &files)).expect("it opens");
        let entry = |href: &str, algorithm: &str| Encrypted {
            href: href.to_owned(),
            algorithm: algorithm.to_owned(),
        };

        assert_eq!(
            book.encrypted(),
            [
                entry("fonts/a.otf", IDPF_OBFUSCATION),
                entry("fonts/my b.ttf", "http://www.w3.org/2001/04/xmlenc#aes128-cbc"),
            ]
        );
        assert_eq!(encryption_entries("<encryption><EncryptedData>"), []);
    }

    const DANGLING_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>X</dc:title><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="nope"/></spine></package>"#;

    /// #97: a spine entry whose idref the manifest doesn't list, by path and from bytes.
    #[test]
    fn a_dangling_spine_idref_says_so() {
        let files = [("META-INF/container.xml", CONTAINER), ("content.opf", DANGLING_OPF)];
        let path = epub_with("dangling.epub", &files);
        assert_eq!(
            open_error(&path),
            format!(
                "couldn't open {}: the spine lists a file the manifest doesn't",
                path.display()
            )
        );

        let bytes: &'static [u8] = Box::leak(zip_bytes(&files).into_boxed_slice());
        assert_eq!(
            Publication::from_bytes(bytes).unwrap_err().to_string(),
            "the spine lists a file the manifest doesn't"
        );
    }

    /// #97: what rbook gives no wording for keeps rbook's own text, after the one path.
    #[test]
    fn an_error_without_our_wording_keeps_rbooks_text() {
        let files = [("META-INF/container.xml", "<container")];
        let path = epub_with("bad-container-xml.epub", &files);
        let bytes: &'static [u8] = Box::leak(zip_bytes(&files).into_boxed_slice());
        let rbook_text = Epub::read(std::io::Cursor::new(bytes))
            .expect_err("rbook rejects it")
            .to_string();

        assert_eq!(
            open_error(&path),
            format!("couldn't open {}: {rbook_text}", path.display())
        );
    }

    /// #97: a file Ook may not read keeps the OS's words (still one path).
    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_keeps_the_operating_systems_words() {
        use std::os::unix::fs::PermissionsExt;
        let path = epub_with("no-permission.epub", &[("a.txt", "x")]);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::File::open(&path).is_ok(); // running as root
        let message = (!readable).then(|| open_error(&path));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        if let Some(message) = message {
            assert_eq!(
                message,
                format!("couldn't open {}: Permission denied (os error 13)", path.display())
            );
        }
    }

    /// #97: `Display` stays plain, but the cause is kept behind `source()` for logs.
    #[test]
    fn the_cause_stays_behind_source() {
        use std::error::Error as _;
        let missing = Publication::open("/no/such/ook-97.epub").unwrap_err();
        assert!(
            missing.source().unwrap().to_string().contains("No such file"),
            "{missing:?}"
        );

        let path = epub_with(
            "dangling-source.epub",
            &[("META-INF/container.xml", CONTAINER), ("content.opf", DANGLING_OPF)],
        );
        assert_eq!(
            Publication::open(&path).unwrap_err().source().unwrap().to_string(),
            Error::DanglingIdref.to_string()
        );
    }
}
