//! The managed copies and covers in `books/` (ADR-0006), by bare file name.
//!
//! An import is staged in `books/.staging/` (copy, then cover) and moved into `books/` only when
//! it's committed, so a kill mid-import leaves its files in `.staging/`, which the next
//! [`super::Library::open`] empties.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Error;

/// Where managed copies get their names: each call returns a new unique stem (the copy is
/// `<stem>.epub`). [`uuid_names`] in the apps; tests inject a deterministic one.
pub type Names = Arc<dyn Fn() -> String + Send + Sync>;

/// UUID v4 stems, for the apps.
pub fn uuid_names() -> Names {
    Arc::new(|| uuid::Uuid::new_v4().to_string())
}

const STAGING: &str = ".staging";

#[derive(Clone)]
pub(crate) struct BookFiles {
    dir: PathBuf,
    names: Names,
}

/// A book's managed copy and cover, by name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ManagedFiles {
    pub(crate) book: String,
    pub(crate) cover: Option<String>,
}

impl ManagedFiles {
    fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.book.as_str()).chain(self.cover.as_deref())
    }
}

impl BookFiles {
    pub(crate) fn new(dir: PathBuf, names: Names) -> BookFiles {
        BookFiles { dir, names }
    }

    /// The path of a stored name in `books/`. A name that isn't a bare file name (`..`, `a/b`)
    /// is refused, so a bad row can't reach outside the folder.
    pub(crate) fn path_of(&self, name: &str) -> Result<PathBuf, Error> {
        Ok(self.dir.join(bare(name)?))
    }

    /// The path of a staged name in `.staging/`.
    pub(crate) fn staged_path(&self, name: &str) -> Result<PathBuf, Error> {
        Ok(self.dir.join(STAGING).join(bare(name)?))
    }

    /// Empties `.staging/`: whatever is there was left by an import that never committed.
    pub(crate) fn clear_staging(&self) -> io::Result<()> {
        let staging = self.dir.join(STAGING);
        match fs::remove_dir_all(&staging) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        // `books/` itself comes from `Config::ensure_dirs`.
        fs::create_dir(staging)
    }

    /// Copies `source` into `.staging/` under a new name and returns the name. Never overwrites:
    /// a name already staged is an error.
    pub(crate) fn stage_copy(&self, source: &Path) -> Result<String, Error> {
        let name = format!("{}.epub", (self.names)());
        let dest = self.staged_path(&name)?;
        let mut to = OpenOptions::new().write(true).create_new(true).open(&dest)?;
        let copied = fs::File::open(source).and_then(|mut from| io::copy(&mut from, &mut to));
        if let Err(error) = copied {
            // A copy that fails partway (disk full, the source vanishing mid-read) leaves a
            // partial file. No test provokes that I/O fault; the next open's sweep of
            // `.staging/` would catch it too.
            self.remove_staged(&ManagedFiles {
                book: name,
                cover: None,
            });
            return Err(error.into());
        }
        Ok(name)
    }

    /// Writes the cover of staged copy `book` beside it as `<stem>.cover.<ext>`.
    pub(crate) fn stage_cover(&self, book: &str, ext: &str, bytes: &[u8]) -> Option<String> {
        let name = Path::new(book)
            .with_extension(format!("cover.{ext}"))
            .to_str()?
            .to_owned();
        fs::write(self.staged_path(&name).ok()?, bytes).ok()?;
        Some(name)
    }

    /// Moves staged files into `books/`. Refuses, moving nothing, if any name is already there.
    pub(crate) fn promote(&self, files: &ManagedFiles) -> Result<(), Error> {
        for name in files.names() {
            if self.path_of(name)?.try_exists()? {
                return Err(
                    io::Error::new(ErrorKind::AlreadyExists, format!("{name} is already in the library")).into(),
                );
            }
        }
        for (done, name) in files.names().enumerate() {
            if let Err(error) = fs::rename(self.staged_path(name)?, self.path_of(name)?) {
                // Put back what already moved, so the caller's cleanup of staging covers it all.
                // Unreachable without an I/O fault between two renames in one folder.
                for moved in files.names().take(done) {
                    if let (Ok(from), Ok(to)) = (self.path_of(moved), self.staged_path(moved)) {
                        let _ = fs::rename(from, to);
                    }
                }
                return Err(error.into());
            }
        }
        Ok(())
    }

    /// Deletes a book's files from `books/`; ones already gone are fine.
    pub(crate) fn remove(&self, files: &ManagedFiles) {
        for name in files.names() {
            match self.path_of(name) {
                Ok(path) => remove_file(&path),
                Err(_) => log::warn!("not removing {name:?}: not a bare file name"),
            }
        }
    }

    /// Deletes a staged import's files from `.staging/`.
    pub(crate) fn remove_staged(&self, files: &ManagedFiles) {
        for path in files.names().filter_map(|name| self.staged_path(name).ok()) {
            remove_file(&path);
        }
    }
}

pub(super) fn bare(name: &str) -> Result<&str, Error> {
    match Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name) {
        true => Ok(name),
        false => Err(Error::NotBareName(name.to_owned())),
    }
}

fn remove_file(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        // Already gone is what we wanted: no warning. Only the log differs, so no test sees it.
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => log::warn!("couldn't remove {}: {error}", path.display()),
    }
}
