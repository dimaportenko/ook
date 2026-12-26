//! The library (ADR-0006): the reader's own books, as managed copies in the data folder and rows
//! in one SQLite database, with each book's reading position.
//!
//! Synchronous, like the rest of `ook-core` (#10). Which thread calls what (ADR-0006: one
//! connection on the UI thread, slow file work on a library worker):
//!
//! - **Worker:** [`Importer::stage`] canonicalizes the source (on iOS, while the picker's
//!   security scope is open), copies it into `books/.staging/`, reads its metadata and writes
//!   its cover there. No database. [`Importer`] and [`Staged`] are `Send`.
//! - **UI thread:** everything on [`Library`]. [`Library::commit`] moves a [`Staged`] import
//!   into `books/` and writes its row: a rename and one small transaction, no copying.
//!
//! [`Library::add_from_path`] and [`Library::add_all`] do both on the calling thread.
//! Time comes in as `now` (unix seconds, [`crate::clock::now_secs`] in the apps) and managed
//! names from the injected [`Names`], so tests read neither the wall clock nor random state.

use std::path::{Path, PathBuf};

use crate::ai::{self, ChatModel, DEFAULT_PROMPT_TEMPLATE};
use crate::anchor::Position;
use crate::config::Config;
use crate::epub::{self, OpenError, Publication};

mod db;
mod decoding;
mod files;

pub use db::Book;
pub use decoding::{CoverNotes, Strikes};
pub use files::{Names, uuid_names};

use db::{Db, NewBook};
use files::{BookFiles, ManagedFiles};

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

/// The worker's half of an import: file work only, no database. Cheap to clone.
#[derive(Clone)]
pub struct Importer {
    files: BookFiles,
}

/// A book copied into `books/.staging/` with its metadata read and cover written, waiting for
/// [`Library::commit`]. One that's dropped instead leaves its files in `.staging/` until the
/// next [`Library::open`].
#[derive(Debug)]
pub struct Staged {
    source_path: String,
    files: ManagedFiles,
    title: String,
    author: Option<String>,
}

// The worker hands these across threads.
const _: () = {
    const fn send<T: Send>() {}
    send::<Importer>();
    send::<Staged>();
};

impl Importer {
    /// Stages `source`: canonicalizes its path (the re-import key), copies it, reads its
    /// metadata and writes its cover, all in `.staging/`. On failure it removes what it staged.
    pub fn stage(&self, source: &Path) -> Result<Staged, Error> {
        let source = source.canonicalize()?;
        let book = self.files.stage_copy(&source)?;
        let meta = match self
            .files
            .staged_path(&book)
            .and_then(|path| Ok(Publication::open(path)?))
        {
            Ok(publication) => publication.metadata(),
            Err(error) => {
                self.files.remove_staged(&ManagedFiles { book, cover: None });
                return Err(error);
            }
        };
        let cover = meta.cover.as_ref().and_then(|cover| {
            let ext = epub::extension_for(&cover.media_type)?;
            self.files.stage_cover(&book, ext, &cover.bytes)
        });
        Ok(Staged {
            source_path: source.to_string_lossy().into_owned(),
            files: ManagedFiles { book, cover },
            title: meta.title,
            author: meta.author,
        })
    }
}

pub struct Library {
    db: Db,
    files: BookFiles,
    app_dir: PathBuf,
}

impl Library {
    /// The library in `config`'s data folder, creating the folders and database if missing,
    /// and emptying `.staging/` of imports that never committed. Call it before any worker
    /// stages.
    pub fn open(config: &Config, names: Names) -> Result<Library, Error> {
        config.ensure_dirs()?;
        let files = BookFiles::new(config.books_dir.clone(), names);
        files.clear_staging()?;
        Ok(Library {
            db: Db::open(&config.app_dir)?,
            files,
            app_dir: config.app_dir.clone(),
        })
    }

    /// An importer for the worker thread.
    pub fn importer(&self) -> Importer {
        Importer {
            files: self.files.clone(),
        }
    }

    /// The notes on the cover being decoded (#430), for the worker that decodes them. `build` names
    /// this build of the app.
    pub fn cover_notes(&self, build: &'static str) -> CoverNotes {
        CoverNotes::new(&self.app_dir, build)
    }

    /// Deletes a book's files, and the note on its cover if it has one.
    fn remove_files(&self, files: &ManagedFiles) {
        self.files.remove(files);
        if let Some(cover) = &files.cover {
            decoding::forget(&decoding::dir_in(&self.app_dir).join(cover));
        }
    }

    /// Moves a staged import into `books/` and writes its row. Committing a source already in
    /// the library (the same canonical path) replaces its copy and cover, keeping its id,
    /// `added_at` and position; the replaced files are deleted once the row is written. On
    /// failure the staged files go and the library is as it was.
    pub fn commit(&self, staged: Staged, now: i64) -> Result<Book, Error> {
        if let Err(error) = self.files.promote(&staged.files) {
            self.files.remove_staged(&staged.files);
            return Err(error);
        }
        let written = self.db.replace_book(NewBook {
            file_name: &staged.files.book,
            source_path: &staged.source_path,
            title: &staged.title,
            author: staged.author.as_deref(),
            cover_name: staged.files.cover.as_deref(),
            added_at: now,
        });
        match written {
            Ok((book, replaced)) => {
                if let Some(replaced) = replaced {
                    self.remove_files(&replaced);
                }
                Ok(book)
            }
            Err(error) => {
                // The row write failing (a full disk, a locked database) is out of reach of the
                // tests; the files it would have named go.
                self.files.remove(&staged.files);
                Err(error)
            }
        }
    }

