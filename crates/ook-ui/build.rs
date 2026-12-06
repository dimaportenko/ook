//! The build stamp (#89): the short commit this build was made from, `-dirty` when the tree had
//! changes, `unknown` outside git (a tarball). Dev builds show it in the app, so the user can
//! tell which commit they are looking at. A dev build is a debug build, or any build made with
//! `OOK_DEV_BUILD` set (`just walk` sets it, to build `--release` and still show the commit).

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let commit = git(&["rev-parse", "--short=7", "HEAD"]).filter(|c| !c.is_empty());
    let stamp = match commit {
        // `--short` can run longer than 7 digits when 7 is ambiguous; it is always hex.
        Some(c) if git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) => format!("{c}-dirty"),
        Some(c) => c,
        None => "unknown".to_string(),
    };
    let dev = std::env::var("PROFILE").is_ok_and(|p| p == "debug") || std::env::var_os("OOK_DEV_BUILD").is_some();
    println!("cargo:rustc-env=OOK_BUILD_STAMP={stamp}");
    println!("cargo:rustc-env=OOK_DEV_BUILD_SHOWN={}", u8::from(dev));
    println!("cargo:rerun-if-env-changed=OOK_DEV_BUILD");

    // Rebuild when HEAD moves: HEAD itself, the branch ref it points to, and packed refs. In a
    // worktree these live under the main `.git`, which `--git-path` resolves.
    let mut watch = vec![
        git(&["rev-parse", "--git-path", "HEAD"]),
        git(&["rev-parse", "--git-path", "packed-refs"]),
    ];
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(git(&["rev-parse", "--git-path", &r]));
    }
    // Not the index: `git checkout` and `git status` refresh it without changing anything, and
    // that rebuilt the world on every `just walk`. The source dirs below catch an edit to the tree.
    // A path that doesn't exist (no packed-refs, a ref that is packed) makes cargo rerun the
    // script on every build, so only watch the ones that do.
    for path in watch.into_iter().flatten().filter(|p| Path::new(p).exists()) {
        println!("cargo:rerun-if-changed={path}");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for dir in ["crates", "apps", "Cargo.toml", "Cargo.lock"] {
        println!("cargo:rerun-if-changed={}", root.join(dir).display());
    }
}
