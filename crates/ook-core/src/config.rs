//! Where the library lives (ADR-0006): the data folder, `<home>/Library/Application Support/<id>/`
//! on macOS and iOS (on iOS `<home>` is the app's container), with the managed copies in
//! `books/` and the database beside them.
//!
//! Dev builds default to their own folder (`com.dimaportenko.ook.dev`) so testing never touches
//! the real library; whether a build is a dev build is the build stamp's rule (`ook-ui`'s
//! `stamp_rules.rs`, #89), passed in here as `dev`. `--data-dir` overrides either.

use std::path::{Path, PathBuf};

/// The release builds' data folder name, the apps' bundle id.
pub const APP_ID: &str = "com.dimaportenko.ook";
/// Dev builds' data folder name (debug and `just walk` builds).
pub const DEV_APP_ID: &str = "com.dimaportenko.ook.dev";

/// The data folder and the managed copies' folder inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub app_dir: PathBuf,
    pub books_dir: PathBuf,
}

impl Config {
    /// The data folder at `app_dir`, from any folder (tests, `--data-dir`).
    pub fn from_app_dir(app_dir: PathBuf) -> Config {
        let books_dir = app_dir.join("books");
        Config { app_dir, books_dir }
    }

    /// The data folder for this build: `data_dir` if given, else the default under `home` for a
    /// dev or release build. `None` when there's neither a `data_dir` nor a home folder.
    pub fn resolve(data_dir: Option<PathBuf>, home: Option<&Path>, dev: bool) -> Option<Config> {
        let app_dir = match data_dir {
            Some(dir) => dir,
            None => {
                let id = if dev { DEV_APP_ID } else { APP_ID };
                home?.join("Library").join("Application Support").join(id)
            }
        };
        Some(Config::from_app_dir(app_dir))
    }

    /// Creates the data folder and `books/` if missing.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.books_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_dir(home: &Path, dev: bool) -> PathBuf {
        Config::resolve(None, Some(home), dev)
            .expect("a home folder gives a default")
            .app_dir
    }

    /// Reshaped from ook-reader: the real home folder isn't read (CODING_STANDARDS "Reliable"),
    /// and the folder is now `com.dimaportenko.ook` (ADR-0006).
    #[test]
    fn the_app_dir_is_named_after_the_project() {
        let home = Path::new("/Users/reader");

        assert_eq!(
            default_dir(home, false),
            Path::new("/Users/reader/Library/Application Support/com.dimaportenko.ook")
        );
    }

    /// The user's decision on #102: dev builds keep out of the real library, and `--data-dir`
    /// wins over both defaults.
    #[test]
    fn dev_builds_use_their_own_data_folder_and_data_dir_overrides_either() {
        let home = Path::new("/Users/reader");
        assert_eq!(
            default_dir(home, true),
            Path::new("/Users/reader/Library/Application Support/com.dimaportenko.ook.dev")
        );

        for dev in [false, true] {
            let config = Config::resolve(Some(PathBuf::from("/tmp/walk-data")), Some(home), dev);
            assert_eq!(
                config.map(|c| c.app_dir),
                Some(PathBuf::from("/tmp/walk-data")),
                "dev {dev}"
            );
            let homeless = Config::resolve(Some(PathBuf::from("/tmp/walk-data")), None, dev);
            assert_eq!(
                homeless.map(|c| c.app_dir),
                Some(PathBuf::from("/tmp/walk-data")),
                "dev {dev}"
            );
        }
        assert_eq!(Config::resolve(None, None, false), None);
    }

    #[test]
    fn the_books_dir_sits_under_the_app_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = Config::from_app_dir(dir.path().to_path_buf());

        assert_eq!(config.app_dir, dir.path());
        assert_eq!(config.books_dir, dir.path().join("books"));
    }

    #[test]
    fn ensuring_the_dirs_creates_a_missing_tree_and_is_idempotent() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = Config::from_app_dir(dir.path().join("never-created"));

        config.ensure_dirs().expect("dirs are creatable");

        assert!(config.app_dir.is_dir());
        assert!(config.books_dir.is_dir());

        config.ensure_dirs().expect("a second run is a no-op");
    }
}
