//! Telling a drag of the window from a click on the page (#78).
//!
//! Dragging the macOS window by its title bar also sends the page a press and a release. The
//! pointer moves with the window, so both land at the same window point and read as a click:
//! an edge turn or a chrome toggle. Only the window's own position tells the two apart: if the
//! window moved between the mouse going down and the release, the press was a window drag and
//! the page does nothing with it.
//!
//! This is the one place that rule lives. ADR-0005's gesture arbiter (#79) is expected to take
//! it over.
//!
//! On iOS a touch records the press too, but the view doesn't move during a tap, so it's a no-op
//! there.
//!
//! **Ordering risk, for #79 to handle.** The window's position arrives as an
//! `on_screen_layout` action in the same frame queue as the page's press. Rune moves the latest
//! screen-layout report to the end of that queue (at `2e4cf2c`), so a release queued before the
//! final move report (winit's last `Moved` batched after the mouse-up, or AppKit reporting the
//! move only when its drag loop ends) still sees the old position here, and the click goes
//! through. The real-window probe moved the window synchronously and couldn't reproduce that; a
//! by-hand trackpad drag is the check. #79's window-moved/cancel input must cover a move
//! reported after the release, for example by reading the window's position at the release
//! (which needs Rune to expose it).

/// Where the window is on screen, and where it was when the mouse last went down.
#[derive(Default)]
pub(crate) struct WindowDrag {
    /// The window's content's top-left, in global screen points, once the system has said.
    now: Option<[f32; 2]>,
    /// Where it was when the mouse last went down.
    at_press: Option<[f32; 2]>,
}

impl WindowDrag {
    /// The window's content is now at `origin` (its top-left, in global screen points), as the
    /// stage's `on_screen_layout` reports it.
    pub(crate) fn window_at(&mut self, origin: [f32; 2]) {
        self.now = Some(origin);
    }

    /// A pointer went down (mouse or touch): remember where the window was. A press released
    /// somewhere other than the page (the chrome bar, a selection drag let go off the page)
    /// leaves this set, but that's harmless: Rune runs `on_any_press` before the target's
    /// actions on every pointer down, so the next press always overwrites it first.
    pub(crate) fn mouse_down(&mut self) {
        self.at_press = self.now;
    }

    /// Whether the press being released was a drag of the window: the window moved since the
    /// pointer went down. It answers once per press. Any change counts: Rune reports a screen
    /// rect only once it has moved by its own threshold, so a changed position is a real move.
    pub(crate) fn was_window_drag(&mut self) -> bool {
        let at_press = self.at_press.take();
        at_press.is_some() && at_press != self.now
    }
}
