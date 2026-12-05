//! Dev-only test helpers shared by the workspace's crates (#21).
//!
//! - [`fixture`]: the path of a committed file under `fixtures/`.
//! - [`assert_png_golden`] and [`assert_json_golden`]: compare a result with a golden file, and
//!   rewrite the golden instead when `OOK_BLESS=1` is set (`just bless`), as Rune's own goldens
//!   do with `RUNE_BLESS`. A failing PNG compare writes a diff image under `target/`.
//!
//! [`Goldens`] is the same thing with the mode and the output directory passed in, so the
//! helpers can be tested without touching the environment.

mod golden;

pub use golden::{GoldenError, Goldens, Image, Mode, Tolerance, assert_json_golden, assert_png_golden};

use std::path::{Path, PathBuf};

/// The workspace root (the directory holding the top `Cargo.toml` and `fixtures/`).
pub fn workspace_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap_or(root)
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
    let path = workspace_root().join("fixtures").join(name);
    assert!(
        path.is_file(),
        "no fixture named {name:?} (looked for {})",
        path.display()
    );
    path
}