    /// Imports `source` on the calling thread: [`Importer::stage`] then [`Library::commit`].
    pub fn add_from_path(&self, source: &Path, now: i64) -> Result<Book, Error> {
        self.commit(self.importer().stage(source)?, now)
    }

    /// Imports each source on the calling thread, carrying on past failures.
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

    /// The path of a stored file name (a book's `file_name` or `cover_name`). A name that isn't
    /// a bare file name is refused.
    pub fn file_path(&self, name: &str) -> Result<PathBuf, Error> {
        self.files.path_of(name)
    }

    /// Deletes the book, its files, its position and its prompt template. `false` for an unknown id; files already
    /// missing are fine. The row goes first, so a crash leaves stray files, never a row
    /// without its file.
    pub fn remove(&self, id: i64) -> Result<bool, Error> {
        let Some(files) = self.db.delete_book(id)? else {
            return Ok(false);
        };
        self.remove_files(&files);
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

    /// Stores the reading settings, replacing the last ones (#203): one upsert on this connection,
    /// on the UI thread, as a position save is.
    pub fn save_settings(&self, settings: &crate::ReadingSettings) -> Result<(), Error> {
        self.db.save_settings(settings)
    }

    /// The stored reading settings, or the defaults before the first save. A field this build
    /// can't read (an unknown slug, a number out of range) is that field's default.
    pub fn settings(&self) -> Result<crate::ReadingSettings, Error> {
        Ok(self.db.settings()?.unwrap_or_default())
    }

    /// The book's stored position, if it has one. An anchor that doesn't parse reads as its
    /// chapter's start.
    pub fn position(&self, book_id: i64) -> Result<Option<Position>, Error> {
        self.db.position(book_id)
    }

    /// Stores the **chat model** picked (slice 11's picker), replacing the last pick.
    pub fn save_chat_model(&self, model: &ChatModel) -> Result<(), Error> {
        self.db.save_chat_model(model)
    }

    /// The chat model a chat talks to: the saved pick while the catalogue still offers it, else
    /// the default, Luna (decision 2 on #244), so an update never leaves chat pointing at nothing.
    pub fn chat_model(&self) -> Result<ChatModel, Error> {
        Ok(self
            .db
            .chat_model()?
            .filter(|picked| ai::chat_models().contains(picked))
            .unwrap_or_default())
    }

    /// The **prompt template** in effect for `scope`, and whether it's the scope's own. It falls
    /// back from a book's own template to the global one, and from that to
    /// [`DEFAULT_PROMPT_TEMPLATE`].
    pub fn prompt_template(&self, scope: PromptTemplateScope) -> Result<PromptTemplateView, Error> {
        Ok(match self.db.prompt_template(scope)? {
            Some(text) => PromptTemplateView { text, custom: true },
            None => PromptTemplateView {
                text: self.inherited_prompt_template(scope)?,
                custom: false,
            },
        })
    }

    /// Stores `text` as `scope`'s own template. A blank text, or the one the scope inherits (both
    /// trimmed), resets it instead, so the scope follows again (GLOSSARY **Prompt template**).
    pub fn save_prompt_template(&self, scope: PromptTemplateScope, text: &str) -> Result<(), Error> {
        if is_unset_prompt_template(text, &self.inherited_prompt_template(scope)?) {
            return self.reset_prompt_template(scope);
        }
        self.db.save_prompt_template(scope, text)
    }

    /// Drops `scope`'s own template: the global one goes back to the default, a book follows the
    /// global one.
    pub fn reset_prompt_template(&self, scope: PromptTemplateScope) -> Result<(), Error> {
        self.db.clear_prompt_template(scope)
    }

    /// What `scope` shows while it has no template of its own.
    fn inherited_prompt_template(&self, scope: PromptTemplateScope) -> Result<String, Error> {
        match scope {
            PromptTemplateScope::Global => Ok(DEFAULT_PROMPT_TEMPLATE.to_owned()),
            PromptTemplateScope::Book(_) => Ok(self.prompt_template(PromptTemplateScope::Global)?.text),
        }
    }
}

/// Whose **prompt template** it is: the global one, or a library book's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptTemplateScope {
    Global,
    /// The book's id.
    Book(i64),
}

/// A prompt template as an editor shows it: the text in effect, and whether it's the scope's own
/// (*Custom*) or inherited (*Default*, *Following global*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptTemplateView {
    pub text: String,
    pub custom: bool,
}

/// Before anything's read: the default, not custom (ook-reader's).
impl Default for PromptTemplateView {
    fn default() -> PromptTemplateView {
        PromptTemplateView {
            text: DEFAULT_PROMPT_TEMPLATE.to_owned(),
            custom: false,
        }
    }
}

/// Whether saving `template` over a scope that inherits `inherited` means "follow": it's blank,
/// or the inherited text again, both trimmed (ook-reader's `is_unset_prompt_template`).
fn is_unset_prompt_template(template: &str, inherited: &str) -> bool {
    let template = template.trim();
    template.is_empty() || template == inherited.trim()
}

#[cfg(test)]
mod tests;
