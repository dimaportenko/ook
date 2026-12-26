//! Ported from ook-reader's `src/library/mod.rs` with their names (#102 "Named tests"), its
//! prompt-template tests with them (#248).

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::ai::{GeminiModel, Provider};
use crate::anchor::TextAnchor;

/// Deterministic managed names: `<prefix>-1`, `<prefix>-2`, … A reopened library gets another
/// prefix, as a new UUID source would never repeat an old name.
fn names(prefix: &'static str) -> Names {
    let next = AtomicU32::new(0);
    Arc::new(move || format!("{prefix}-{}", next.fetch_add(1, Ordering::Relaxed) + 1))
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

/// Every file in `books/` and its `.staging/`, sorted, as `name` or `.staging/name`.
fn stored_files(books_dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for (dir, prefix) in [(books_dir.to_path_buf(), ""), (books_dir.join(".staging"), ".staging/")] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                found.push(format!("{prefix}{}", entry.file_name().to_string_lossy()));
            }
        }
    }
    found.sort();
    found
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

    // The copy and its cover, one row: nothing leaked (staging included), nothing duplicated.
    let mut expected = vec![second.file_name.clone(), second.cover_name.clone().unwrap()];
    expected.sort();
    assert_eq!(stored_files(&books_dir), expected);
    assert_eq!(library.list().expect("list succeeds"), vec![second]);
}

/// ADR-0006: the upsert key is the canonical source path, so the same file reached through a
/// symlinked folder (macOS's `/tmp`, a linked `~/Books`) is the same book, not a second one.
#[test]
fn the_upsert_key_is_the_canonical_source_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let first = library.add_from_path(&source, 1_000).expect("first import");

    let linked = tempfile::tempdir().expect("temp dir");
    std::os::unix::fs::symlink(dir.path(), linked.path().join("books-link")).unwrap();
    let respelled = linked.path().join("books-link").join(source.file_name().unwrap());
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
    let (library, source, _) = library_with_source(&dir);

    let first = library.add_from_path(&source, 1_000).expect("first import");
    let second = library.add_from_path(&source, 2_000).expect("reimport");

    let first_cover = first.cover_name.expect("first import has a cover");
    let second_cover = second.cover_name.expect("reimport has a cover");

    // Same book, fresh files: the old cover is gone, the new one exists.
    assert_ne!(second_cover, first_cover);
    assert!(!path(&library, &first_cover).exists());
    assert!(path(&library, &second_cover).exists());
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

    // The day it joined the library isn't fresh metadata: a reimport keeps it.
    let second = library.add_from_path(&source, 2_000).expect("reimport");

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
    let leftovers = stored_files(&dir.path().join("books"));
    assert!(
        leftovers.is_empty(),
        "a failed import must not leak its copy: {leftovers:?}"
    );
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

/// Spec story 20, GLOSSARY "Import": re-importing a book keeps the reader's place in it.
#[test]
fn reimport_keeps_the_reading_position() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    library
        .save_position(book.id, &position(3, &[2, 5], 17), 1_500)
        .expect("save");

    let again = library.add_from_path(&source, 2_000).expect("reimport");

    assert_eq!(again.id, book.id);
    assert_eq!(library.position(book.id).expect("read"), Some(position(3, &[2, 5], 17)));
}

/// Picking a broken file at a book's path never costs the reader the copy they already have.
#[test]
fn a_failed_reimport_keeps_the_book_as_it_was() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    library
        .save_position(book.id, &position(3, &[2, 5], 17), 1_500)
        .expect("save");
    std::fs::write(&source, b"not an epub any more").unwrap();

    let error = library.add_from_path(&source, 2_000).unwrap_err();

    assert!(matches!(error, Error::Epub(_)), "got {error:?}");
    assert_eq!(library.list().expect("list"), vec![book.clone()]);
    Publication::open(path(&library, &book.file_name)).expect("the old copy still opens");
    let cover = book.cover_name.as_deref().expect("the fixture has a cover");
    assert!(path(&library, cover).exists(), "the old cover is kept");
    assert_eq!(library.position(book.id).expect("read"), Some(position(3, &[2, 5], 17)));
    assert_eq!(stored_files(&books_dir).len(), 2, "{:?}", stored_files(&books_dir));
}

