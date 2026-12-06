//! Telling a drag of the window from a click on the page (#78).
//!
//! Dragging the macOS window by its title bar also sends the page a press and a release. The
//! pointer moves with the window, so both land at the same window point and read as a click:
//! an edge turn or a chrome toggle. Only the window's own position tells the two apart: if the
//! window moved between the mouse going down and the release, the press was a window drag and
//! the page does nothing with it.
//!
//! This is the one place that rule lives. The gesture-arbitration ADR (window drag vs click,
//! swipe vs selection drag, taps vs edge turns) is expected to take it over.
//!
//! An iOS view never moves, and a touch never records a press here, so it's a no-op there.

/// Where the window is on screen, and where it was when the mouse last went down.
#[derive(Default)]
pub(crate) struct WindowDrag {
    /// The window's content's top-left, in global screen points, once the system has said.
    now: Option<[f32; 2]>,
    /// Where it was when the mouse last went down.
    at_press: Option<[f32; 2]>,
}

impl WindowDrag {
    /// The window's content is now at `origin` (its top-left, in global screen points).
    pub(crate) fn window_at(&mut self, origin: [f32; 2]) {
        self.now = Some(origin);
    }

    /// A mouse button went down: remember where the window was.
    pub(crate) fn mouse_down(&mut self) {
        self.at_press = self.now;
    }

    /// Whether the press being released was a drag of the window: the window moved since the
    /// mouse went down. It answers once per press.
    pub(crate) fn was_window_drag(&mut self) -> bool {
        match (self.at_press.take(), self.now) {
            (Some([x0, y0]), Some([x1, y1])) => (x1 - x0).abs() >= 0.5 || (y1 - y0).abs() >= 0.5,
            _ => false,
        }
    }
}
