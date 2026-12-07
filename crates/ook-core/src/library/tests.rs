//! Ported from ook-reader's `src/library/mod.rs` with their names (#102 "Named tests"). Its
//! prompt-template tests wait for slice 10.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::anchor::TextAnchor;

/// Deterministic managed names: `<prefix>-1`, `<prefix>-2`, … A reopened library gets another
/// prefix, as a new UUID source would never repeat an old name.
fn names(prefix: &'static str) -> Names {
    let next = AtomicU32::new(0);
    Box::new(move || format!("{prefix}-{}", next.fetch_add(1, Ordering::Relaxed) + 1))
}

fn holmes() -> PathBuf {
    ook_testkit::fixture("pg1661.epub")
}

fn open(app_dir: &Path, prefix: &'static str) -> Library {
    Library::open(&Config::from_app_dir(app_dir.to_path_buf()), names(prefix)).expect("library opens")
}

fn path(library: &Library, name: &str) -> PathBuf {
    library.file_path(name).expect("a stored name is bare")
}

fn library_with_source(dir: &tempfile::TempDir) -> (Library, PathBuf, PathBuf) {
    let library = open(dir.path(), "a");
    let source = dir.path().join("holmes-source.epub");
    std::fs::copy(holmes(), &source).expect("fixture source");
    (library, source, dir.path().join("books"))
}

fn second_source(dir: &tempfile::TempDir) -> PathBuf {
    let source = dir.path().join("holmes-second-source.epub");
    std::fs::copy(holmes(), &source).expect("second fixture source");
    source
}

fn position(spine_index: usize, path: &[u32], offset: usize) -> Position {
    Position {
        spine_index,
        anchor: TextAnchor {
            path: path.to_vec(),
            offset,
        },
    }
}

/// A minimal EPUB 2 whose cover is `cover` (href, media type, bytes), built in the test.
fn epub_with_cover(cover: (&str, &str, &[u8])) -> Vec<u8> {
    let (href, media_type, bytes) = cover;
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">cover-test</dc:identifier><dc:title>Covered</dc:title><dc:language>en</dc:language><meta name="cover" content="cover-image"/></metadata><manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="cover-image" href="{href}" media-type="{media_type}"/></manifest><spine><itemref idref="one"/></spine></package>"#
    );
    let files: [(&str, &[u8]); 5] = [
        ("mimetype", b"application/epub+zip"),
        (
            "META-INF/container.xml",
            br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        ("content.opf", opf.as_bytes()),
        (
            "one.xhtml",
            br#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#,
        ),
        (href, bytes),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in files {
        zip.start_file(name, stored).unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn add_then_list_round_trips_books() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, first_source, books_dir) = library_with_source(&dir);
    let second_source = second_source(&dir);

    let first = library.add_from_path(&first_source, 1_000).expect("first import");
    let second = library.add_from_path(&second_source, 2_000).expect("second import");

    // Distinct source paths are distinct books, with metadata read from the file.
    assert_ne!(first.id, second.id);
    assert!(path(&library, &first.file_name).starts_with(&books_dir));
    assert_eq!(first.title, "The Adventures of Sherlock Holmes");
    assert_eq!(first.author.as_deref(), Some("Arthur Conan Doyle"));

    let books = library.list().expect("list succeeds");
    assert_eq!(books.len(), 2);
    assert!(books.contains(&first));
    assert!(books.contains(&second));
}

#[test]
fn file_backed_library_survives_reopen_and_reimport_is_idempotent() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let first = library.add_from_path(&source, 1_000).expect("first import");
    drop(library);

    let library = open(dir.path(), "b");
    let second = library.add_from_path(&source, 2_000).expect("second import");
    let books = library.list().expect("list succeeds");

    assert_eq!(second.id, first.id);
    assert_eq!(books, vec![second]);
}

#[test]
fn remove_drops_the_row_and_is_a_noop_for_unknown_ids() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, first_source, _) = library_with_source(&dir);
    let second_source = second_source(&dir);
    let first = library.add_from_path(&first_source, 1_000).expect("first import");
    let second = library.add_from_path(&second_source, 2_000).expect("second import");

    // Remove by the database's id, not by path.
    assert!(library.remove(first.id).expect("remove succeeds"));
    assert_eq!(library.list().expect("list succeeds"), vec![second]);

    // Unknown id: no error, no change, reports false.
    assert!(!library.remove(first.id).expect("missing id is Ok(false)"));
    assert_eq!(library.list().expect("list still one").len(), 1);
}

#[test]
fn import_opens_from_managed_copy_after_source_is_deleted() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);
    let added = library.add_from_path(&source, 1_000).expect("import succeeds");

    assert!(path(&library, &added.file_name).starts_with(&books_dir));
    assert_ne!(path(&library, &added.file_name), source);

    std::fs::remove_file(&source).expect("delete source");
    let book = Publication::open(path(&library, &added.file_name)).expect("managed copy opens");

    assert_eq!(book.metadata().title, added.title);
}

