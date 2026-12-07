//! The iOS staticlib (ADR-0004): a hand-written C ABI over Rune's own UIKit `RuneView`.
//!
//! [`app`] builds the app the iPhone gets, and runs on any host, so `cargo test` covers it
//! without a simulator. Only [`ook_ios_new_view`](ffi) is iOS-only: it hands that app to
//! `rune::ios::view_app`.

use ook_ui::{Services, State};
use rune::{App, GpuBackend};

/// `fixtures/pg1661.epub`, compiled in and opened as a loose book at launch until the import
/// ticket (#107) removes the feature.
#[cfg(feature = "dev-fixture")]
const BOOK: Option<&[u8]> = Some(include_bytes!("../../../../fixtures/pg1661.epub"));
#[cfg(not(feature = "dev-fixture"))]
const BOOK: Option<&[u8]> = None;

/// The reader the iPhone shows: the library over the container's data folder (`HOME` is the
/// container on iOS, so the folder is its Application Support, ADR-0006), or the compiled-in
/// book with the `dev-fixture` feature.
pub fn app() -> App<State> {
    build(ook_ui::data_folder(None, std::env::home_dir().as_deref()), BOOK)
}

/// The app over `data`, opening `book` (as a loose book) if given, drawn with Rune's native
/// Metal backend (#24: wgpu's start-up is slow on iOS).
fn build(data: Option<ook_core::Config>, book: Option<&'static [u8]>) -> App<State> {
    let services = match book {
        Some(bytes) => Services {
            data,
            ..Services::compiled_in(bytes)
        },
        None => Services::library(data),
    };
    ook_ui::app(services).gpu_backend(GpuBackend::Metal)
}

#[cfg(target_os = "ios")]
mod ffi {
    use std::ffi::c_void;

    /// The `RuneView` (`UIView *`, +1 retained) showing the reader. Call on the main thread.
    #[unsafe(no_mangle)]
    pub extern "C" fn ook_ios_new_view() -> *mut c_void {
        if let Some(stamp) = ook_ui::dev_stamp() {
            eprintln!("ook: {stamp}");
        }
        rune::ios::view_app(super::app())
    }
}

#[cfg(test)]
mod tests {
    use ook_ui::testing::{TestLibrary, settle};
    use rune::Env;

    /// The iPhone app opens on the library over its data folder: empty in a fresh one, listing
    /// what's there in a seeded one, with no book open.
    #[test]
    fn app_opens_on_the_library() {
        let library = TestLibrary::new();
        let open = |library: &TestLibrary| {
            let mut rt =
                super::build(Some(library.config()), None).headless_runtime((390.0, 844.0), Env::new(false, 3.0));
            settle(&mut rt);
            rt
        };
        let rt = open(&library);
        assert!(rt.state.book().is_none(), "a book opened at launch");
        assert!(rt.state.library_books().is_empty());

        library.seed_fixture("holmes");
        let rt = open(&library);
        assert!(rt.state.book().is_none(), "a book opened at launch");
        let titles: Vec<&str> = rt.state.library_books().iter().map(|b| b.title.as_str()).collect();
        assert_eq!(titles, ["The Adventures of Sherlock Holmes"]);
        assert!(
            rt.presented(&format!("cover-{}", rt.state.library_books()[0].id))
                .is_some()
        );
    }

    /// With `dev-fixture` the compiled-in book opens at launch, as a loose book over the library.
    #[test]
    fn compiled_in_book_opens_as_a_loose_book() {
        let library = TestLibrary::new();
        let bytes: &'static [u8] = Box::leak(
            std::fs::read(ook_testkit::fixture("pg1661.epub"))
                .expect("the fixture")
                .into_boxed_slice(),
        );
        let mut rt =
            super::build(Some(library.config()), Some(bytes)).headless_runtime((390.0, 844.0), Env::new(false, 3.0));
        settle(&mut rt);
        let book = rt.state.book().expect("the iPhone app opens the compiled-in book");
        assert!(matches!(book.status(), ook_ui::Status::Ready), "{:?}", book.status());
        assert_eq!(book.spine_index(), Some(1));
        assert!(
            library.library().list().unwrap().is_empty(),
            "the loose book was imported"
        );
    }
}
