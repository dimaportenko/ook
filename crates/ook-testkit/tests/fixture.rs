use ook_testkit::fixture;

#[test]
fn fixture_resolves_a_committed_fixture() {
    let path = fixture("pg1661.epub");
    assert!(path.is_file(), "{} should exist", path.display());
    assert!(path.ends_with("fixtures/pg1661.epub"));
}

#[test]
fn fixture_panics_naming_the_root_and_how_it_was_found() {
    // The message names the fixture, the root and how it was found (#90). Under `cargo test`
    // the working dir resolves it.
    let msg = std::panic::catch_unwind(|| fixture("no-such-book.epub")).unwrap_err();
    let msg = msg.downcast_ref::<String>().unwrap();
    assert!(msg.contains("no fixture named \"no-such-book.epub\""), "{msg}");
    assert!(
        msg.contains(&ook_testkit::workspace_root().display().to_string()),
        "{msg}"
    );
    assert!(msg.contains("found via WorkingDir"), "{msg}");
}