#[test]
fn reimport_replaces_the_managed_copy_without_leaking_the_old_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);
    let first = library.add_from_path(&source, 1_000).expect("first import");
    let second = library.add_from_path(&source, 2_000).expect("reimport");

    // Same book, fresh bytes: id stable, managed copy replaced.
    assert_eq!(second.id, first.id);
    assert_ne!(second.file_name, first.file_name);
    assert!(!path(&library, &first.file_name).exists());
    assert!(path(&library, &second.file_name).exists());

    // The copy and its cover, one row: nothing leaked, nothing duplicated.
    assert_eq!(std::fs::read_dir(&books_dir).expect("read books dir").count(), 2);
    assert_eq!(library.list().expect("list succeeds"), vec![second]);
}

/// ADR-0006: the upsert key is the canonical source path, so another spelling of the same
/// file (`dir/./book.epub`) is the same book, not a second one.
#[test]
fn the_upsert_key_is_the_canonical_source_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let first = library.add_from_path(&source, 1_000).expect("first import");

    let respelled = dir.path().join(".").join(source.file_name().unwrap());
    let second = library.add_from_path(&respelled, 2_000).expect("reimport");

    assert_eq!(second.id, first.id);
    assert_eq!(library.list().expect("list").len(), 1);
}

#[test]
fn reimport_repairs_a_missing_managed_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let first = library.add_from_path(&source, 1_000).expect("first import");

    // A hand-deleted managed file: the row now points at nothing.
    std::fs::remove_file(path(&library, &first.file_name)).expect("delete managed copy");

    let repaired = library.add_from_path(&source, 1_000).expect("reimport repairs");

    assert_eq!(repaired.id, first.id);
    Publication::open(path(&library, &repaired.file_name)).expect("repaired copy opens");
}

#[test]
fn remove_deletes_the_row_and_managed_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let added = library.add_from_path(&source, 1_000).expect("import succeeds");

    assert!(library.remove(added.id).expect("remove succeeds"));

    assert!(library.list().expect("list succeeds").is_empty());
    assert!(!path(&library, &added.file_name).exists(), "managed copy is deleted");
    assert!(source.exists(), "the user's original source is untouched");
}

#[test]
fn remove_succeeds_when_the_managed_copy_is_already_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let added = library.add_from_path(&source, 1_000).expect("import succeeds");
    std::fs::remove_file(path(&library, &added.file_name)).expect("delete managed copy");

    assert!(
        library.remove(added.id).expect("missing file is not an error"),
        "a stale row is still removable"
    );
    assert!(library.list().expect("list succeeds").is_empty());
}

#[test]
fn add_all_counts_every_source_and_keeps_going_past_a_bad_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let missing = dir.path().join("not-a-book.epub");

    let summary = library.add_all(&[missing, source], 1_000);

    assert_eq!(summary, ImportSummary { added: 1, failed: 1 });
    assert_eq!(library.list().expect("list succeeds").len(), 1);
}

#[test]
fn import_writes_a_cover_file_next_to_the_managed_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);
    let added = library.add_from_path(&source, 1_000).expect("import succeeds");

    let cover_name = added.cover_name.expect("the fixture has a cover");
    assert!(path(&library, &cover_name).starts_with(&books_dir));
    assert!(path(&library, &cover_name).exists());
    // The stored extension maps back to an image type.
    assert!(epub::content_type_for(&cover_name).starts_with("image/"));
}

/// #103: WebP covers are written too (ook-reader skipped them; `ook-layout` now decodes them).
#[test]
fn webp_cover_is_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "a");
    let webp: &[u8] = b"RIFF\x0c\0\0\0WEBPVP8 ";
    let source = dir.path().join("webp-cover.epub");
    std::fs::write(&source, epub_with_cover(("cover.webp", "image/webp", webp))).unwrap();

    let added = library.add_from_path(&source, 1_000).expect("import succeeds");

    let cover_name = added.cover_name.expect("the WebP cover is kept");
    assert_eq!(cover_name, "a-1.cover.webp");
    assert_eq!(epub::content_type_for(&cover_name), "image/webp");
    assert_eq!(std::fs::read(path(&library, &cover_name)).unwrap(), webp);
}

#[test]
fn reimport_replaces_the_cover_without_leaking_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);

    let first = library.add_from_path(&source, 1_000).expect("first import");
    let second = library.add_from_path(&source, 2_000).expect("reimport");

    let first_cover = first.cover_name.expect("first import has a cover");
    let second_cover = second.cover_name.expect("reimport has a cover");

    // Same book, fresh files: the old cover is gone, the new one exists.
    assert_ne!(second_cover, first_cover);
    assert!(!path(&library, &first_cover).exists());
    assert!(path(&library, &second_cover).exists());

    // Exactly one .epub and one cover.
    assert_eq!(std::fs::read_dir(&books_dir).expect("read books dir").count(), 2);
}

