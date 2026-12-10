//! The block tree with computed styles (#21 Q3): container and text blocks, the RS defaults
//! cascaded, the reading settings applied on the reader-owned properties.

use crate::support;

use std::process::Command;

use ook_layout::ContentDocument;

#[test]
fn red_headed_league() {
    let tree = support::blocks(&support::fixture("red-headed-league.xhtml"));
    support::snapshot!("red_headed_league", tree.to_string());
}

#[test]
fn giant_paragraph() {
    let tree = support::blocks(&support::fixture("giant-paragraph.xhtml"));
    support::snapshot!("giant_paragraph", tree.to_string());
}

#[test]
fn lists_and_blockquote() {
    let tree = support::blocks(&support::fixture("lists-and-blockquote.xhtml"));
    support::snapshot!("lists_and_blockquote", tree.to_string());
}

#[test]
fn table() {
    let tree = support::blocks(&support::fixture("table.xhtml"));
    support::snapshot!("table", tree.to_string());
}

#[test]
fn breaks() {
    let tree = support::blocks(&support::fixture("breaks.xhtml"));
    support::snapshot!("breaks", tree.to_string());
}

#[test]
fn widows_orphans() {
    let tree = support::blocks(&support::fixture("widows-orphans.xhtml"));
    support::snapshot!("widows_orphans", tree.to_string());
}

#[test]
fn inline() {
    let tree = support::blocks(&support::fixture("inline.xhtml"));
    support::snapshot!("inline", tree.to_string());
}

#[test]
fn time_machine_chapter_1() {
    let d = support::time_machine_chapter_1();
    let tree = support::blocks_with(d.document(), &d.book);
    support::snapshot!("time_machine_chapter_1", tree.to_string());
}

#[test]
fn media_supports() {
    let (bytes, folder) = support::media_supports();
    let document = ContentDocument {
        href: support::MEDIA_SUPPORTS_HREF,
        bytes: &bytes,
    };
    support::snapshot!("media_supports", support::blocks_with(document, &folder).to_string());
}

#[test]
fn sloppy_epub2() {
    let d = support::sloppy_epub2();
    let tree = support::blocks_with(d.document(), &d.book);
    support::snapshot!("sloppy_epub2", tree.to_string());
}

const CHILD: &str = "block_tree::child_checks_a_snapshot_only_the_stand_in_checkout_has";

/// Does nothing unless a parent set `OOK_SNAPSHOT_CHILD`; then checks a snapshot that exists only
/// in the parent's stand-in checkout. The helper of the test below, not a test of its own.
#[test]
fn child_checks_a_snapshot_only_the_stand_in_checkout_has() {
    if std::env::var_os("OOK_SNAPSHOT_CHILD").is_none() {
        return;
    }
    support::snapshot!("stand_in_only", "this checkout");
}

/// #96: a test build cargo reused from another checkout's `target/` reads the snapshots of the
/// checkout it runs in. Insta alone takes them from the compile-time `CARGO_MANIFEST_DIR`, which
/// in one checkout is the same place, so this re-runs its own binary as a child from a stand-in
/// checkout (a tempdir; `TMPDIR` is assumed not to be under a checkout) holding a snapshot no
/// real checkout has.
#[test]
fn snapshots_are_read_from_the_checkout_the_tests_run_in() {
    let checkout = tempfile::tempdir().unwrap();
    let package = checkout.path().join("crates/ook-layout");
    let snapshots = package.join("tests/snapshots");
    std::fs::create_dir_all(&snapshots).unwrap();
    std::fs::create_dir_all(checkout.path().join("fixtures")).unwrap();
    std::fs::write(checkout.path().join("Cargo.toml"), "").unwrap();
    std::fs::write(
        snapshots.join("layout__block_tree__stand_in_only.snap"),
        "---\nsource: crates/ook-layout/tests/layout/block_tree.rs\n---\nthis checkout\n",
    )
    .unwrap();

    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--test-threads=1"])
        .current_dir(&package)
        .env("CARGO_MANIFEST_DIR", &package)
        .env("OOK_SNAPSHOT_CHILD", "1")
        // Never write a `.snap.new` into a real checkout when the lookup is wrong.
        .env("INSTA_UPDATE", "no")
        .env_remove("INSTA_FORCE_PASS")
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
