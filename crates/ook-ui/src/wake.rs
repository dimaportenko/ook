//! The app's keyed wakes. Rune keeps one pending wake per key: arming a key replaces the wake
//! armed under it, and cancelling it drops that wake. So no two waits may share a number, and Rust
//! won't compile an enum that gives two variants the same one (E0081). A new wake is a new variant
//! here, never a `WakeKey::new` of its own.

use rune::WakeKey;

#[derive(Clone, Copy)]
pub(crate) enum Wake {
    /// The end of a resize's debounce.
    ResizeSettled = 1,
    /// The global prompt template's save once typing stops (#248).
    GlobalTemplate = 2,
    /// The time a loading book has to open before "Opening…" shows (#130).
    OpeningSlow = 3,
    /// An edge tap's turn waiting out the double-press window (#217).
    HeldTap = 4,
    /// The start of the book's count (#360): a second after the page on screen is drawn under a
    /// new layout key.
    CountDue = 5,
    /// The book's prompt template's save once typing stops (#249).
    BookTemplate = 6,
    /// The next piece of a streaming chat reply (#266).
    ChatDrain = 7,
    /// The frame after the first Speak's popup shows, which makes the synthesizer (#411).
    MakeSpeech = 8,
}

impl Wake {
    pub(crate) const fn key(self) -> WakeKey {
        WakeKey::new(self as u64)
    }
}