#[test]
fn remove_deletes_the_cover_file_too() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let added = library.add_from_path(&source, 1_000).expect("import succeeds");
    let cover_name = added.cover_name.clone().expect("import has a cover");

    assert!(library.remove(added.id).expect("remove succeeds"));

    assert!(library.list().expect("list succeeds").is_empty());
    assert!(!path(&library, &added.file_name).exists(), "managed copy is deleted");
    assert!(!path(&library, &cover_name).exists(), "cover file is deleted");
    assert!(source.exists(), "the user's original source is untouched");
}

#[test]
fn import_stamps_added_at_and_reimport_preserves_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);

    let first = library.add_from_path(&source, 1_000).expect("first import");

    assert_eq!(first.added_at, 1_000);
    assert_eq!(
        first.last_opened_at, None,
        "a freshly imported book has never been opened"
    );

    // Same source path, same row, fresh bytes and metadata…
    let second = library.add_from_path(&source, 2_000).expect("reimport");

    assert_eq!(second.id, first.id);
    assert_ne!(second.file_name, first.file_name);
    // …but the day it joined the library isn't fresh metadata.
    assert_eq!(second.added_at, 1_000);
}

#[test]
fn opening_a_book_floats_it_to_the_top_of_the_list() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, first_source, _) = library_with_source(&dir);
    let second_source = second_source(&dir);

    let older = library.add_from_path(&first_source, 1_000).expect("first import");
    let newer = library.add_from_path(&second_source, 2_000).expect("second import");

    // Nothing opened yet: `added_at` stands in, so the newest import leads.
    let ids: Vec<i64> = library.list().expect("list").iter().map(|b| b.id).collect();
    assert_eq!(ids, vec![newer.id, older.id]);

    // Open the older import, later than either import.
    assert!(
        library.touch_opened(older.id, 3_000).expect("touch succeeds"),
        "an existing row reports true"
    );

    let books = library.list().expect("list");
    assert_eq!(books[0].id, older.id, "the book you just read leads");
    assert_eq!(books[0].last_opened_at, Some(3_000));
    assert_eq!(books[1].last_opened_at, None, "the book you didn't open is untouched");

    // Unknown id: no error, no change, the same contract as `remove`.
    assert!(!library.touch_opened(-1, 4_000).expect("missing id is Ok(false)"));
}

/// Reshaped from ook-reader: a `Position` with an ADR-0003 text anchor, not a CSS selector.
#[test]
fn position_round_trips_and_latest_save_wins() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");

    assert_eq!(library.position(book.id).expect("empty position"), None);

    let first = position(2, &[3], 0);
    library.save_position(book.id, &first, 2_000).expect("first save");
    assert_eq!(library.position(book.id).expect("first read"), Some(first));

    let latest = position(4, &[1, 6], 40);
    library.save_position(book.id, &latest, 3_000).expect("latest save");
    assert_eq!(library.position(book.id).expect("latest read"), Some(latest));
}

#[test]
fn removing_a_book_cascades_to_its_position() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");

    library
        .save_position(book.id, &position(2, &[3], 0), 2_000)
        .expect("save position");
    assert!(library.remove(book.id).expect("remove book"));

    assert_eq!(library.position(book.id).expect("position lookup"), None);
}

#[test]
fn importing_a_file_that_is_not_an_epub_reports_a_matchable_error() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "a");
    let source = dir.path().join("not-a-book.epub");
    std::fs::write(&source, b"definitely not a zip archive").expect("write fixture");

    let error = library.add_from_path(&source, 1_000).unwrap_err();

    assert!(matches!(error, Error::Epub(_)), "got {error:?}");
    assert!(!error.to_string().is_empty(), "Display must carry a cause for logs");
    let leftovers = std::fs::read_dir(dir.path().join("books"))
        .expect("books dir readable")
        .count();
    assert_eq!(leftovers, 0, "a failed import must not leak its managed copy");
}

#[test]
fn books_reopen_after_the_app_directory_moves() {
    let root = tempfile::tempdir().expect("temp dir");
    let source = root.path().join("holmes-source.epub");
    std::fs::copy(holmes(), &source).expect("fixture source");

    let first_home = root.path().join("container-a");
    open(&first_home, "a").add_from_path(&source, 1_000).expect("import");

    let second_home = root.path().join("container-b");
    std::fs::rename(&first_home, &second_home).expect("the container moves");

    let library = open(&second_home, "b");
    let book = library.list().expect("list").pop().expect("the row survived the move");

    assert!(
        !book.file_name.contains(std::path::MAIN_SEPARATOR),
        "the row holds a name, not a path: {}",
        book.file_name,
    );
    Publication::open(path(&library, &book.file_name)).expect("the managed copy opens from its new home");
}

/// Ported from ook-reader's covers-route guard (`covers_route_only_serves_bare_file_names`):
/// a stored name never reaches outside `books/`.
#[test]
fn stored_names_must_be_bare_file_names() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "a");

    assert_eq!(
        library.file_path("abc.cover.jpg").unwrap(),
        dir.path().join("books/abc.cover.jpg")
    );
    for bad in ["../library.sqlite3", "a/b.jpg", "", "..", "/etc/passwd"] {
        assert!(matches!(library.file_path(bad), Err(Error::NotBareName(_))), "{bad:?}");
    }
}
