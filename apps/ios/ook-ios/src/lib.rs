//! The iOS staticlib (ADR-0004): a hand-written C ABI over Rune's own UIKit `RuneView`.
//!
//! [`app`] builds the app the iPhone gets, and runs on any host, so `cargo test` covers it
//! without a simulator. Only [`ook_ios_new_view`](ffi) is iOS-only: it hands that app to
//! `rune::ios::view_app`.

use ook_ui::{Services, State};
use rune::{App, GpuBackend};

/// The reader the iPhone shows: the library over the container's data folder (`HOME` is the
/// container on iOS, so the folder is its Application Support, ADR-0006). Books come in through
/// Add and the Files picker (#107); nothing is compiled in.
pub fn app() -> App<State> {
    build(ook_ui::data_folder(None, std::env::home_dir().as_deref()))
}

/// The app over `data`, drawn with Rune's native Metal backend (#24: wgpu's start-up is slow on
/// iOS).
fn build(data: Option<ook_core::Config>) -> App<State> {
    let services = Services {
        // The data-protection keychain, in the group the app's entitlement names (ADR-0007).
        secrets: ook_ui::keychain::store(),
        // The system's voice for Speak (slice 16), made at the first Speak, never at launch.
        speech: ook_ui::system_speech(),
        // Heard with the Silent switch on, ducking other audio (slice 16, decision 11).
        speech_session: speech_session(),
        ..Services::library(data)
    };
    ook_ui::app(services).gpu_backend(GpuBackend::Metal)
}

/// Speak's `AVAudioSession` on iOS, called from its own worker (#410); none on the host
/// `cargo test` runs on.
fn speech_session() -> Option<ook_ui::SerialSession> {
    #[cfg(target_os = "ios")]
    return Some(ook_ui::SerialSession::new(std::sync::Arc::new(session::AudioSession)));
    #[cfg(not(target_os = "ios"))]
    None
}

#[cfg(target_os = "ios")]
mod session;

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
            let mut rt = super::build(Some(library.config())).headless_runtime((390.0, 844.0), Env::new(false, 3.0));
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
}
