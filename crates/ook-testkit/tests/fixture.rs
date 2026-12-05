use ook_testkit::fixture;

#[test]
fn fixture_resolves_a_committed_fixture() {
    let path = fixture("pg1661.epub");
    assert!(path.is_file(), "{} should exist", path.display());
    assert!(path.ends_with("fixtures/pg1661.epub"));
}

#[test]
#[should_panic(expected = "no fixture named \"no-such-book.epub\"")]
fn fixture_panics_on_an_unknown_name() {
    fixture("no-such-book.epub");
}
