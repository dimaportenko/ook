//! The library database (ADR-0006): one SQLite file, `library.sqlite3`, in the data folder. WAL,
//! foreign keys on. The schema moves only forward through [`MIGRATIONS`], each applied in one
//! transaction with the version in `PRAGMA user_version`; a database newer than this build is
//! refused before anything writes to it.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::files::ManagedFiles;
use super::{Error, PromptTemplateScope};
use crate::ai::{ChatModel, Provider};
use crate::anchor::{Position, TextAnchor};
use crate::settings::{
    Choice, FONT_SIZE_MAX, FONT_SIZE_MIN, FontFamily, LINE_HEIGHT_MAX, LINE_HEIGHT_MIN, MAX_LINE_LENGTH_MAX,
    MAX_LINE_LENGTH_MIN, PAGE_MARGINS_MAX, PAGE_MARGINS_MIN, ReadingSettings, Theme, Typography, in_range,
};

pub(crate) const DB_FILENAME: &str = "library.sqlite3";

/// Migration `n` (1-based) is `MIGRATIONS[n - 1]`. Append only: a shipped entry never changes.
///
/// `positions.anchor` holds ADR-0003's serialization, and the database version is its version:
/// a change to that format *or to its counting rule* (which children count, how offsets count)
/// ships as a migration that rewrites `positions.anchor`. A changed counting rule still parses,
/// so the unparseable-anchor fallback wouldn't catch it.
const MIGRATIONS: &[&str] = &[
    // 1: the spec's schema (#102), plus AUTOINCREMENT (ids are never reused), STRICT tables and
    // `spine_index >= 0` (#118's review). Rows hold bare file names, never paths.
    "CREATE TABLE books (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_name TEXT NOT NULL UNIQUE,
        source_path TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        author TEXT,
        cover_name TEXT,
        added_at INTEGER NOT NULL,
        last_opened_at INTEGER
    ) STRICT;
    CREATE TABLE positions (
        book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
        spine_index INTEGER NOT NULL CHECK (spine_index >= 0),
        anchor TEXT NOT NULL,
        updated_at INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;",
    // 2: the reading settings (#203), one row for the whole app, as ook-reader's `settings`
    // table holds them (slugs and integers), so slice 12's import maps them one to one. No CHECKs
    // or NOT NULLs: each field is read on its own, and one this build can't use (an unknown slug,
    // a number out of range, a NULL) reads as that field's default (`Db::settings`).
    "CREATE TABLE settings (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        theme TEXT,
        font_family TEXT,
        font_size INTEGER,
        line_height INTEGER,
        page_margins INTEGER,
        max_line_length INTEGER
    ) STRICT;",
    // 3: the chat model and the prompt templates (#248), in ook-reader's shapes so slice 12's
    // import maps them one to one (#11), STRICT as since migration 1. Only new tables: nothing
    // already stored is touched. A book's template goes with the book (`ON DELETE CASCADE`).
    "CREATE TABLE chat_model (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        provider TEXT NOT NULL,
        model_id TEXT NOT NULL
    ) STRICT;
    CREATE TABLE global_prompt_template (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        template TEXT NOT NULL
    ) STRICT;
    CREATE TABLE book_prompt_templates (
        book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
        template TEXT NOT NULL
    ) STRICT;",
];

/// A book in the library, as its row holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// Never reused: a deleted book's id never names another book.
    pub id: i64,
    /// The managed copy's bare file name in `books/`.
    pub file_name: String,
    pub title: String,
    pub author: Option<String>,
    /// The cover's bare file name in `books/`, as the book ships it.
    pub cover_name: Option<String>,
    /// Unix seconds, from the injected clock.
    pub added_at: i64,
    pub last_opened_at: Option<i64>,
}

pub(crate) struct NewBook<'a> {
    pub(crate) file_name: &'a str,
    pub(crate) source_path: &'a str,
    pub(crate) title: &'a str,
    pub(crate) author: Option<&'a str>,
    pub(crate) cover_name: Option<&'a str>,
    pub(crate) added_at: i64,
}

