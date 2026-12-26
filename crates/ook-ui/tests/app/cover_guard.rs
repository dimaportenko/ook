//! A cover that closes or hangs Ook doesn't do it at every launch (#430): it's tried twice, last
//! of all the second time, then the book keeps its placeholder. A launch here is a new runtime over
//! the same data folder, and dropping one with a decode under way is the app killed in the middle.

use std::process::Command;

use ook_ui::Services;
use ook_ui::testing::{self, BadCover, TestLibrary, settle};
use rune::Runtime;

use crate::library::{
    act, centre_of, click, close_book, cover, cover_colour, delete_badge, epub_with_cover, file, mac, open_book, pick,
    press_add, solid_svg,
};

type Rt = Runtime<ook_ui::State>;

/// A Mac window that shows two rows of covers.
const WINDOW: (f32, f32) = (800.0, 1000.0);

/// A book with a green cover, which [`BadCover`]'s decoder chokes on when `bad`.
fn book(title: &str, bad: bool) -> Vec<u8> {
    let mut art = solid_svg("#10a030");
    if bad {
        art.extend_from_slice(format!("<!-- {} -->", BadCover::MARK).as_bytes());
    }
    epub_with_cover(title, "A. Writer", Some(("cover.svg", "image/svg+xml", &art)))
}

/// Whether the book's cell shows its art, not the placeholder.
fn shows_art(rt: &mut Rt, id: i64) -> bool {
    let [r, g, _] = cover_colour(rt, 2.0, &cover(id));
    g > 120 && r < 80
}

fn launch(services: Services) -> Rt {
    testing::headless(services, WINDOW, 2.0)
}

/// A cover that kills the app outright kills it twice, and the third launch comes up with the
/// book's placeholder beside the other books' art. Each launch is a process of its own, and the bad
/// cover ends it with SIGKILL: nothing in it runs after the note was written.
#[test]
fn a_cover_that_kills_the_app_does_it_at_two_launches_only() {
    const DATA: &str = "OOK_COVER_GUARD_DATA";
    if let Some(data) = std::env::var_os(DATA) {
        let services = Services::library(Some(ook_core::Config::from_app_dir(data.into())));
        let mut rt = launch(BadCover::default().decodes_for(services, || {
            let me = std::process::id().to_string();
            let _ = Command::new("kill").args(["-9", &me]).status();
        }));
        settle(&mut rt);
        let books = rt.state.library_books().to_vec();
        for book in books {
            let good = book.title == "Good";
            assert_eq!(shows_art(&mut rt, book.id), good, "{}", book.title);
        }
        return;
    }
    let library = TestLibrary::new();
    library.seed("good", &book("Good", false));
    library.seed("bad", &book("Bad", true));
    let mut ends = Vec::new();
    for _ in 0..3 {
        let out = Command::new(std::env::current_exe().expect("this test binary"))
            .args([
                "cover_guard::a_cover_that_kills_the_app_does_it_at_two_launches_only",
                "--exact",
            ])
            .env(DATA, library.config().app_dir)
            .output()
            .expect("the test binary runs again");
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.code().is_none() || said.contains("1 passed"), "{said}");
        ends.push(out.status.success());
    }
    assert_eq!(ends, [false, false, true], "which launches lived");
}

/// Five good books and one whose cover hangs the decoder.
fn library_with_a_hang() -> (TestLibrary, Vec<i64>, i64) {
    let library = TestLibrary::new();
    let good = (0..5)
        .map(|i| library.seed(&format!("good-{i}"), &book(&format!("Good {i}"), false)))
        .collect();
    let bad = library.seed("bad", &book("Bad", true));
    (library, good, bad)
}

/// Launches until the bad cover hangs the worker, with everything decoded before it in.
fn launch_into_the_hang(services: Services) -> Rt {
    let bad = BadCover::default();
    let mut rt = launch(bad.decodes_for(services, || {}));
    bad.settle_until_stuck(&mut rt);
    rt
}