/// Ids are never reused (AUTOINCREMENT, #118's review): a cache or a late write keyed on a
/// deleted book's id can't land on a newer book.
#[test]
fn a_new_book_never_reuses_a_deleted_books_id() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, first_source, _) = library_with_source(&dir);
    let second_source = second_source(&dir);
    library.add_from_path(&first_source, 1_000).expect("first import");
    let newest = library.add_from_path(&second_source, 2_000).expect("second import");
    assert!(library.remove(newest.id).expect("remove"));

    let next = library.add_from_path(&second_source, 3_000).expect("import again");

    assert!(next.id > newest.id, "{} reuses {}", next.id, newest.id);
}

/// A crash or kill mid-import leaves its copy in `books/.staging/`; the next open clears it,
/// so nothing lingers where the user can't reach it (spec story 36).
#[test]
fn leftover_staged_files_are_cleared_on_open() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, books_dir) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    drop(library);
    std::fs::create_dir_all(books_dir.join(".staging")).unwrap();
    std::fs::write(books_dir.join(".staging/killed.epub"), b"half a copy").unwrap();
    std::fs::write(books_dir.join(".staging/killed.cover.jpg"), b"a cover").unwrap();

    let library = open(dir.path(), "b");

    let mut expected = vec![book.file_name.clone(), book.cover_name.clone().unwrap()];
    expected.sort();
    assert_eq!(stored_files(&books_dir), expected);
    assert_eq!(library.list().expect("list"), vec![book]);
}

/// Removing a book, or importing it again, takes the note on its old cover with it (#430).
#[test]
fn a_book_that_goes_takes_the_note_on_its_cover() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let killed = |book: &Book| {
        let cover = book.cover_name.as_deref().expect("a cover");
        library.cover_notes("build").begin(cover, 0);
        assert_eq!(library.cover_notes("build").strikes().len(), 1);
    };
    let book = library.add_from_path(&source, 1_000).expect("import");
    killed(&book);

    let again = library.add_from_path(&source, 2_000).expect("import again");
    assert!(library.cover_notes("build").strikes().is_empty(), "imported again");

    killed(&again);
    library.remove(again.id).expect("remove");
    assert!(library.cover_notes("build").strikes().is_empty(), "removed");
}

/// A bad row can't reach outside the notes' folder, as it can't outside `books/`: a cover name that
/// leads to the database leaves it there when its book is imported again and when it's removed.
#[test]
fn a_cover_name_that_leads_out_of_the_notes_folder_deletes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    // The folder has to be there for `..` to lead out of it.
    library.cover_notes("build").begin("other.jpg", 0);
    let row = rusqlite::Connection::open(dir.path().join(db::DB_FILENAME)).unwrap();
    let stray = dir.path().join("stray");
    for step in ["imported again", "removed"] {
        std::fs::write(&stray, "kept").unwrap();
        row.execute("UPDATE books SET cover_name = '../stray'", []).unwrap();
        match step {
            "removed" => assert!(library.remove(book.id).expect("remove")),
            _ => assert_eq!(library.add_from_path(&source, 2_000).expect("import").id, book.id),
        }
        assert_eq!(std::fs::read(&stray).unwrap_or_default(), b"kept", "{step}");
    }
}

