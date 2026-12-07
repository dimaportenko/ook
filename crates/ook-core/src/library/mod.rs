//! The library (ADR-0006): the reader's own books, as managed copies in the data folder and rows
//! in one SQLite database, with each book's reading position.
//!
//! Synchronous, like the rest of `ook-core` (#10): `ook-ui` decides which thread calls what.
//! Time comes in as `now` (unix seconds, [`crate::clock::now_secs`] in the apps) and managed
//! names from the injected [`Names`], so tests read neither the wall clock nor random state.

use std::path::{Path, PathBuf};

use crate::anchor::Position;
use crate::config::Config;
use crate::epub::{self, OpenError, Publication};

mod db;
mod files;

pub use db::Book;
pub use files::{Names, uuid_names};

use db::{Db, NewBook};
use files::BookFiles;

/// Why a library call failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The database file couldn't be opened or brought up to date.
    #[error("couldn't open the library at {}: {source}", path.display())]
    Open { path: PathBuf, source: rusqlite::Error },

    /// The database was made by a newer Ook; it's left untouched.
    #[error(
        "the library at {} was made by a newer Ook (database version {found}; this Ook reads up to version {latest})",
        path.display()
    )]
    Newer { path: PathBuf, found: i64, latest: i64 },

    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),

    /// The picked file isn't an EPUB, or one that can't be read.
    #[error(transparent)]
    Epub(#[from] OpenError),

    /// A stored name that would reach outside `books/`.
    #[error("not a bare file name: {0:?}")]
    NotBareName(String),
}

/// What a batch import did: how many books came in and how many sources failed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub added: usize,
    pub failed: usize,
}

pub struct Library {
    db: Db,
    files: BookFiles,
}

impl Library {
    /// The library in `config`'s data folder, creating the folders and database if missing.
    pub fn open(config: &Config, names: Names) -> Result<Library, Error> {
        config.ensure_dirs()?;
        Ok(Library {
            db: Db::open(&config.app_dir)?,
            files: BookFiles::new(config.books_dir.clone(), names),
        })
    }

    /// Imports each source, carrying on past failures.
    pub fn add_all(&self, sources: &[PathBuf], now: i64) -> ImportSummary {
        let mut summary = ImportSummary::default();
        for source in sources {
            match self.add_from_path(source, now) {
                Ok(_) => summary.added += 1,
                Err(error) => {
                    log::warn!("import of {} failed: {error}", source.display());
                    summary.failed += 1;
                }
            }
        }
        summary
    }

    /// Imports `source` as a managed copy with its cover. Importing a source already in the
    /// library (the same canonical path) replaces its copy and cover, keeping its id,
    /// `added_at` and position.
    pub fn add_from_path(&self, source: &Path, now: i64) -> Result<Book, Error> {
        let source = source.canonicalize()?;
        let source_text = source.to_string_lossy();
        let previous = self.db.managed_names_for_source(&source_text)?;

        let file_name = self.files.import(&source)?;
        let mut cover_name = None;
        let result = (|| {
            let meta = Publication::open(self.files.path_of(&file_name)?)?.metadata();
            cover_name = meta.cover.as_ref().and_then(|cover| {
                let ext = epub::extension_for(&cover.media_type)?;
                self.files.write_cover(&file_name, ext, &cover.bytes)
            });
            self.db.upsert_book(NewBook {
                file_name: &file_name,
                source_path: &source_text,
                title: &meta.title,
                author: meta.author.as_deref(),
                cover_name: cover_name.as_deref(),
                added_at: now,
            })
        })();

        // Whichever files lost: this import's on failure, the replaced ones on success.
        let (stale_book, stale_cover) = match &result {
            Err(_) => (Some(file_name), cover_name),
            Ok(_) => previous.map_or((None, None), |(book, cover)| (Some(book), cover)),
        };
        for name in stale_book.iter().chain(&stale_cover) {
            self.files.remove(name);
        }
        result
    }

    /// The path of a stored file name (a book's `file_name` or `cover_name`). A name that isn't
    /// a bare file name is refused.
    pub fn file_path(&self, name: &str) -> Result<PathBuf, Error> {
        self.files.path_of(name)
    }

    /// Deletes the book, its files and its position. `false` for an unknown id; files already
    /// missing are fine.
    pub fn remove(&self, id: i64) -> Result<bool, Error> {
        let Some((file_name, cover_name)) = self.db.delete_book(id)? else {
            return Ok(false);
        };
        self.files.remove(&file_name);
        if let Some(cover) = cover_name {
            self.files.remove(&cover);
        }
        Ok(true)
    }

    /// Every book, most recently opened (else added) first, ties by title.
    pub fn list(&self) -> Result<Vec<Book>, Error> {
        self.db.list_books()
    }

    /// Marks the book opened at `now`. `false` for an unknown id.
    pub fn touch_opened(&self, id: i64, now: i64) -> Result<bool, Error> {
        self.db.touch_opened(id, now)
    }

    /// Stores the book's reading position, replacing the last one.
    pub fn save_position(&self, book_id: i64, position: &Position, now: i64) -> Result<(), Error> {
        self.db.save_position(book_id, position, now)
    }

    /// The book's stored position, if it has one. An anchor that doesn't parse reads as its
    /// chapter's start.
    pub fn position(&self, book_id: i64) -> Result<Option<Position>, Error> {
        self.db.position(book_id)
    }
}

#[cfg(test)]
mod tests;