/// The names in the notes' folder.
fn notes(library: &TestLibrary) -> Vec<String> {
    std::fs::read_dir(library.config().app_dir.join("decoding")).map_or_else(
        |_| Vec::new(),
        |notes| {
            notes
                .map(|n| n.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

/// A cover that hangs, launch by launch: at the second every other cover shows before the worker is
/// stuck; at the third it isn't tried, so the worker is free (an import lands), and its book, on its
/// placeholder, opens and can be deleted. A new build tries it again.
#[test]
fn a_cover_that_hangs_costs_two_launches_and_only_its_own_picture() {
    let (library, good, bad) = library_with_a_hang();
    drop(launch_into_the_hang(library.services()));

    let mut rt = launch_into_the_hang(library.services());
    for &id in &good {
        assert!(shows_art(&mut rt, id), "book {id} waits behind the hang");
    }
    assert!(!shows_art(&mut rt, bad));
    drop(rt);

    let decoder = BadCover::default();
    let mut rt = launch(decoder.decodes_for(library.services(), || {}));
    settle(&mut rt);
    let tried = decoder.tried();
    assert_eq!(tried.len(), good.len(), "the bad cover was tried again: {tried:?}");
    assert!(good.iter().all(|&id| shows_art(&mut rt, id)) && !shows_art(&mut rt, bad));
    assert!(rt.presented(&format!("cover-{bad}-title")).is_some(), "no placeholder");

    let files = tempfile::tempdir().unwrap();
    press_add(&mut rt, click);
    let source = file(files.path(), "new.epub", &book("New", false));
    pick(&mut rt, Some(vec![source]));
    assert_eq!(rt.state.library_books().len(), good.len() + 2, "the import waits");
    open_book(&mut rt, bad);
    assert!(
        rt.state.book().is_some_and(|b| b.position().is_some()),
        "it doesn't open"
    );
    close_book(&mut rt);
    drop(rt);

    let newer = Services {
        build: "a newer build",
        ..library.services()
    };
    drop(launch_into_the_hang(newer));

    assert_eq!(notes(&library).len(), 1);
    let mut rt = mac(&library);
    let edit = centre_of(&rt, "edit-toggle");
    act(&mut rt, click, edit);
    let delete = centre_of(&rt, &delete_badge(bad));
    act(&mut rt, click, delete);
    let confirm = centre_of(&rt, "delete-confirm");
    act(&mut rt, click, confirm);
    assert!(rt.state.library_books().iter().all(|b| b.id != bad), "still listed");
    assert_eq!(notes(&library), [""; 0], "its note outlived it");
}

/// A good cover the app was killed on, even at launch after launch, shows at the next one: its
/// decode ends, and its strike goes.
#[test]
fn a_good_cover_the_app_was_killed_on_shows_at_the_next_launch() {
    let library = TestLibrary::new();
    let id = library.seed("good", &book("Good", false));
    let name = library.library().list().unwrap()[0].cover_name.clone().unwrap();
    for _ in 0..3 {
        let build = library.services().build;
        library.library().cover_notes(build).begin(&name, 0);
        let mut rt = mac(&library);
        assert!(shows_art(&mut rt, id), "the picture went");
        assert_eq!(notes(&library), [""; 0]);
    }
}

/// Leaving in the middle of a decode is no strike: Home on the iPhone, where the app may be killed
/// from then on, and a quit on the Mac. A decode five seconds old is a hang, and stays one.
#[test]
fn leaving_the_app_mid_decode_is_no_strike_unless_it_hangs() {
    let (library, ..) = library_with_a_hang();
    let ios = Services {
        ios: true,
        ..library.services()
    };
    let mut rt = launch_into_the_hang(ios);
    assert_eq!(notes(&library).len(), 1);
    rt.set_live_visible(false);
    assert_eq!(notes(&library), [""; 0], "Home");
    rt.set_live_visible(true);
    assert_eq!(notes(&library).len(), 1, "back, and it's still going");
    library.set_now(1_000_005);
    rt.set_live_visible(false);
    assert_eq!(notes(&library).len(), 1, "Home on a hang");
    drop(rt);
    std::fs::remove_dir_all(library.config().app_dir.join("decoding")).unwrap();

    let mut rt = launch_into_the_hang(library.services());
    rt.set_live_visible(false);
    assert_eq!(notes(&library).len(), 1, "the Mac's window minimised");
    rt.request_quit(rune::QuitReason::User);
    assert_eq!(notes(&library), [""; 0], "quit");
}

/// With no way to keep notes (a file where their folder goes), the library opens and every cover
/// shows.
#[test]
fn covers_show_when_nothing_can_be_noted() {
    let library = TestLibrary::new();
    let id = library.seed("good", &book("Good", false));
    std::fs::write(library.config().app_dir.join("decoding"), "in the way").unwrap();
    let mut rt = mac(&library);
    assert!(shows_art(&mut rt, id));
}

/// A book whose import the app died in leaves nothing the next launch looks at: no book, no staged
/// files, no note, and nothing decoded.
#[test]
fn a_book_whose_import_died_is_gone_at_the_next_launch() {
    let library = TestLibrary::new();
    let files = tempfile::tempdir().unwrap();
    let source = file(files.path(), "bad.epub", &book("Bad", true));
    library
        .library()
        .importer()
        .stage(&source)
        .expect("staged, never committed");
    let staging = library.config().books_dir.join(".staging");
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 2, "a copy and its cover");

    let decoder = BadCover::default();
    let mut rt = launch(decoder.decodes_for(library.services(), || {}));
    settle(&mut rt);
    assert!(rt.state.library_books().is_empty() && decoder.tried().is_empty());
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0, "staged files stayed");
    assert_eq!(notes(&library), [""; 0]);
}

/// What opening a library of 300 books costs, from the launch until every cover near the window is
/// in, with a cover small enough that the notes would show: `just perf` prints it. Gates nothing.
#[test]
#[ignore = "timing: run with `just perf`"]
fn open_a_library_of_300_covers() {
    let library = TestLibrary::new();
    for i in 0..300 {
        library.seed(&format!("book-{i}"), &book(&format!("Book {i}"), false));
    }
    let mut ms: Vec<f64> = (0..15)
        .map(|_| {
            let from = std::time::Instant::now();
            let mut rt = testing::headless(library.services(), (1280.0, 8500.0), 1.0);
            settle(&mut rt);
            let took = from.elapsed().as_secs_f64() * 1e3;
            assert!(testing::cover_footprint(&rt).0 > 0);
            took
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    eprintln!(
        "300 covers: ms to open, median {:.1} (min {:.1}, max {:.1})",
        ms[7], ms[0], ms[14]
    );
}