/// A name source that repeats a stem gets an error, never another book's file overwritten:
/// staging opens its copy with `create_new`, and commit won't move onto an existing file.
#[test]
fn a_repeated_managed_name_never_overwrites_another_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = Config::from_app_dir(dir.path().to_path_buf());
    let library = Library::open(&config, Arc::new(|| "same".to_owned())).expect("library opens");
    let importer = library.importer();
    let source = dir.path().join("holmes-source.epub");
    std::fs::copy(holmes(), &source).unwrap();
    let other = second_source(&dir);

    let staged = importer.stage(&source).expect("first stage");
    let clash = importer.stage(&other).unwrap_err();
    assert!(
        matches!(&clash, Error::Io(e) if e.kind() == std::io::ErrorKind::AlreadyExists),
        "{clash:?}"
    );
    let book = library.commit(staged, 1_000).expect("the first stage still commits");

    let clash = library.add_from_path(&other, 2_000).unwrap_err();

    assert!(
        matches!(&clash, Error::Io(e) if e.kind() == std::io::ErrorKind::AlreadyExists),
        "{clash:?}"
    );
    assert_eq!(library.list().expect("list"), vec![book.clone()]);
    Publication::open(path(&library, &book.file_name)).expect("the first book's copy is intact");
    assert_eq!(stored_files(&config.books_dir), ["same.cover.jpg", "same.epub"]);
}

/// What one position save costs the UI thread (#108: the book view saves on every turn, on the
/// UI thread, through the library's one connection): 500 saves of a moving position into a
/// file-backed library, as `just perf` prints them. Gates nothing.
#[test]
#[ignore = "timing: `just perf`"]
fn save_position_timing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    let mut micros: Vec<u128> = (0..500)
        .map(|i| {
            let moved = position(2 + i % 5, &[0, 3], i * 40);
            let start = std::time::Instant::now();
            library.save_position(book.id, &moved, 2_000 + i as i64).expect("save");
            start.elapsed().as_micros()
        })
        .collect();
    micros.sort_unstable();
    let at = |q: f64| micros[((micros.len() - 1) as f64 * q) as usize];
    println!(
        "save_position: median {} µs, p95 {} µs, p99 {} µs, max {} µs (500 saves)",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    );
}

/// Settings saved in a file-backed library read back after it reopens, and the latest save wins
/// (ook-reader's test, through the library's own connection).
#[test]
fn settings_round_trip_and_the_latest_save_wins() {
    use crate::{FontFamily, ReadingSettings, Theme, Typography};
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "s");
    assert_eq!(library.settings().expect("no row yet"), ReadingSettings::default());

    let saved = ReadingSettings {
        theme: Theme::Night,
        typography: Typography {
            font_family: FontFamily::Humanist,
            font_size: 125,
            line_height: 170,
            page_margins: 150,
            max_line_length: 55,
        },
    };
    library.save_settings(&saved).expect("first save");
    assert_eq!(library.settings().expect("first read"), saved);

    let latest = ReadingSettings {
        theme: Theme::Sepia,
        ..saved
    };
    library.save_settings(&latest).expect("second save");
    drop(library);
    assert_eq!(open(dir.path(), "s").settings().expect("read after reopening"), latest);
}

