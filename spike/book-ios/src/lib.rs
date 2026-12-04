//! PROTOTYPE (ook #7): C ABI over `rune::embed::LayerHost` for our own Swift host.
#![allow(unsafe_code, clippy::missing_safety_doc)]

use std::ffi::{CString, c_char, c_void};
use std::sync::Arc;

use book_view::State;
use ook_layout_spike::PageStyle;
use rune::embed::LayerHost;
use rune::TouchPhase;

pub struct Host {
    host: LayerHost<State>,
    selected: Option<CString>,
}

#[repr(C)]
pub struct OokFrame {
    pub drew: bool,
    pub animating: bool,
    /// Seconds until the next timer wake, or a negative number for none.
    pub wake_after: f64,
    pub cpu_us: u64,
}

#[repr(C)]
pub struct OokStats {
    pub fonts_ms: f64,
    pub layout_ms: f64,
    pub pages: u32,
    pub raster_max_ms: f64,
    pub raster_mean_ms: f64,
}

struct WakeCtx(*mut c_void);
// SAFETY: the Swift side hands us a pointer it keeps alive and whose callback hops to main.
unsafe impl Send for WakeCtx {}
unsafe impl Sync for WakeCtx {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_create(
    layer: *mut c_void,
    width: f32,
    height: f32,
    scale: f32,
    safe_top: f32,
    safe_bottom: f32,
    wake_ctx: *mut c_void,
    wake_fn: extern "C" fn(*mut c_void),
) -> *mut Host {
    let style = PageStyle {
        width,
        height,
        margin_x: 26.0,
        margin_top: safe_top + 30.0,
        margin_bottom: safe_bottom + 34.0,
        font_size: 18.0,
        line_height: 1.42,
        indent_em: 1.4,
    };
    let state = State::new(style);
    let ctx = Arc::new(WakeCtx(wake_ctx));
    let wake: rune::Waker = Arc::new(move || wake_fn(ctx.0));
    let spec = book_view::spec(book_view::desktop_state);
    // SAFETY: Swift passes a live CAMetalLayer and calls us on the main thread.
    match unsafe { LayerHost::from_core_animation_layer(layer, &spec, state, (width, height), scale, false, wake) } {
        Ok(host) => Box::into_raw(Box::new(Host { host, selected: None })),
        Err(e) => {
            eprintln!("ook: LayerHost failed: {e}");
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_frame(h: *mut Host) -> OokFrame {
    let h = unsafe { &mut *h };
    let f = h.host.frame();
    OokFrame { drew: f.drew, animating: f.animating, wake_after: f.wake_after_secs.unwrap_or(-1.0), cpu_us: f.cpu_us }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_resize(h: *mut Host, width: f32, height: f32, scale: f32) {
    unsafe { &mut *h }.host.resize((width, height), scale);
}

/// phase: 0 started, 1 moved, 2 ended, 3 cancelled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_touch(h: *mut Host, id: u64, phase: i32, x: f32, y: f32, time: f64) {
    let phase = match phase {
        0 => TouchPhase::Started,
        1 => TouchPhase::Moved,
        2 => TouchPhase::Ended,
        _ => TouchPhase::Cancelled,
    };
    unsafe { &mut *h }.host.runtime_mut().touch(id, phase, x, y, time);
}

/// Mouse-style pointer, used for long-press-then-drag selection. phase: 0 down, 1 move, 2 up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_pointer(h: *mut Host, phase: i32, x: f32, y: f32) {
    let rt = unsafe { &mut *h }.host.runtime_mut();
    match phase {
        0 => {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y)
        }
        1 => rt.pointer_move(x, y),
        _ => rt.pointer_up(x, y),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_page(h: *mut Host) -> u32 {
    unsafe { &*h }.host.runtime().state.page as u32
}

/// The reader-facing selected string (UTF-8, owned by the host until the next call), or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_selected(h: *mut Host) -> *const c_char {
    let h = unsafe { &mut *h };
    h.selected = h.host.runtime().state.selected.as_deref().and_then(|s| CString::new(s).ok());
    h.selected.as_ref().map_or(std::ptr::null(), |c| c.as_ptr())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_stats(h: *mut Host) -> OokStats {
    let b = &unsafe { &*h }.host.runtime().state.book;
    let r = b.raster_ms.lock().unwrap();
    OokStats {
        fonts_ms: b.t_fonts_ms,
        layout_ms: b.t_layout_ms,
        pages: b.pages.len() as u32,
        raster_max_ms: r.iter().cloned().fold(0.0, f64::max),
        raster_mean_ms: r.iter().sum::<f64>() / r.len().max(1) as f64,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ook_detach(h: *mut Host) {
    unsafe { &mut *h }.host.detach_surface();
}

/// ook #23: Rune's own UIKit `RuneView` (it carries Rune's iOS accessibility bridge), for the
/// VoiceOver spike. Our LayerHost path above has no accessibility at all.
#[unsafe(no_mangle)]
pub extern "C" fn ook_a11y_create_view(width: f32, height: f32) -> *mut c_void {
    fn init() -> State {
        let (w, h) = A11Y_SIZE.get().copied().unwrap_or((402.0, 874.0));
        State::new(PageStyle { width: w, height: h, margin_x: 28.0, margin_top: 64.0, margin_bottom: 48.0, ..PageStyle::default() })
    }
    let _ = A11Y_SIZE.set((width, height));
    rune::ios::view_app(rune::App::new(book_view::spec(init)))
}
static A11Y_SIZE: std::sync::OnceLock<(f32, f32)> = std::sync::OnceLock::new();
