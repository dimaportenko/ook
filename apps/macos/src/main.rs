//! `ook-macos [--data-dir DIR] [<path.epub> [--spine N]]`: the reader in a window. With no path
//! it opens the library; a path opens that file as a loose book, not imported, whose Close goes
//! to the library.
//!
//! Rune takes its own flags first (`--snap out.png --scene book` renders headless in debug
//! builds with `--features devtools`); the rest are ours.

use std::path::PathBuf;
use std::process::ExitCode;

use ook_ui::Services;

/// The name AppKit saves the window frame under (ook-reader's too).
const FRAME_AUTOSAVE: &str = "ook-main";

const USAGE: &str = "usage: ook-macos [--data-dir DIR] [<path.epub> [--spine N]]";

fn main() -> ExitCode {
    let args = match parse(rune::extra_args()) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("ook-macos: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let services = services(args, std::env::home_dir().as_deref());
    if let Some(stamp) = services.build_stamp {
        eprintln!("ook: {stamp}");
    }
    ook_ui::app(services).run();
    ExitCode::SUCCESS
}

/// What the command line asks for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    /// A loose book to open, joined onto the current directory.
    book: Option<PathBuf>,
    spine: Option<usize>,
    /// `--data-dir`: the library's data folder instead of this build's default.
    data_dir: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut path = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--spine" => {
                let n = args.next().ok_or("--spine needs a number")?;
                parsed.spine = Some(
                    n.parse()
                        .map_err(|_| format!("--spine takes a spine index, not {n:?}"))?,
                );
            }
            "--data-dir" => parsed.data_dir = Some(PathBuf::from(args.next().ok_or("--data-dir needs a folder")?)),
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
            p if path.is_none() => path = Some(p),
            extra => return Err(format!("unexpected argument {extra:?}")),
        }
    }
    if parsed.spine.is_some() && path.is_none() {
        return Err("--spine needs a book".into());
    }
    // Joined onto the current directory, symlinks left alone so a missing file still prints:
    // an open error then says where Ook looked, wherever it was started from (#92).
    if let Some(path) = path {
        let here = std::env::current_dir().map_err(|e| format!("can't tell the current directory: {e}"))?;
        parsed.book = Some(here.join(path));
    }
    Ok(parsed)
}

/// The app's services for `args`: the library in `--data-dir` or this build's default folder
/// under `home`, the loose book if one was given, and the frame autosave either way (#105: the
/// library launch is the one Finder and the Dock use).
fn services(args: Args, home: Option<&std::path::Path>) -> Services {
    let data = ook_ui::data_folder(args.data_dir, home);
    Services {
        publication: args.book.map(ook_ui::Source::Path),
        spine: args.spine,
        frame_autosave: Some(FRAME_AUTOSAVE),
        // The login keychain (ADR-0007); a headless run (`--snap`) gets Rune's memory store.
        secrets: ook_ui::keychain::store(),
        // The system's voice for Speak (slice 16), made at the first Speak, never at launch.
        speech: ook_ui::system_speech(),
        ..Services::library(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn book(path: &str) -> Option<PathBuf> {
        Some(PathBuf::from(path))
    }

    #[test]
    fn a_path_alone_opens_the_first_text_document() {
        assert_eq!(
            parse(&args(&["/books/book.epub"])),
            Ok(Args {
                book: book("/books/book.epub"),
                ..Args::default()
            })
        );
    }

    #[test]
    fn a_relative_path_is_reported_as_an_absolute_one() {
        let parsed = parse(&args(&["books/nope.epub"])).unwrap();
        let here = std::env::current_dir().unwrap();
        assert_eq!(parsed.book, Some(here.join("books/nope.epub")));
    }

    #[test]
    fn spine_picks_the_document() {
        assert_eq!(
            parse(&args(&["--spine", "3", "/books/book.epub"])),
            Ok(Args {
                book: book("/books/book.epub"),
                spine: Some(3),
                ..Args::default()
            })
        );
    }

    /// Finder and the Dock launch with no path: the library, in this build's default folder,
    /// with the window frame remembered.
    #[test]
    fn no_path_opens_the_library() {
        let parsed = parse(&args(&[])).unwrap();
        assert_eq!(parsed, Args::default());
        let home = std::path::Path::new("/Users/reader");
        let s = services(parsed, Some(home));
        assert_eq!(s.publication, None);
        assert_eq!(s.data, ook_ui::data_folder(None, Some(home)));
        assert!(s.data.is_some());
        assert_eq!(s.frame_autosave, Some("ook-main"));
        // The keychain is the app's secret store (ADR-0007). Making it reads nothing.
        assert!(s.secrets.is_some());
    }

    /// A path opens a loose book, and its Close goes to the library in the same folder the
    /// plain launch uses; the frame is remembered here too.
    #[test]
    fn a_path_opens_a_loose_book_beside_the_library() {
        let home = std::path::Path::new("/Users/reader");
        let s = services(parse(&args(&["--spine", "2", "/books/book.epub"])).unwrap(), Some(home));
        assert_eq!(s.publication, Some(ook_ui::Source::Path("/books/book.epub".into())));
        assert_eq!(s.spine, Some(2));
        assert_eq!(s.data, ook_ui::data_folder(None, Some(home)));
        assert_eq!(s.frame_autosave, Some("ook-main"));
    }

    /// `--data-dir` points the library elsewhere, with or without a book, before or after it.
    #[test]
    fn data_dir_points_the_library_elsewhere() {
        for a in [
            &["--data-dir", "/tmp/walk-data"][..],
            &["--data-dir", "/tmp/walk-data", "/books/book.epub"],
            &["/books/book.epub", "--data-dir", "/tmp/walk-data"],
        ] {
            let parsed = parse(&args(a)).unwrap();
            assert_eq!(parsed.data_dir, Some(PathBuf::from("/tmp/walk-data")), "{a:?}");
            let s = services(parsed, Some(std::path::Path::new("/Users/reader")));
            assert_eq!(
                s.data.map(|c| c.app_dir),
                Some(PathBuf::from("/tmp/walk-data")),
                "{a:?}"
            );
        }
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse(&args(&["a.epub", "b.epub"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine", "x"])).is_err());
        assert!(parse(&args(&["a.epub", "--fast"])).is_err());
        assert!(parse(&args(&["--data-dir"])).is_err());
        assert!(parse(&args(&["--spine", "3"])).is_err());
    }
}