pub(crate) struct Db {
    conn: Connection,
}

impl Db {
    /// Opens (or creates) `library.sqlite3` in `dir` and brings it to the latest version.
    pub(crate) fn open(dir: &Path) -> Result<Db, Error> {
        let path = dir.join(DB_FILENAME);
        let open_error = |source| Error::Open {
            path: path.clone(),
            source,
        };
        let mut conn = Connection::open(&path).map_err(open_error)?;
        // Before anything writes (switching to WAL does): a newer database stays as it was.
        let found: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(open_error)?;
        let latest = MIGRATIONS.len() as i64;
        if found > latest {
            return Err(Error::Newer { path, found, latest });
        }
        conn.pragma_update(None, "journal_mode", "WAL").map_err(open_error)?;
        // A commit doesn't wait on fsync: on the iPhone a position save cost a median 1.65 ms and
        // a p99 of 1.86–2.5 ms under SQLite's default FULL (#111, docs/measurements.md, slice 4).
        // In WAL mode NORMAL still survives the app being killed, which is what the spec needs; a
        // power loss can lose the last commits, never corrupt the database.
        conn.pragma_update(None, "synchronous", "NORMAL").map_err(open_error)?;
        conn.pragma_update(None, "foreign_keys", true).map_err(open_error)?;
        migrate(&mut conn, MIGRATIONS).map_err(open_error)?;
        Ok(Db { conn })
    }

    pub(crate) fn list_books(&self) -> Result<Vec<Book>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, file_name, title, author, cover_name, added_at, last_opened_at
            FROM books
            ORDER BY COALESCE(last_opened_at, added_at) DESC, title",
        )?;
        let books = stmt.query_map([], read_book)?.collect::<Result<_, _>>()?;
        Ok(books)
    }

    /// Inserts a book, or for a `source_path` already there replaces its files and metadata,
    /// keeping its id, `added_at` and position. Returns the book and the files it replaced,
    /// read in the same transaction as the write.
    pub(crate) fn replace_book(&self, book: NewBook<'_>) -> Result<(Book, Option<ManagedFiles>), Error> {
        // One transaction, so the names returned are the ones this write replaced. With one
        // connection on one thread nothing can interleave today, so no test can tell; it keeps
        // the pair honest if a second connection ever appears.
        let tx = self.conn.unchecked_transaction()?;
        let replaced = tx
            .query_row(
                "SELECT file_name, cover_name FROM books WHERE source_path = ?1",
                params![book.source_path],
                read_managed_files,
            )
            .optional()?;
        // An upsert, never INSERT OR REPLACE: REPLACE deletes the row, and the delete cascades
        // to the book's position.
        let stored = tx.query_row(
            "INSERT INTO books (file_name, source_path, title, author, cover_name, added_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(source_path) DO UPDATE SET
                file_name = excluded.file_name,
                title = excluded.title,
                author = excluded.author,
                cover_name = excluded.cover_name
            RETURNING id, file_name, title, author, cover_name, added_at, last_opened_at",
            params![
                book.file_name,
                book.source_path,
                book.title,
                book.author,
                book.cover_name,
                book.added_at
            ],
            read_book,
        )?;
        tx.commit()?;
        Ok((stored, replaced))
    }

    pub(crate) fn touch_opened(&self, id: i64, now: i64) -> Result<bool, Error> {
        let updated = self
            .conn
            .execute("UPDATE books SET last_opened_at = ?2 WHERE id = ?1", params![id, now])?;
        Ok(updated == 1)
    }

    /// Deletes the book (its position goes with it) and returns its files' names.
    pub(crate) fn delete_book(&self, id: i64) -> Result<Option<ManagedFiles>, Error> {
        Ok(self
            .conn
            .query_row(
                "DELETE FROM books WHERE id = ?1 RETURNING file_name, cover_name",
                params![id],
                read_managed_files,
            )
            .optional()?)
    }

    pub(crate) fn save_position(&self, book_id: i64, position: &Position, now: i64) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO positions (book_id, spine_index, anchor, updated_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(book_id) DO UPDATE SET
                spine_index = excluded.spine_index,
                anchor = excluded.anchor,
                updated_at = excluded.updated_at",
            params![book_id, position.spine_index as i64, position.anchor.to_string(), now],
        )?;
        Ok(())
    }

    /// The book's stored position. An anchor that doesn't parse reads as its chapter's start.
    pub(crate) fn position(&self, book_id: i64) -> Result<Option<Position>, Error> {
        let row: Option<(usize, String)> = self
            .conn
            .query_row(
                "SELECT spine_index, anchor FROM positions WHERE book_id = ?1",
                params![book_id],
                |row| {
                    // `CHECK (spine_index >= 0)` makes a negative value unstorable, so this
                    // conversion can't fail on a database this code wrote.
                    let spine_index: i64 = row.get(0)?;
                    let spine_index = usize::try_from(spine_index).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(error))
                    })?;
                    Ok((spine_index, row.get(1)?))
                },
            )
            .optional()?;
        Ok(row.map(|(spine_index, anchor)| Position {
            spine_index,
            anchor: anchor.parse().unwrap_or_else(|error| {
                log::warn!("book {book_id}: stored position {error}; opening at its chapter's start");
                TextAnchor::default()
            }),
        }))
    }
}

