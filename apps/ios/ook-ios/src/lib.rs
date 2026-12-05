//! The iOS staticlib (ADR-0004): a hand-written C ABI over Rune's own UIKit `RuneView`.
//!
//! The Swift UIScene host and its XcodeGen project come in slice 2. Until then this crate only
//! has to build for `aarch64-apple-ios-sim`, which `just check` and CI guard.

#[cfg(target_os = "ios")]
mod ffi {
    use std::ffi::c_void;

    /// The `RuneView` (`UIView *`, +1 retained) showing the reader. Call on the main thread.
    ///
    /// Opens `pg1661.epub` from the app bundle until slice 2 brings the library and the
    /// document picker.
    #[unsafe(no_mangle)]
    pub extern "C" fn ook_ios_new_view() -> *mut c_void {
        let bundle = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.to_path_buf()));
        let book = bundle.unwrap_or_default().join("pg1661.epub");
        rune::ios::view_app(ook_ui::app(ook_ui::Services::new(book)))
    }
}
