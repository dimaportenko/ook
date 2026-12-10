//! #90: `workspace_root()` follows where the process runs, not the path baked in at compile time.
//!
//! The working directory is process-global, so the test re-runs this binary as a child with its
//! own cwd and `CARGO_MANIFEST_DIR`, and the child checks what `workspace_root_and_how()` says.
//! `child_checks_…` is that helper, not a test of its own; it is a no-op in a normal run. The
//! "nowhere" dir assumes `TMPDIR` is not under a checkout.
//!
//! That covers the wiring (`current_dir`, the env var read) that the unit tests of `resolve`
//! skip, and that a relative golden path is taken from that root (#96).

use std::path::Path;
use std::process::Command;

use ook_testkit::{Found, assert_json_golden, workspace_root_and_how};

const CHILD: &str = "runtime_root::child_checks_the_root_it_was_told_to_expect";

/// Does nothing unless a parent set `EXPECT_ROOT`; then asserts what the parent expects.
#[test]
fn child_checks_the_root_it_was_told_to_expect() {
    let Some(expected) = std::env::var_os("OOK_EXPECT_ROOT") else {
        return;
    };
    let (root, how) = workspace_root_and_how();
    assert_eq!(root, Path::new(&expected).canonicalize().unwrap());
    assert_eq!(format!("{how:?}"), std::env::var("OOK_EXPECT_HOW").unwrap());
    // #96: a relative golden is the expected checkout's, which holds `{"checkout": "this"}`.
    assert_json_golden("golden.json", &serde_json::json!({ "checkout": "this" }));
}

fn run_child(cwd: &Path, manifest_env: &Path, expect_root: &Path, expect_how: Found) {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--test-threads=1"])
        .current_dir(cwd)
        .env("CARGO_MANIFEST_DIR", manifest_env)
        .env("OOK_EXPECT_ROOT", expect_root)
        .env("OOK_EXPECT_HOW", format!("{expect_how:?}"))
        .env_remove("OOK_BLESS")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "child failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // A misspelt `CHILD` runs no test and passes.
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "the child ran no test"
    );
}

#[test]
fn root_follows_the_working_dir_then_the_manifest_env_not_the_compile_time_path() {
    let ws = tempfile::tempdir().unwrap();
    std::fs::write(ws.path().join("Cargo.toml"), "").unwrap();
    std::fs::create_dir_all(ws.path().join("fixtures")).unwrap();
    std::fs::write(ws.path().join("golden.json"), r#"{ "checkout": "this" }"#).unwrap();
    let pkg = ws.path().join("crates/pkg");
    std::fs::create_dir_all(&pkg).unwrap();
    let nowhere = tempfile::tempdir().unwrap(); // no Cargo.toml above it

    run_child(&pkg, nowhere.path(), ws.path(), Found::WorkingDir);
    run_child(nowhere.path(), &pkg, ws.path(), Found::ManifestEnv);
}
