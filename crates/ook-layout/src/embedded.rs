//! A book's embedded fonts (#183): reading one `@font-face` source into a font parley can
//! register. Its bytes come from the publication, are de-obfuscated when `META-INF/encryption.xml`
//! lists them (IDPF's and Adobe's font obfuscation; any other algorithm is DRM and the file is
//! skipped), then sniffed: TrueType and OpenType (and a collection) are used as they are, WOFF and
//! WOFF2 are decoded to sfnt first (`wuff`). Anything that fails is an error the caller logs and
//! skips: a font never fails the book.

use ook_core::Publication;
use ook_core::epub::{ADOBE_OBFUSCATION, Encrypted, IDPF_OBFUSCATION};

use crate::ResourceResolver;

/// What a book's fonts need from its publication, read at open: the manifest's stylesheets (whose
/// `@font-face` rules register), the unique identifier (the obfuscation key) and the encryption
/// entries.
#[derive(Clone, Debug, Default)]
pub struct BookFonts {
    /// Zip paths of the manifest's `text/css` items, in manifest order.
    pub stylesheets: Vec<String>,
    pub identifier: Option<String>,
    pub encrypted: Vec<Encrypted>,
}

impl BookFonts {
    pub fn of(book: &Publication) -> BookFonts {
        BookFonts {
            stylesheets: book.stylesheets(),
            identifier: book.unique_identifier(),
            encrypted: book.encrypted(),
        }
    }
}

/// How many bytes each obfuscation scheme XORs at a file's start.
const IDPF_LENGTH: usize = 1040;
const ADOBE_LENGTH: usize = 1024;

/// The font at zip path `href` as an sfnt (TrueType, OpenType or a collection), or why not.
pub(crate) fn load(href: &str, resources: &dyn ResourceResolver, book: &BookFonts) -> Result<Vec<u8>, String> {
    let mut bytes = resources.resource(href).ok_or("no such file")?;
    if let Some(entry) = book.encrypted.iter().find(|e| e.href == href) {
        deobfuscate(&mut bytes, &entry.algorithm, book.identifier.as_deref())?;
    }
    sfnt(bytes)
}

/// Undoes `algorithm`'s obfuscation of `bytes` in place, keyed by the package's identifier.
fn deobfuscate(bytes: &mut [u8], algorithm: &str, identifier: Option<&str>) -> Result<(), String> {
    let identifier = identifier.ok_or("obfuscated, but the package has no unique identifier")?;
    let (key, length): (Vec<u8>, usize) = match algorithm {
        IDPF_OBFUSCATION => (idpf_key(identifier).to_vec(), IDPF_LENGTH),
        ADOBE_OBFUSCATION => (
            adobe_key(identifier)
                .ok_or("Adobe-obfuscated, but the unique identifier isn't a UUID")?
                .to_vec(),
            ADOBE_LENGTH,
        ),
        other => return Err(format!("encrypted with {other}, which only its DRM can read")),
    };
    for (i, b) in bytes.iter_mut().take(length).enumerate() {
        *b ^= key[i % key.len()];
    }
    Ok(())
}

/// IDPF's key: the SHA-1 of the unique identifier with its whitespace (space, tab, CR, LF)
/// removed.
fn idpf_key(identifier: &str) -> [u8; 20] {
    let stripped: String = identifier
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect();
    sha1_smol::Sha1::from(stripped.as_bytes()).digest().bytes()
}

/// Adobe's key: the 16 bytes of the UUID in the identifier (`urn:uuid:` and dashes dropped).
fn adobe_key(identifier: &str) -> Option<[u8; 16]> {
    let id = identifier.trim();
    let id = id
        .get(..9)
        .filter(|p| p.eq_ignore_ascii_case("urn:uuid:"))
        .map_or(id, |_| &id[9..]);
    let hex: Vec<u8> = id.bytes().filter(|&b| b != b'-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut key = [0u8; 16];
    for (i, pair) in hex.chunks(2).enumerate() {
        key[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// `bytes` as an sfnt, by their first four bytes: TrueType (`0x00010000`, `true`), OpenType
/// (`OTTO`) and collections (`ttcf`) as they are, WOFF (`wOFF`) and WOFF2 (`wOF2`) decoded.
fn sfnt(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    match bytes.get(..4) {
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf") => Ok(bytes),
        Some(b"wOFF") => wuff::decompress_woff1(&bytes).map_err(|e| format!("WOFF doesn't decode: {e:?}")),
        Some(b"wOF2") => wuff::decompress_woff2(&bytes).map_err(|e| format!("WOFF2 doesn't decode: {e:?}")),
        _ => Err("not a font format the reader reads (TrueType, OpenType, WOFF, WOFF2)".into()),
    }
}
