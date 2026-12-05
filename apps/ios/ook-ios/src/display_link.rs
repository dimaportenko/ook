//! Puts `RuneView`'s `CADisplayLink` in the main run loop's common modes, so it ticks (#46).
//!
//! Rune (at the pinned rev) adds the link with
//! `addToRunLoop:forMode:` and a mode it builds with `NSString::from_str("kCFRunLoopCommonModes")`.
//! CFRunLoop treats a mode name as the common modes only when it's the `kCFRunLoopCommonModes`
//! object itself, so the link goes into a new mode that has that name, and the main run loop never
//! runs it. The link never fires, `RuneView` never draws a frame, and the device shows only white.
//! The simulator hides this: Rune's simulator builds fall back to timer ticks when the display
//! link stays silent.
//!
//! Until Rune passes the real constant, [`install`] replaces `-[CADisplayLink
//! addToRunLoop:forMode:]` with a version that swaps any mode equal to the common modes for
//! Foundation's `NSRunLoopCommonModes`, then calls the original method. Every other mode goes
//! through unchanged.
//!
//! A workaround for https://github.com/anomalyco/rune/issues/3889: remove this module (and its
//! call in `lib.rs`) once that is fixed and the pinned Rune rev includes the fix.

use std::ffi::{c_char, c_void};
use std::sync::{Once, OnceLock};

/// `-[CADisplayLink addToRunLoop:forMode:]`: `self`, `_cmd`, the run loop and the mode.
type AddToRunLoop = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *const c_void);

// The Objective-C runtime, plus Foundation and CoreFoundation, which the app already links.
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn class_getInstanceMethod(cls: *mut c_void, sel: *const c_void) -> *mut c_void;
    fn method_setImplementation(method: *mut c_void, imp: AddToRunLoop) -> Option<AddToRunLoop>;
    fn CFEqual(a: *const c_void, b: *const c_void) -> u8;
    /// The same object as `kCFRunLoopCommonModes`.
    static NSRunLoopCommonModes: *const c_void;
}

/// The method's own implementation, which the replacement calls.
static ORIGINAL: OnceLock<AddToRunLoop> = OnceLock::new();

/// Replaces `-[CADisplayLink addToRunLoop:forMode:]`, once per process. Call it before the
/// `RuneView` starts its display link.
pub(crate) fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: class and selector lookups take NUL-terminated names. The method is replaced
        // once, under `ONCE`, with a function of the same signature (`v@:@@`), and the original
        // implementation is stored before any call can reach the replacement.
        unsafe {
            let cls = objc_getClass(c"CADisplayLink".as_ptr());
            if cls.is_null() {
                return;
            }
            let method = class_getInstanceMethod(cls, sel_registerName(c"addToRunLoop:forMode:".as_ptr()));
            if method.is_null() {
                return;
            }
            let previous = method_setImplementation(method, add_to_run_loop);
            if let Some(previous) = previous {
                let _ = ORIGINAL.set(previous);
            }
        }
    });
}

/// `-[CADisplayLink addToRunLoop:forMode:]` with the common modes given as the real constant.
unsafe extern "C" fn add_to_run_loop(
    link: *mut c_void,
    cmd: *const c_void,
    run_loop: *mut c_void,
    mode: *const c_void,
) {
    let Some(original) = ORIGINAL.get() else { return };
    // SAFETY: `mode` is an `NSString *` (or nil) from the caller, and `NSRunLoopCommonModes` is a
    // Foundation constant: CFEqual compares the two toll-free-bridged strings. The original
    // implementation gets the arguments it was called with, bar the mode.
    unsafe {
        let common = NSRunLoopCommonModes;
        let mode = if !mode.is_null() && CFEqual(mode, common) != 0 {
            common
        } else {
            mode
        };
        original(link, cmd, run_loop, mode);
    }
}