/// ook-reader's test widened (#203): every field falls back to its own default when this build
/// can't read it (an unknown slug, a number out of range or not stored at all), and the fields
/// around it keep their stored values.
#[test]
fn an_unknown_stored_theme_slug_falls_back_to_the_default() {
    use crate::{FontFamily, ReadingSettings, Theme, Typography};
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "s");
    let stored = ReadingSettings {
        theme: Theme::Night,
        typography: Typography {
            font_family: FontFamily::Sans,
            font_size: 150,
            line_height: 180,
            page_margins: 75,
            max_line_length: 50,
        },
    };
    let default = ReadingSettings::default();
    let field = |read: &ReadingSettings, i: usize| match i {
        0 => format!("{:?}", read.theme),
        1 => format!("{:?}", read.typography.font_family),
        2 => read.typography.font_size.to_string(),
        3 => read.typography.line_height.to_string(),
        4 => read.typography.page_margins.to_string(),
        _ => read.typography.max_line_length.to_string(),
    };
    let columns = [
        "theme",
        "font_family",
        "font_size",
        "line_height",
        "page_margins",
        "max_line_length",
    ];
    let bad = [
        ("theme", "'chartreuse'"),
        ("theme", "NULL"),
        ("font_family", "'comic-sans'"),
        ("font_size", "500"),
        ("font_size", "-25"),
        ("font_size", "NULL"),
        ("line_height", "99"),
        ("line_height", "201"),
        ("page_margins", "25"),
        ("max_line_length", "1000"),
    ];
    let conn = rusqlite::Connection::open(dir.path().join(super::db::DB_FILENAME)).expect("a second connection");
    for (column, value) in bad {
        library.save_settings(&stored).expect("seed the row");
        let sql = format!("UPDATE settings SET {column} = {value} WHERE id = 1");
        conn.execute(&sql, []).expect("damage the field");
        let read = library.settings().expect("a damaged field still reads");
        for (i, name) in columns.iter().enumerate() {
            let expected = if *name == column { &default } else { &stored };
            assert_eq!(field(&read, i), field(expected, i), "{name} after {column} = {value}");
        }
    }
}

/// What one settings save costs the UI thread (#203: each change saves, on the UI thread, through
/// the library's one connection), as `save_position_timing`: 500 saves of changing settings into
/// a file-backed library, as `just perf` prints them. Gates nothing.
#[test]
#[ignore = "timing: `just perf`"]
fn settings_save_timing() {
    use crate::{ReadingSettings, Theme};
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "s");
    let mut settings = ReadingSettings::default();
    let mut micros: Vec<u128> = (0..500)
        .map(|i| {
            settings.theme = Theme::ALL[i % 3];
            if i % 2 == 0 {
                settings.typography.zoom_in();
            } else {
                settings.typography.zoom_out();
            }
            let start = std::time::Instant::now();
            library.save_settings(&settings).expect("save");
            start.elapsed().as_micros()
        })
        .collect();
    micros.sort_unstable();
    let at = |q: f64| micros[((micros.len() - 1) as f64 * q) as usize];
    println!(
        "save_settings: median {} µs, p95 {} µs, p99 {} µs, max {} µs (500 saves)",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    );
}

/// The scope's own template, or `None` while it follows (ook-reader's `own_template`).
fn own_template(library: &Library, scope: PromptTemplateScope) -> Option<String> {
    let view = library.prompt_template(scope).expect("read");
    view.custom.then_some(view.text)
}

#[test]
fn the_effective_prompt_template_is_the_default_when_nothing_is_set() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");

    assert_eq!(own_template(&library, PromptTemplateScope::Global), None);
    assert_eq!(
        library
            .prompt_template(PromptTemplateScope::Book(book.id))
            .unwrap()
            .text,
        DEFAULT_PROMPT_TEMPLATE
    );
}

#[test]
fn a_saved_global_prompt_template_is_effective_and_survives_reopening() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");

    library
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection} from {title}")
        .expect("save the global template");
    assert_eq!(
        library
            .prompt_template(PromptTemplateScope::Book(book.id))
            .unwrap()
            .text,
        "Explain {selection} from {title}"
    );
    drop(library);

    let library = open(dir.path(), "b");
    assert_eq!(
        own_template(&library, PromptTemplateScope::Global).as_deref(),
        Some("Explain {selection} from {title}")
    );
    assert_eq!(
        library
            .prompt_template(PromptTemplateScope::Book(book.id))
            .unwrap()
            .text,
        "Explain {selection} from {title}"
    );
}

