//! `ook-macos [<path.epub> [--spine N]]`: the reader in a window.
//!
//! Rune takes its own flags first (`--snap out.png --scene book` renders headless in debug
//! builds); the rest are ours.

use std::process::ExitCode;

use ook_ui::Services;

/// The name AppKit saves the window frame under (ook-reader's too).
const FRAME_AUTOSAVE: &str = "ook-main";

const USAGE: &str = "usage: ook-macos [<path.epub> [--spine N]]";

fn main() -> ExitCode {
    let services = match parse(rune::extra_args()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ook-macos: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if let Some(stamp) = services.as_ref().and_then(|s| s.build_stamp) {
        eprintln!("ook: {stamp}");
    }
    ook_ui::app(services).run();
    ExitCode::SUCCESS
}

/// The services for `args`, or `None` with no path: Ook.app launched from Finder or the Dock
/// is given none, and shows "No book" until the library screen (slice 4) replaces that.
fn parse(args: &[String]) -> Result<Option<Services>, String> {
    let mut path = None;
    let mut spine = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--spine" => {
                let n = args.next().ok_or("--spine needs a number")?;
                spine = Some(
                    n.parse()
                        .map_err(|_| format!("--spine takes a spine index, not {n:?}"))?,
                );
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
            p if path.is_none() => path = Some(p),
            extra => return Err(format!("unexpected argument {extra:?}")),
        }
    }
    let Some(path) = path else { return Ok(None) };
    // Joined onto the current directory, symlinks left alone so a missing file still prints:
    // an open error then says where Ook looked, wherever it was started from (#92).
    let path = std::env::current_dir()
        .map_err(|e| format!("can't tell the current directory: {e}"))?
        .join(path);
    Ok(Some(Services {
        spine,
        frame_autosave: Some(FRAME_AUTOSAVE),
        ..Services::new(path)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The services the binary builds for `path`: the frame autosave is always asked for (#105).
    fn opens(path: impl Into<std::path::PathBuf>) -> Services {
        Services {
            frame_autosave: Some("ook-main"),
            ..Services::new(path)
        }
    }

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_path_alone_opens_the_first_text_document() {
        assert_eq!(parse(&args(&["/books/book.epub"])), Ok(Some(opens("/books/book.epub"))));
    }

    #[test]
    fn a_relative_path_is_reported_as_an_absolute_one() {
        let s = parse(&args(&["books/nope.epub"])).unwrap().unwrap();
        let here = std::env::current_dir().unwrap();
        assert_eq!(s, opens(here.join("books/nope.epub")));
    }

    #[test]
    fn spine_picks_the_document() {
        let s = parse(&args(&["--spine", "3", "/books/book.epub"])).unwrap().unwrap();
        assert_eq!(
            s,
            Services {
                spine: Some(3),
                ..opens("/books/book.epub")
            }
        );
    }

    #[test]
    fn no_path_is_a_finder_launch_with_no_book() {
        assert_eq!(parse(&args(&[])), Ok(None));
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse(&args(&["a.epub", "b.epub"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine", "x"])).is_err());
        assert!(parse(&args(&["a.epub", "--fast"])).is_err());
    }
}