impl Db {
    /// Stores the reading settings, replacing the last ones: one upsert, as a position save is.
    pub(crate) fn save_settings(&self, settings: &ReadingSettings) -> Result<(), Error> {
        let t = &settings.typography;
        self.conn.execute(
            "INSERT INTO settings
                (id, theme, font_family, font_size, line_height, page_margins, max_line_length)
            VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(id) DO UPDATE SET
                theme = excluded.theme,
                font_family = excluded.font_family,
                font_size = excluded.font_size,
                line_height = excluded.line_height,
                page_margins = excluded.page_margins,
                max_line_length = excluded.max_line_length",
            params![
                settings.theme.slug(),
                t.font_family.slug(),
                t.font_size,
                t.line_height,
                t.page_margins,
                t.max_line_length,
            ],
        )?;
        Ok(())
    }

    /// The stored reading settings, or `None` before the first save. Each field is read on its
    /// own: an unknown slug, a number outside its setting's limits or a missing value reads as
    /// that field's default, never the whole row's.
    pub(crate) fn settings(&self) -> Result<Option<ReadingSettings>, Error> {
        let row = self
            .conn
            .query_row(
                "SELECT theme, font_family, font_size, line_height, page_margins, max_line_length
                FROM settings WHERE id = 1",
                [],
                |row| {
                    let slug = |i: usize| row.get::<_, Option<String>>(i);
                    let number = |i: usize| row.get::<_, Option<i64>>(i);
                    Ok((slug(0)?, slug(1)?, [number(2)?, number(3)?, number(4)?, number(5)?]))
                },
            )
            .optional()?;
        Ok(row.map(|(theme, font, [size, height, margins, length])| {
            let default = Typography::default();
            let number =
                |value: Option<i64>, min, max, fallback| value.and_then(|v| in_range(v, min, max)).unwrap_or(fallback);
            ReadingSettings {
                theme: theme.map_or_else(Theme::default, |s| Theme::from_slug(&s)),
                typography: Typography {
                    font_family: font.map_or_else(FontFamily::default, |s| FontFamily::from_slug(&s)),
                    font_size: number(size, FONT_SIZE_MIN, FONT_SIZE_MAX, default.font_size),
                    line_height: number(height, LINE_HEIGHT_MIN, LINE_HEIGHT_MAX, default.line_height),
                    page_margins: number(margins, PAGE_MARGINS_MIN, PAGE_MARGINS_MAX, default.page_margins),
                    max_line_length: number(
                        length,
                        MAX_LINE_LENGTH_MIN,
                        MAX_LINE_LENGTH_MAX,
                        default.max_line_length,
                    ),
                },
            }
        }))
    }
}

