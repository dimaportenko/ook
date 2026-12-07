//! The managed copies and covers in `books/` (ADR-0006), by bare file name.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::Error;

/// Where managed copies get their names: each call returns a new unique stem (the copy is
/// `<stem>.epub`). [`uuid_names`] in the apps; tests inject a deterministic one.
pub type Names = Box<dyn Fn() -> String + Send>;

/// UUID v4 stems, for the apps.
pub fn uuid_names() -> Names {
    Box::new(|| uuid::Uuid::new_v4().to_string())
}

pub(crate) struct BookFiles {
    dir: PathBuf,
    names: Names,
}

impl BookFiles {
    pub(crate) fn new(dir: PathBuf, names: Names) -> BookFiles {
        BookFiles { dir, names }
    }

    /// The path of a stored name in `books/`. A name that isn't a bare file name (`..`, `a/b`)
    /// is refused, so a bad row can't reach outside the folder.
    pub(crate) fn path_of(&self, name: &str) -> Result<PathBuf, Error> {
        let bare = Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name);
        if !bare {
            return Err(Error::NotBareName(name.to_owned()));
        }
        Ok(self.dir.join(name))
    }

    /// Copies `source` in as a new managed copy and returns its name.
    pub(crate) fn import(&self, source: &Path) -> Result<String, Error> {
        let name = format!("{}.epub", (self.names)());
        if let Err(error) = fs::copy(source, self.path_of(&name)?) {
            // A copy that fails partway (disk full, the source vanishing mid-read) can leave a
            // partial file. No test provokes that I/O fault; the line is by inspection only.
            self.remove(&name);
            return Err(error.into());
        }
        Ok(name)
    }

    /// Writes the cover of managed copy `book` beside it as `<stem>.cover.<ext>`.
    pub(crate) fn write_cover(&self, book: &str, ext: &str, bytes: &[u8]) -> Option<String> {
        let name = Path::new(book)
            .with_extension(format!("cover.{ext}"))
            .to_str()?
            .to_owned();
        fs::write(self.path_of(&name).ok()?, bytes).ok()?;
        Some(name)
    }

    /// Deletes a stored file; one that's already gone is fine.
    pub(crate) fn remove(&self, name: &str) {
        let Ok(path) = self.path_of(name) else {
            log::warn!("not removing {name:?}: not a bare file name");
            return;
        };
        match fs::remove_file(&path) {
            Ok(()) => {}
            // Already gone is what we wanted: no warning. Only the log differs, so no test sees it.
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => log::warn!("couldn't remove {}: {error}", path.display()),
        }
    }
}
