//! `ook-macos <path.epub> [--spine N]`: the reader in a window.
//!
//! Rune takes its own flags first (`--snap out.png --scene book` renders headless in debug
//! builds); the rest are ours.

use std::process::ExitCode;

use ook_ui::Services;

const USAGE: &str = "usage: ook-macos <path.epub> [--spine N]";

fn main() -> ExitCode {
    let services = match parse(rune::extra_args()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ook-macos: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if let Some(stamp) = services.build_stamp {
        eprintln!("ook: {stamp}");
    }
    ook_ui::app(services).run();
    ExitCode::SUCCESS
}

fn parse(args: &[String]) -> Result<Services, String> {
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
    let path = path.ok_or("no EPUB given")?;
    // Joined onto the current directory, symlinks left alone so a missing file still prints:
    // an open error then says where Ook looked, wherever it was started from (#92).
    let path = std::env::current_dir()
        .map_err(|e| format!("can't tell the current directory: {e}"))?
        .join(path);
    Ok(Services {
        spine,
        ..Services::new(path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_path_alone_opens_the_first_text_document() {
        assert_eq!(
            parse(&args(&["/books/book.epub"])),
            Ok(Services::new("/books/book.epub"))
        );
    }

    #[test]
    fn a_relative_path_is_reported_as_an_absolute_one() {
        let s = parse(&args(&["books/nope.epub"])).unwrap();
        let here = std::env::current_dir().unwrap();
        assert_eq!(s, Services::new(here.join("books/nope.epub")));
    }

    #[test]
    fn spine_picks_the_document() {
        let s = parse(&args(&["--spine", "3", "/books/book.epub"])).unwrap();
        assert_eq!(
            s,
            Services {
                spine: Some(3),
                ..Services::new("/books/book.epub")
            }
        );
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse(&args(&[])).is_err());
        assert!(parse(&args(&["a.epub", "b.epub"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine"])).is_err());
        assert!(parse(&args(&["a.epub", "--spine", "x"])).is_err());
        assert!(parse(&args(&["a.epub", "--fast"])).is_err());
    }
}