#[test]
fn saving_blank_or_default_text_leaves_the_global_prompt_template_not_set() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, _, _) = library_with_source(&dir);
    // The default with its trailing line break gone, as an editor may leave it: still the default.
    let trimmed_default = DEFAULT_PROMPT_TEMPLATE.trim();

    for not_a_template in ["", "  \n\t ", DEFAULT_PROMPT_TEMPLATE, trimmed_default] {
        library
            .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
            .expect("save a custom template");
        library
            .save_prompt_template(PromptTemplateScope::Global, not_a_template)
            .expect("save text that is not a template");

        assert_eq!(
            own_template(&library, PromptTemplateScope::Global),
            None,
            "{not_a_template:?} should leave the global template not set"
        );
        assert_eq!(
            library.prompt_template(PromptTemplateScope::Global).unwrap().text,
            DEFAULT_PROMPT_TEMPLATE
        );
    }
}

#[test]
fn resetting_the_global_prompt_template_returns_to_the_default() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, _, _) = library_with_source(&dir);
    library
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
        .expect("save a custom template");

    library
        .reset_prompt_template(PromptTemplateScope::Global)
        .expect("reset to default");

    assert_eq!(
        library.prompt_template(PromptTemplateScope::Global).unwrap(),
        PromptTemplateView::default()
    );
}

/// Ported from ook-reader: a book inherits the global template, so the global text (trimmed) or a
/// blank one saved for the book means "follow", and it then follows later global edits.
#[test]
fn saving_blank_or_inherited_text_leaves_the_book_prompt_template_not_set() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    let scope = PromptTemplateScope::Book(book.id);

    for not_a_template in ["", "  \n\t ", DEFAULT_PROMPT_TEMPLATE] {
        library.save_prompt_template(scope, "Summarise {selection}").unwrap();
        library.save_prompt_template(scope, not_a_template).unwrap();
        assert_eq!(own_template(&library, scope), None, "{not_a_template:?}");
    }

    library
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
        .unwrap();
    library.save_prompt_template(scope, "Summarise {selection}").unwrap();
    library.save_prompt_template(scope, "Explain {selection}\n").unwrap();
    assert_eq!(own_template(&library, scope), None, "the global text again");

    library
        .save_prompt_template(PromptTemplateScope::Global, "Translate {selection}")
        .unwrap();
    assert_eq!(library.prompt_template(scope).unwrap().text, "Translate {selection}");
}

/// #248: a book's own template goes with the book (`ON DELETE CASCADE`), so nothing is left behind
/// (#244's story 20), and the global template stays.
#[test]
fn deleting_a_book_drops_its_template() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (library, source, _) = library_with_source(&dir);
    let book = library.add_from_path(&source, 1_000).expect("import");
    library
        .save_prompt_template(PromptTemplateScope::Global, "Explain {selection}")
        .unwrap();
    library
        .save_prompt_template(PromptTemplateScope::Book(book.id), "Summarise {selection}")
        .unwrap();

    assert!(library.remove(book.id).expect("remove book"));

    assert_eq!(
        library.db.prompt_template(PromptTemplateScope::Book(book.id)).unwrap(),
        None
    );
    assert_eq!(
        own_template(&library, PromptTemplateScope::Global).as_deref(),
        Some("Explain {selection}")
    );
}

/// Decision 2 on #244: with nothing picked the chat model is Luna, a pick the catalogue offers is
/// kept, and one it no longer offers (a model an update removed) falls back to Luna.
#[test]
fn a_pick_the_catalogue_no_longer_offers_falls_back_to_the_default() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = open(dir.path(), "a");
    assert_eq!(library.chat_model().unwrap(), ChatModel::luna(), "nothing picked");

    library.save_chat_model(&ChatModel::luna()).unwrap();
    assert_eq!(library.chat_model().unwrap(), ChatModel::luna(), "an offered pick");
    let flash = ChatModel::gemini(GeminiModel::Flash);
    library.save_chat_model(&flash).unwrap();
    assert_eq!(library.chat_model().unwrap(), flash, "an offered Gemini pick");

    let gone = ChatModel {
        provider: Provider::OpenAi,
        id: "gpt-5-retired".to_owned(),
    };
    library.save_chat_model(&gone).unwrap();
    assert_eq!(library.chat_model().unwrap(), ChatModel::default(), "a removed model");
}
