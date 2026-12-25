//! Dev-only test helpers shared by the workspace's crates (#21).
//!
//! - [`fixture`]: the path of a committed file under `fixtures/`.
//! - [`assert_png_golden`] and [`assert_json_golden`]: compare a result with a golden file, and
//!   rewrite the golden instead when `OOK_BLESS=1` is set (`just bless`), as Rune's own goldens
//!   do with `RUNE_BLESS`. A failing PNG compare writes a diff image under `target/`. A relative
//!   golden path is taken from the workspace root.
//! - [`workspace_root`]: the checkout the tests run in, found at run time (#90). Name files with
//!   it, not `env!("CARGO_MANIFEST_DIR")`: cargo can reuse a build from another checkout.
//!
//! - [`toc_book`]: a small EPUB built in code, for the ToC's page numbers (#375).
//! - [`SmallBook`] and [`nested`]: EPUBs of a shape the test gives, nested too deeply (#427).
//! - [`survives`]: runs a test body in a process of its own, for one that may overflow its stack.
//!
//! [`Goldens`] is the same thing with the mode and the output directory passed in, so the
//! helpers can be tested without touching the environment.

mod books;
mod golden;
mod survives;

pub use books::{
    SmallBook, TOC_BOOK_DEEP, TOC_BOOK_FRAGMENTS, TOC_BOOK_LONG_TITLE, language_book, nested, toc_book, toc_book_deep,
    toc_book_entry, toc_book_with_a_broken_chapter,
};

pub use golden::{GoldenError, Goldens, Image, Mode, Tolerance, assert_json_golden, assert_png_golden};

pub use survives::survives;

use std::path::{Path, PathBuf};

/// How [`workspace_root`] found the root, for the panic message of [`fixture`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Walked up from the process's working directory (`cargo test` sets it to the package dir).
    WorkingDir,
    /// Walked up from the run-time `CARGO_MANIFEST_DIR` env var.
    ManifestEnv,
    /// The path baked in when `ook-testkit` was compiled. Last resort: cargo reuses a build from
    /// another checkout, so this can name a removed worktree (#90).
    CompileTime,
}

/// The first directory at or above `start` holding both `Cargo.toml` and `fixtures/`.
fn walk_up(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| dir.join("Cargo.toml").is_file() && dir.join("fixtures").is_dir())
        .map(Path::to_path_buf)
}

/// Resolution order of [`workspace_root`], with its inputs passed in so it can be tested.
fn resolve(cwd: Option<&Path>, manifest_env: Option<&Path>, compile_time: &Path) -> (PathBuf, Found) {
    if let Some(root) = cwd.and_then(walk_up) {
        return (root, Found::WorkingDir);
    }
    if let Some(root) = manifest_env.and_then(walk_up) {
        return (root, Found::ManifestEnv);
    }
    (compile_time.to_path_buf(), Found::CompileTime)
}

/// The workspace root and how it was found. Resolved at run time, so a build of this crate that
/// cargo reused from another checkout can't point tests at that checkout (#90). Public only so
/// `tests/testkit/runtime_root.rs` can reach it.
#[allow(
    clippy::disallowed_macros,
    reason = "the compile-time path is the last resort, after the run-time lookups"
)]
pub fn workspace_root_and_how() -> (PathBuf, Found) {
    let cwd = std::env::current_dir().ok();
    let manifest_env = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let compile_time = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (root, how) = resolve(cwd.as_deref(), manifest_env.as_deref(), &compile_time);
    (root.canonicalize().unwrap_or(root), how)
}

/// The workspace root (the directory holding the top `Cargo.toml` and `fixtures/`).
pub fn workspace_root() -> PathBuf {
    workspace_root_and_how().0
}

/// Cargo's target directory: `CARGO_TARGET_DIR` when set, else `<workspace>/target`.
pub fn target_dir() -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) if !dir.is_empty() => {
            let dir = PathBuf::from(dir);
            if dir.is_absolute() {
                dir
            } else {
                workspace_root().join(dir)
            }
        }
        _ => workspace_root().join("target"),
    }
}

/// The path of the committed fixture `name` (for example `"pg1661.epub"`) under `fixtures/`.
///
/// Panics when there's no such file, so a typo fails the test that made it.
pub fn fixture(name: &str) -> PathBuf {
    let (root, how) = workspace_root_and_how();
    let path = root.join("fixtures").join(name);
    assert!(
        path.is_file(),
        "no fixture named {name:?} (looked for {}; workspace root {} found via {how:?})",
        path.display(),
        root.display()
    );
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_workspace() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(dir.path().join("fixtures")).unwrap();
        std::fs::create_dir_all(dir.path().join("crates/pkg")).unwrap();
        dir
    }

    /// `walk_up` needs `Cargo.toml` as well as `fixtures/`: a directory with only `fixtures/`
    /// (a package's own test data) is not the workspace root.
    #[test]
    fn walk_up_skips_a_dir_with_fixtures_but_no_cargo_toml() {
        let ws = fake_workspace();
        let pkg = ws.path().join("crates/pkg");
        std::fs::create_dir_all(pkg.join("fixtures")).unwrap();
        assert_eq!(walk_up(&pkg).as_deref(), Some(ws.path()));
    }

    /// The order is a decided invariant (#90): with two valid roots, the working dir wins.
    #[test]
    fn the_working_dir_wins_over_the_manifest_env_when_both_are_valid_roots() {
        let a = fake_workspace();
        let b = fake_workspace();
        let (root, how) = resolve(
            Some(&a.path().join("crates/pkg")),
            Some(&b.path().join("crates/pkg")),
            Path::new("/gone"),
        );
        assert_eq!((root.as_path(), how), (a.path(), Found::WorkingDir));
    }

    /// The decided invariant of #90: a path baked in at compile time (here one that no longer
    /// exists, like a removed worktree) loses to where the process runs.
    #[test]
    fn the_working_dir_beats_the_compile_time_path() {
        let ws = fake_workspace();
        let (root, how) = resolve(
            Some(&ws.path().join("crates/pkg")),
            None,
            Path::new("/removed-worktree/crates/ook-testkit/../.."),
        );
        assert_eq!((root.as_path(), how), (ws.path(), Found::WorkingDir));
    }

    #[test]
    fn the_manifest_env_is_next_and_the_compile_time_path_last() {
        let ws = fake_workspace();
        let gone = Path::new("/removed-worktree");
        let (root, how) = resolve(Some(Path::new("/")), Some(&ws.path().join("crates/pkg")), gone);
        assert_eq!((root.as_path(), how), (ws.path(), Found::ManifestEnv));
        let (root, how) = resolve(Some(Path::new("/")), None, gone);
        assert_eq!((root.as_path(), how), (gone, Found::CompileTime));
    }

    #[test]
    fn workspace_root_holds_the_fixtures_and_is_above_the_working_dir() {
        let root = workspace_root();
        assert!(root.join("fixtures/pg1661.epub").is_file());
        assert!(
            std::env::current_dir()
                .unwrap()
                .canonicalize()
                .unwrap()
                .starts_with(&root)
        );
    }
}
