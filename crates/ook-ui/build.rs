//! The build stamp (#89): the short commit this build was made from, `-dirty` when tracked files
//! had changes, `unknown` outside git (a tarball). Dev builds show it in the app, so the user can
//! tell which commit they are looking at; the rules are in `stamp_rules.rs`, which has the tests.
//!
//! The script reruns when HEAD moves (HEAD, its branch ref, packed-refs: `--git-path` resolves
//! them in a worktree) or `OOK_DEV_BUILD` changes. `-dirty` is as of then, not live: watching the
//! sources rebuilt ook-ui and both apps on every edit, and watching the index does it after any
//! `git status` that refreshes it. `just walk` builds a clean checkout, so its stamp is exact; in
//! a dev tree, `-dirty` can be stale. Only existing paths are watched (a missing one reruns the
//! script on every build).

use std::path::Path;
use std::process::Command;

#[path = "stamp_rules.rs"]
mod stamp_rules;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let commit = git(&["rev-parse", "--short=7", "HEAD"]);
    // `--no-optional-locks`: don't refresh the index we watch. Tracked files only.
    let dirty =
        git(&["--no-optional-locks", "status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    let stamp = stamp_rules::stamp(commit.as_deref(), dirty);
    let profile = std::env::var("PROFILE").ok();
    let dev_env = std::env::var("OOK_DEV_BUILD").ok();
    let dev = stamp_rules::is_dev_build(profile.as_deref(), dev_env.as_deref());
    println!("cargo:rustc-env=OOK_BUILD_STAMP={stamp}");
    println!("cargo:rustc-env=OOK_DEV_BUILD_SHOWN={}", u8::from(dev));
    println!("cargo:rustc-env=OOK_GIT={}", u8::from(commit.is_some()));
    println!("cargo:rerun-if-env-changed=OOK_DEV_BUILD");

    let mut watch = vec![
        git(&["rev-parse", "--git-path", "HEAD"]),
        git(&["rev-parse", "--git-path", "packed-refs"]),
    ];
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(git(&["rev-parse", "--git-path", &r]));
    }
    for path in watch.into_iter().flatten().filter(|p| Path::new(p).exists()) {
        println!("cargo:rerun-if-changed={path}");
    }
}
