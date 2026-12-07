//! `cargo run -p ook-core --example import -- --data-dir DIR <book.epub>...`: imports EPUBs into
//! the library in `DIR`, as the app's Add will (#107), for seeding a walk's or an agent's data
//! folder by hand. `--data-dir` is required, so it never touches the real library.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut data_dir = None;
    let mut sources = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            _ => sources.push(PathBuf::from(arg)),
        }
    }
    let (Some(data_dir), false) = (data_dir, sources.is_empty()) else {
        eprintln!("usage: import --data-dir DIR <book.epub>...");
        return ExitCode::from(2);
    };
    let config = ook_core::Config::from_app_dir(data_dir);
    let library = match ook_core::Library::open(&config, ook_core::library::uuid_names()) {
        Ok(library) => library,
        Err(e) => {
            eprintln!("import: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut failed = 0;
    for source in &sources {
        match library.add_from_path(source, ook_core::clock::now_secs()) {
            Ok(book) => println!("imported {:?} as {}", book.title, book.id),
            Err(e) => {
                eprintln!("import: {}: {e}", source.display());
                failed += 1;
            }
        }
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