/// The chat model (#248), ported from ook-reader's `src/db/chat_model.rs`.
impl Db {
    pub(crate) fn save_chat_model(&self, model: &ChatModel) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO chat_model (id, provider, model_id)
            VALUES (1, ?1, ?2)
            ON CONFLICT(id) DO UPDATE SET
                provider = excluded.provider,
                model_id = excluded.model_id",
            params![model.provider.slug(), model.id],
        )?;
        Ok(())
    }

    /// The saved pick, or `None` before the first pick. A provider this build doesn't know (ook-reader's
    /// removed `opencode-zen`, say) reads as no pick.
    pub(crate) fn chat_model(&self) -> Result<Option<ChatModel>, Error> {
        let row = self
            .conn
            .query_row("SELECT provider, model_id FROM chat_model WHERE id = 1", [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .optional()?;
        Ok(row.and_then(|(provider, id)| Provider::from_slug(&provider).map(|provider| ChatModel { provider, id })))
    }
}

/// The prompt templates' rows (#248), ported from ook-reader's `src/db/prompt_templates.rs`: a
/// row is a template of its own; no row means the scope follows the one it inherits.
impl Db {
    pub(crate) fn save_prompt_template(&self, scope: PromptTemplateScope, template: &str) -> Result<(), Error> {
        match scope {
            PromptTemplateScope::Global => self.conn.execute(
                "INSERT INTO global_prompt_template (id, template)
                VALUES (1, ?1)
                ON CONFLICT(id) DO UPDATE SET template = excluded.template",
                params![template],
            )?,
            PromptTemplateScope::Book(book_id) => self.conn.execute(
                "INSERT INTO book_prompt_templates (book_id, template)
                VALUES (?1, ?2)
                ON CONFLICT(book_id) DO UPDATE SET template = excluded.template",
                params![book_id, template],
            )?,
        };
        Ok(())
    }

    pub(crate) fn clear_prompt_template(&self, scope: PromptTemplateScope) -> Result<(), Error> {
        match scope {
            PromptTemplateScope::Global => self
                .conn
                .execute("DELETE FROM global_prompt_template WHERE id = 1", [])?,
            PromptTemplateScope::Book(book_id) => self
                .conn
                .execute("DELETE FROM book_prompt_templates WHERE book_id = ?1", params![book_id])?,
        };
        Ok(())
    }

    /// The scope's own template, or `None` while it follows.
    pub(crate) fn prompt_template(&self, scope: PromptTemplateScope) -> Result<Option<String>, Error> {
        Ok(match scope {
            PromptTemplateScope::Global => self
                .conn
                .query_row("SELECT template FROM global_prompt_template WHERE id = 1", [], |row| {
                    row.get(0)
                })
                .optional()?,
            PromptTemplateScope::Book(book_id) => self
                .conn
                .query_row(
                    "SELECT template FROM book_prompt_templates WHERE book_id = ?1",
                    params![book_id],
                    |row| row.get(0),
                )
                .optional()?,
        })
    }
}

/// Applies the migrations past the database's `user_version`, each in its own transaction.
fn migrate(conn: &mut Connection, migrations: &[&str]) -> rusqlite::Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (done, sql) in migrations.iter().enumerate().skip(version.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", done as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

fn read_book(row: &Row<'_>) -> rusqlite::Result<Book> {
    Ok(Book {
        id: row.get(0)?,
        file_name: row.get(1)?,
        title: row.get(2)?,
        author: row.get(3)?,
        cover_name: row.get(4)?,
        added_at: row.get(5)?,
        last_opened_at: row.get(6)?,
    })
}

fn read_managed_files(row: &Row<'_>) -> rusqlite::Result<ManagedFiles> {
    Ok(ManagedFiles {
        book: row.get(0)?,
        cover: row.get(1)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_version(conn: &Connection) -> i64 {
        conn.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap()
    }

    fn columns(conn: &Connection, table: &str) -> Vec<String> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
        stmt.query_map([], |row| row.get(1))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn db_with_a_book(dir: &Path) -> Db {
        let db = Db::open(dir).expect("db opens");
        db.conn
            .execute(
                "INSERT INTO books (id, file_name, source_path, title, added_at)
                VALUES (1, 'managed.epub', 'source.epub', 'A Book', 0)",
                [],
            )
            .expect("a book for the position to hang off");
        db
    }

    /// ADR-0006: a fresh folder gets every table of the spec's schema at the latest version, in
    /// WAL with `synchronous = NORMAL` (#111), and opening it again runs nothing (a rerun `CREATE
    /// TABLE` would fail).
    #[test]
    fn migrations_apply_from_empty() {
        let dir = tempfile::tempdir().expect("temp dir");

        let db = Db::open(dir.path()).expect("a fresh folder opens");

        assert_eq!(user_version(&db.conn), MIGRATIONS.len() as i64);
        assert_eq!(
            columns(&db.conn, "books"),
            [
                "id",
                "file_name",
                "source_path",
                "title",
                "author",
                "cover_name",
                "added_at",
                "last_opened_at"
            ]
        );
        assert_eq!(
            columns(&db.conn, "positions"),
            ["book_id", "spine_index", "anchor", "updated_at"]
        );
        assert_eq!(columns(&db.conn, "meta"), ["key", "value"]);
        assert_eq!(
            columns(&db.conn, "settings"),
            [
                "id",
                "theme",
                "font_family",
                "font_size",
                "line_height",
                "page_margins",
                "max_line_length"
            ]
        );
        // One row for the whole app.
        db.conn.execute("INSERT INTO settings (id) VALUES (1)", []).unwrap();
        assert!(db.conn.execute("INSERT INTO settings (id) VALUES (2)", []).is_err());
        // Migration 3 (#248): ook-reader's shapes, one chat model and one global template.
        assert_eq!(columns(&db.conn, "chat_model"), ["id", "provider", "model_id"]);
        assert_eq!(columns(&db.conn, "global_prompt_template"), ["id", "template"]);
        assert_eq!(columns(&db.conn, "book_prompt_templates"), ["book_id", "template"]);
        for single in [
            "INSERT INTO chat_model (id, provider, model_id) VALUES (2, 'openai', 'gpt-6-luna')",
            "INSERT INTO global_prompt_template (id, template) VALUES (2, 'x')",
        ] {
            assert!(db.conn.execute(single, []).is_err(), "{single}");
        }
        // STRICT, as every table since migration 1.
        assert!(
            db.conn
                .execute(
                    "INSERT INTO global_prompt_template (id, template) VALUES (1, X'00')",
                    []
                )
                .is_err(),
            "a template is text, never a blob"
        );
        let journal: String = db
            .conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "wal");
        // 1 is NORMAL (#111: a save's p99 on the iPhone was ~2 ms under FULL).
        let synchronous: i64 = db
            .conn
            .pragma_query_value(None, "synchronous", |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1);
        let foreign_keys: bool = db
            .conn
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert!(foreign_keys);
        db.conn
            .execute("INSERT INTO meta (key, value) VALUES ('kept', 'yes')", [])
            .unwrap();
        drop(db);

        let db = Db::open(dir.path()).expect("reopening is a no-op");
        assert_eq!(user_version(&db.conn), MIGRATIONS.len() as i64);
        let kept: String = db
            .conn
            .query_row("SELECT value FROM meta", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, "yes");
    }

    /// ADR-0006, #248: a library made at version 2 (the Mac's real library and the phone's dev
    /// library are) opens at the latest version with everything it held as it was (the book, its
    /// position, the reading settings), and gets the new tables, empty: no template of its own and
    /// no chat model picked.
    #[test]
    fn a_version_2_library_migrates_and_keeps_its_rows() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut old = Connection::open(dir.path().join(DB_FILENAME)).unwrap();
        old.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut old, &MIGRATIONS[..2]).expect("the schema as version 2 shipped it");
        old.execute_batch(
            "INSERT INTO books (id, file_name, source_path, title, added_at)
                VALUES (1, 'managed.epub', 'source.epub', 'A Book', 0);
            INSERT INTO positions (book_id, spine_index, anchor, updated_at) VALUES (1, 3, '4/2:7', 5);
            INSERT INTO settings (id, theme, font_size) VALUES (1, 'night', 125);",
        )
        .unwrap();
        assert_eq!(user_version(&old), 2);
        drop(old);

        let db = Db::open(dir.path()).expect("a version-2 library opens");

        assert_eq!(user_version(&db.conn), MIGRATIONS.len() as i64);
        assert_eq!(db.list_books().unwrap().len(), 1);
        assert_eq!(
            db.position(1).unwrap(),
            Some(Position {
                spine_index: 3,
                anchor: TextAnchor {
                    path: vec![4, 2],
                    offset: 7
                },
            })
        );
        let settings = db.settings().unwrap().expect("the settings row is kept");
        assert_eq!((settings.theme, settings.typography.font_size), (Theme::Night, 125));
        assert_eq!(db.chat_model().unwrap(), None);
        assert_eq!(db.prompt_template(PromptTemplateScope::Global).unwrap(), None);
        assert_eq!(db.prompt_template(PromptTemplateScope::Book(1)).unwrap(), None);
        db.save_prompt_template(PromptTemplateScope::Book(1), "Explain {selection}")
            .expect("the old book takes a template");
        assert_eq!(
            db.prompt_template(PromptTemplateScope::Book(1)).unwrap().as_deref(),
            Some("Explain {selection}")
        );
    }

    /// Ported from ook-reader (`the_chosen_chat_model_round_trips_and_the_latest_pick_wins`), with
    /// Luna alone until Gemini's models come back in #253.
    #[test]
    fn the_chosen_chat_model_round_trips_and_the_latest_pick_wins() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = Db::open(dir.path()).expect("db opens");
        assert_eq!(db.chat_model().unwrap(), None, "nothing chosen yet");

        let other = ChatModel {
            provider: Provider::OpenAi,
            id: "gpt-older".to_owned(),
        };
        db.save_chat_model(&other).expect("a first pick");
        assert_eq!(db.chat_model().unwrap(), Some(other));

        db.save_chat_model(&ChatModel::luna()).expect("pick Luna");
        assert_eq!(db.chat_model().unwrap(), Some(ChatModel::luna()));
    }

    /// Ported from ook-reader: a provider this build doesn't know reads as no pick.
    #[test]
    fn a_pick_from_an_unknown_provider_reads_as_no_pick() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = Db::open(dir.path()).expect("db opens");
        db.save_chat_model(&ChatModel::luna()).expect("seed the row");
        db.conn
            .execute("UPDATE chat_model SET provider = 'anthropic' WHERE id = 1", [])
            .unwrap();

        assert_eq!(db.chat_model().unwrap(), None);
    }

    /// Ported from ook-reader: a pick from the OpenCode Zen provider it removed on 2026-10-18 (as
    /// slice 12's import may carry over) reads as no pick.
    #[test]
    fn a_saved_pick_from_the_removed_opencode_zen_provider_reads_as_no_pick() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = Db::open(dir.path()).expect("db opens");
        db.conn
            .execute(
                "INSERT INTO chat_model (id, provider, model_id) VALUES (1, 'opencode-zen', 'kimi-k2.6')",
                [],
            )
            .unwrap();

        assert_eq!(db.chat_model().unwrap(), None);
    }

    /// ADR-0006: a database from a newer Ook is refused with its path and both versions, and
    /// left byte-for-byte as it was.
    #[test]
    fn newer_database_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(DB_FILENAME);
        let newer = Connection::open(&path).unwrap();
        newer
            .execute_batch("CREATE TABLE future (x); PRAGMA user_version = 99;")
            .unwrap();
        drop(newer);
        let before = std::fs::read(&path).unwrap();

        let error = Db::open(dir.path()).err().expect("a newer database is refused");

        assert!(matches!(error, Error::Newer { found: 99, .. }), "got {error:?}");
        let message = error.to_string();
        assert!(message.contains(&path.display().to_string()), "{message}");
        assert!(
            message.contains("99") && message.contains(&MIGRATIONS.len().to_string()),
            "{message}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before, "the file is untouched");
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries, [DB_FILENAME], "no WAL or journal files appear");
    }

    /// ADR-0006: each migration is one transaction, so one that fails leaves the database at the
    /// version before it, with none of its statements applied.
    #[test]
    fn a_failed_migration_leaves_the_version_before_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        let migrations = ["CREATE TABLE a (x);", "CREATE TABLE b (x); CREATE TABLE a (x);"];

        assert!(migrate(&mut conn, &migrations).is_err());

        assert_eq!(user_version(&conn), 1);
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(tables, ["a"]);
    }

    /// #118's review: STRICT tables and `spine_index >= 0`, so a mistyped or negative value is an
    /// error at the write, not a row read back as something else.
    #[test]
    fn the_schema_refuses_mistyped_and_negative_values() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = db_with_a_book(dir.path());
        let insert = |spine: &dyn rusqlite::ToSql| {
            db.conn.execute(
                "INSERT INTO positions (book_id, spine_index, anchor, updated_at) VALUES (1, ?1, ':0', 0)",
                [spine],
            )
        };

        assert!(insert(&"three").is_err(), "a string is not a spine index");
        assert!(insert(&-1).is_err(), "a spine index is never negative");
        assert!(
            db.conn
                .execute("UPDATE books SET added_at = 'yesterday' WHERE id = 1", [])
                .is_err(),
            "added_at is an integer"
        );
    }

    #[test]
    fn saving_a_position_stamps_the_injected_clock() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = db_with_a_book(dir.path());
        let position = Position {
            spine_index: 2,
            anchor: TextAnchor {
                path: vec![3],
                offset: 0,
            },
        };

        db.save_position(1, &position, 2_000).expect("first save");
        db.save_position(1, &position, 3_000).expect("latest save");

        // `updated_at` isn't part of `Position`, but the injected clock is a storage contract.
        let updated_at: i64 = db
            .conn
            .query_row("SELECT updated_at FROM positions WHERE book_id = 1", [], |row| {
                row.get(0)
            })
            .expect("stored timestamp");
        assert_eq!(updated_at, 3_000);
    }

    /// Reshaped from ook-reader: the position is an ADR-0003 text anchor, not a CSS selector, and
    /// it's stored in its serialized form.
    #[test]
    fn a_text_anchor_survives_the_store() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = db_with_a_book(dir.path());
        let position = Position {
            spine_index: 14,
            anchor: TextAnchor {
                path: vec![4, 2, 57],
                offset: 153,
            },
        };

        db.save_position(1, &position, 1_000).expect("save");

        assert_eq!(db.position(1).expect("read"), Some(position));
        let stored: String = db
            .conn
            .query_row("SELECT anchor FROM positions WHERE book_id = 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored, "4/2/57:153");
    }

    /// #103: a stored anchor that doesn't parse opens at its chapter's start, never fails.
    #[test]
    fn unparseable_stored_anchor_reads_as_chapter_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = db_with_a_book(dir.path());
        db.conn
            .execute(
                "INSERT INTO positions (book_id, spine_index, anchor, updated_at)
                VALUES (1, 5, 'body > p:nth-child(3)', 1000)",
                [],
            )
            .unwrap();

        assert_eq!(
            db.position(1).expect("read"),
            Some(Position {
                spine_index: 5,
                anchor: TextAnchor::default(),
            })
        );
    }
}
