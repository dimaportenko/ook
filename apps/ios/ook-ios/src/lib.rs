//! The iOS staticlib (ADR-0004): a hand-written C ABI over Rune's own UIKit `RuneView`.
//!
//! [`app`] builds the app the iPhone gets, and runs on any host, so `cargo test` covers it
//! without a simulator. Only [`ook_ios_new_view`](ffi) is iOS-only: it hands that app to
//! `rune::ios::view_app`, after [`display_link`] makes sure the view's display link ticks.

use ook_ui::{Services, State};
use rune::{App, GpuBackend};

/// `fixtures/pg1661.epub`, compiled in until the library (slice 4) opens books from files. Test
/// builds always have it, so `cargo test --workspace` runs the builder test without the feature.
#[cfg(any(feature = "dev-fixture", test))]
const BOOK: Option<&[u8]> = Some(include_bytes!("../../../../fixtures/pg1661.epub"));
#[cfg(not(any(feature = "dev-fixture", test)))]
const BOOK: Option<&[u8]> = None;

/// The reader the iPhone shows: the compiled-in book with the `dev-fixture` feature, "No book"
/// without it, drawn with Rune's native Metal backend (#24: wgpu's start-up is slow on iOS).
pub fn app() -> App<State> {
    ook_ui::app(BOOK.map(Services::compiled_in)).gpu_backend(GpuBackend::Metal)
}

#[cfg(target_os = "ios")]
mod display_link;

#[cfg(target_os = "ios")]
mod ffi {
    use std::ffi::c_void;

    /// The `RuneView` (`UIView *`, +1 retained) showing the reader. Call on the main thread.
    #[unsafe(no_mangle)]
    pub extern "C" fn ook_ios_new_view() -> *mut c_void {
        // Before the view starts its display link, so the link ticks.
        super::display_link::install();
        if let Some(stamp) = ook_ui::dev_stamp() {
            eprintln!("ook: {stamp}");
        }
        rune::ios::view_app(super::app())
    }
}

#[cfg(test)]
mod tests {
    use ook_ui::testing::settle;
    use rune::Env;

    #[test]
    fn compiled_in_book_opens() {
        let mut rt = super::app().headless_runtime((390.0, 844.0), Env::new(false, 3.0));
        settle(&mut rt);
        let book = rt.state.book().expect("the iPhone app opens a book");

        assert!(matches!(book.status(), ook_ui::Status::Ready), "{:?}", book.status());
        assert_eq!(book.spine_index(), Some(1));
        assert_eq!(book.current(), 0);
        assert!(
            book.pages()[0].text.contains("The Adventures of Sherlock Holmes"),
            "{}",
            book.pages()[0].text
        );
    }
}
